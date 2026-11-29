use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::Result;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

use crate::event::AppEvent;

// ── Data types ──────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct PioEnv {
    pub name: String,
    pub board: Option<String>,
    pub framework: Option<String>,
    pub platform: Option<String>,
    pub monitor_speed: Option<u32>,
    pub upload_port: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct PioDevice {
    pub port: String,
    pub description: String,
    pub hwid: String,
}

#[derive(Debug, Clone)]
pub struct PioPackage {
    pub name: String,
    pub version: String,
    pub kind: String, // "library", "platform", "tool"
}

// ── Parse platformio.ini ────────────────────────────────

pub fn parse_platformio_ini(path: &Path) -> Result<Vec<PioEnv>> {
    let content = std::fs::read_to_string(path)?;
    let mut envs = Vec::new();
    let mut current: Option<PioEnv> = None;

    for line in content.lines() {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') || line.is_empty() {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            if let Some(env) = current.take() {
                envs.push(env);
            }
            if let Some(name) = line.strip_prefix("[env:").and_then(|s| s.strip_suffix(']')) {
                current = Some(PioEnv {
                    name: name.to_string(),
                    board: None,
                    framework: None,
                    platform: None,
                    monitor_speed: None,
                    upload_port: None,
                });
            }
            continue;
        }

        if let Some(env) = &mut current {
            if let Some((key, val)) = line.split_once('=') {
                let key = key.trim();
                let val = val.trim();
                match key {
                    "board" => env.board = Some(val.to_string()),
                    "framework" => env.framework = Some(val.to_string()),
                    "platform" => env.platform = Some(val.to_string()),
                    "monitor_speed" => env.monitor_speed = val.parse().ok(),
                    "upload_port" => env.upload_port = Some(val.to_string()),
                    _ => {}
                }
            }
        }
    }

    if let Some(env) = current {
        envs.push(env);
    }

    Ok(envs)
}

// ── Find pio binary ─────────────────────────────────────

pub fn find_pio() -> PathBuf {
    // Try standard PlatformIO penv path first
    let home = std::env::var("HOME").unwrap_or_default();
    let penv = PathBuf::from(&home).join(".platformio/penv/bin/pio");
    if penv.exists() {
        return penv;
    }
    // Fallback to PATH
    PathBuf::from("pio")
}

// ── Run a pio command (build/upload/clean) ──────────────

pub fn spawn_pio_command(
    args: &[&str],
    project_dir: &Path,
    tx: mpsc::UnboundedSender<AppEvent>,
) {
    let pio = find_pio();
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let dir = project_dir.to_path_buf();

    tokio::spawn(async move {
        let result = run_streamed(&pio, &args, &dir, &tx).await;
        let success = result.is_ok();
        let _ = tx.send(AppEvent::CommandFinished { success });
    });
}

async fn run_streamed(
    pio: &Path,
    args: &[String],
    dir: &Path,
    tx: &mpsc::UnboundedSender<AppEvent>,
) -> Result<()> {
    let mut child = Command::new(pio)
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()?;

    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();

    let tx2 = tx.clone();
    let stderr_handle = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = tx2.send(AppEvent::CommandOutput(line));
        }
    });

    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let _ = tx.send(AppEvent::CommandOutput(line));
    }

    stderr_handle.await?;
    let status = child.wait().await?;
    if !status.success() {
        anyhow::bail!("pio exited with {}", status);
    }
    Ok(())
}

// ── Serial monitor (direct tty, bidirectional) ──────────
//
// We talk to the serial port directly instead of shelling out to
// `pio device monitor`, which refuses to run with piped stdin/stdout.

use std::os::fd::RawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Handle to a live serial session.
pub struct SerialSession {
    write_tx: mpsc::UnboundedSender<String>,
    stop: Arc<AtomicBool>,
}

impl SerialSession {
    /// Send a line to the device.
    pub fn write_line(&self, line: &str) -> bool {
        self.write_tx.send(line.to_string()).is_ok()
    }

    /// Signal the reader thread to stop and close the port.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn baud_const(b: u32) -> Option<libc::speed_t> {
    Some(match b {
        1200 => libc::B1200,
        2400 => libc::B2400,
        4800 => libc::B4800,
        9600 => libc::B9600,
        19200 => libc::B19200,
        38400 => libc::B38400,
        57600 => libc::B57600,
        115200 => libc::B115200,
        230400 => libc::B230400,
        460800 => libc::B460800,
        921600 => libc::B921600,
        _ => return None,
    })
}

/// Open a tty in raw mode at the given baud rate, non-blocking.
fn open_serial(port: &str, baud: u32) -> Result<RawFd> {
    let speed = baud_const(baud)
        .ok_or_else(|| anyhow::anyhow!("unsupported baud rate {baud}"))?;
    let cpath = std::ffi::CString::new(port)
        .map_err(|_| anyhow::anyhow!("invalid port path: {port}"))?;

    let fd = unsafe {
        libc::open(
            cpath.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        anyhow::bail!(
            "cannot open {port}: {}",
            std::io::Error::last_os_error()
        );
    }

    // Safety: fd is an owned, valid file descriptor; tio is a plain POD.
    let mut tio: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(fd, &mut tio) } != 0 {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        anyhow::bail!("tcgetattr({port}) failed: {err}");
    }

    unsafe { libc::cfmakeraw(&mut tio) };
    tio.c_cflag |= libc::CLOCAL | libc::CREAD;
    tio.c_cflag &= !libc::CSTOPB;
    tio.c_cflag &= !libc::PARENB;
    tio.c_cc[libc::VMIN] = 0;
    tio.c_cc[libc::VTIME] = 0;

    if unsafe { libc::cfsetispeed(&mut tio, speed) } != 0
        || unsafe { libc::cfsetospeed(&mut tio, speed) } != 0
    {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        anyhow::bail!("cfset*speed({port}) failed: {err}");
    }

    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &tio) } != 0 {
        let err = std::io::Error::last_os_error();
        unsafe { libc::close(fd) };
        anyhow::bail!("tcsetattr({port}) failed: {err}");
    }

    Ok(fd)
}

/// Open the port and spawn reader/writer threads. Returns a session handle.
pub fn spawn_serial_monitor(
    port: &str,
    baud: u32,
    tx: mpsc::UnboundedSender<AppEvent>,
) -> Result<SerialSession> {
    let fd = open_serial(port, baud)?;
    let stop = Arc::new(AtomicBool::new(false));
    let (write_tx, mut write_rx) = mpsc::unbounded_channel::<String>();

    // Reader thread: poll the fd, split incoming bytes into lines.
    let fd_r = fd;
    let stop_r = Arc::clone(&stop);
    let tx_r = tx.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 2048];
        let mut pending = String::new();
        loop {
            if stop_r.load(Ordering::SeqCst) {
                break;
            }
            let mut pfd = libc::pollfd {
                fd: fd_r,
                events: libc::POLLIN,
                revents: 0,
            };
            // A 100ms timeout is not the source of latency: the read happens
            // as soon as poll reports readable. A shorter timeout was measured
            // to be *slower* (more wakeups competing with the redraw).
            let ready = unsafe { libc::poll(&mut pfd, 1, 100) };
            if ready > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let n = unsafe {
                    libc::read(fd_r, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                };
                if n > 0 {
                    pending.push_str(&String::from_utf8_lossy(&buf[..n as usize]));
                    while let Some(pos) = pending.find('\n') {
                        let line: String = pending.drain(..=pos).collect();
                        let line = line.trim_end_matches(['\r', '\n']).to_string();
                        let _ = tx_r.send(AppEvent::SerialLine(line));
                    }
                    // Publish the incomplete tail right away. A device that
                    // writes without a newline (progress bars, partial JSON)
                    // should show up immediately, not on the next terminator.
                    if !pending.is_empty() {
                        let _ = tx_r.send(AppEvent::SerialPartial(pending.clone()));
                    }
                } else if n < 0 {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() != Some(libc::EAGAIN) {
                        break;
                    }
                }
            }
        }
        unsafe { libc::close(fd_r) };

        // Only report a disconnect if the port dropped on its own.
        if !stop_r.load(Ordering::SeqCst) {
            let _ = tx_r.send(AppEvent::SerialClosed);
        }
    });

    // Writer thread: dup the fd and write lines coming from the UI.
    let fd_w = unsafe { libc::dup(fd) };
    std::thread::spawn(move || {
        while let Some(line) = write_rx.blocking_recv() {
            let data = format!("{line}\n");
            let mut off = 0usize;
            let bytes = data.as_bytes();
            while off < bytes.len() {
                let n = unsafe {
                    libc::write(
                        fd_w,
                        bytes[off..].as_ptr() as *const libc::c_void,
                        bytes.len() - off,
                    )
                };
                if n > 0 {
                    off += n as usize;
                } else {
                    let err = std::io::Error::last_os_error();
                    if err.raw_os_error() == Some(libc::EAGAIN) {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    break;
                }
            }
        }
        unsafe { libc::close(fd_w) };
    });

    Ok(SerialSession { write_tx, stop })
}

// ── List devices ────────────────────────────────────────

pub async fn list_devices() -> Vec<PioDevice> {
    let pio = find_pio();
    let output = Command::new(&pio)
        .args(["device", "list", "--json-output"])
        .output()
        .await;

    match output {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout);
            serde_json::from_str::<Vec<PioDevice>>(&text).unwrap_or_default()
        }
        Err(_) => Vec::new(),
    }
}

// ── List installed packages ─────────────────────────────

pub async fn list_packages(project_dir: &Path) -> Vec<PioPackage> {
    let pio = find_pio();
    let output = Command::new(&pio)
        .args(["pkg", "list"])
        .current_dir(project_dir)
        .output()
        .await;

    match output {
        Ok(out) => parse_pkg_list(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Vec::new(),
    }
}

fn parse_pkg_list(text: &str) -> Vec<PioPackage> {
    let mut packages = Vec::new();
    let mut current_kind = String::new();

    for line in text.lines() {
        let trimmed = line.trim();

        // Section headers like "Platform teensy @ 6.0.0" or "Libraries"
        if trimmed.starts_with("Platform ") || trimmed.starts_with("Libraries") {
            if trimmed.starts_with("Platform ") {
                current_kind = "platform".to_string();
            } else {
                current_kind = "library".to_string();
            }
        }

        // Tree entries like "├── name @ version" or "└── name @ version"
        if let Some(rest) = trimmed
            .strip_prefix("├── ")
            .or_else(|| trimmed.strip_prefix("└── "))
            .or_else(|| trimmed.strip_prefix("│   ├── "))
            .or_else(|| trimmed.strip_prefix("│   └── "))
        {
            if let Some((name, after_at)) = rest.split_once(" @ ") {
                let version = after_at
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string();
                packages.push(PioPackage {
                    name: name.to_string(),
                    version,
                    kind: current_kind.clone(),
                });
            }
        }
    }

    packages
}

// ── Search packages ─────────────────────────────────────

pub async fn search_packages(query: &str) -> Vec<PioPackage> {
    if query.is_empty() {
        return Vec::new();
    }
    let pio = find_pio();
    let output = Command::new(&pio)
        .args(["pkg", "search", query])
        .output()
        .await;

    match output {
        Ok(out) => parse_pkg_search(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => Vec::new(),
    }
}

fn parse_pkg_search(text: &str) -> Vec<PioPackage> {
    // Format:
    // owner/Name
    // Library • version • Published on ...
    // Description text
    let mut packages = Vec::new();
    let mut lines = text.lines().peekable();

    // Skip "Found N packages ..." header
    if let Some(first) = lines.peek() {
        if first.starts_with("Found ") {
            lines.next();
            // skip empty line after
            if let Some(l) = lines.peek() {
                if l.is_empty() {
                    lines.next();
                }
            }
        }
    }

    while let Some(line) = lines.next() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        // Name line: "owner/PackageName" or just "PackageName"
        let name = line.to_string();

        // Next line should be "Library • version • Published on ..."
        let version = if let Some(meta) = lines.next() {
            let meta = meta.trim();
            // Extract version between first two •
            let parts: Vec<&str> = meta.split('•').collect();
            if parts.len() >= 2 {
                parts[1].trim().to_string()
            } else {
                String::new()
            }
        } else {
            break;
        };

        // Description line (may be empty or missing)
        if let Some(desc) = lines.peek() {
            let desc = desc.trim();
            if !desc.is_empty() && !desc.contains('/') {
                lines.next(); // consume description
            }
        }

        packages.push(PioPackage {
            name,
            version,
            kind: "library".to_string(),
        });
    }

    packages
}

// ── Install/uninstall ───────────────────────────────────

pub fn spawn_pkg_install(
    name: &str,
    project_dir: &Path,
    tx: mpsc::UnboundedSender<AppEvent>,
) {
    let pio = find_pio();
    let name = name.to_string();
    let dir = project_dir.to_path_buf();

    tokio::spawn(async move {
        // `pio pkg install` takes the package via `-l`, not positionally.
        let result = run_streamed(
            &pio,
            &[
                "pkg".to_string(),
                "install".to_string(),
                "-l".to_string(),
                name,
            ],
            &dir,
            &tx,
        )
        .await;
        let _ = tx.send(AppEvent::CommandFinished {
            success: result.is_ok(),
        });
    });
}

pub fn spawn_pkg_uninstall(
    name: &str,
    project_dir: &Path,
    tx: mpsc::UnboundedSender<AppEvent>,
) {
    let pio = find_pio();
    let name = name.to_string();
    let dir = project_dir.to_path_buf();

    tokio::spawn(async move {
        // `pio pkg uninstall` also takes the package via `-l`.
        let result = run_streamed(
            &pio,
            &[
                "pkg".to_string(),
                "uninstall".to_string(),
                "-l".to_string(),
                name,
            ],
            &dir,
            &tx,
        )
        .await;
        let _ = tx.send(AppEvent::CommandFinished {
            success: result.is_ok(),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Open a pty pair, returning (master_fd, slave_path).
    fn pty_pair() -> (RawFd, String) {
        let mut master: libc::c_int = 0;
        let mut slave: libc::c_int = 0;
        let mut name = [0 as libc::c_char; 128];
        let ok = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                name.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        assert_eq!(ok, 0, "openpty failed");
        let path = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        unsafe { libc::close(slave) };
        (master, path)
    }

    fn read_master(fd: RawFd, want: usize) -> String {
        let mut out = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while out.len() < want && std::time::Instant::now() < deadline {
            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut pfd, 1, 100) } > 0 {
                let mut buf = [0u8; 512];
                let n = unsafe {
                    libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
                };
                if n > 0 {
                    out.push_str(&String::from_utf8_lossy(&buf[..n as usize]));
                }
            }
        }
        out
    }

    #[test]
    fn serial_monitor_reads_lines_and_writes() {
        let (master, slave_path) = pty_pair();
        let (tx, mut rx) = mpsc::unbounded_channel::<AppEvent>();

        let session = spawn_serial_monitor(&slave_path, 115200, tx).expect("spawn monitor");

        // Device -> monitor: write on the master side, monitor reads on slave.
        let payload = b"hello from device\n";
        let n = unsafe {
            libc::write(
                master,
                payload.as_ptr() as *const libc::c_void,
                payload.len(),
            )
        };
        assert_eq!(n as usize, payload.len(), "master write failed");

        // Expect the line via the event channel. The device sent a terminated
        // line, so it arrives as SerialLine (not CommandOutput, which is
        // reserved for `pio` command output).
        let mut got = None;
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            if let Ok(ev) = rx.try_recv() {
                if let AppEvent::SerialLine(l) = ev {
                    got = Some(l);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(got.as_deref(), Some("hello from device"));

        // An unterminated line must arrive as SerialPartial, so partial device
        // output is visible without waiting for a newline.
        let partial_payload = b"no-newline-yet";
        let n = unsafe {
            libc::write(
                master,
                partial_payload.as_ptr() as *const libc::c_void,
                partial_payload.len(),
            )
        };
        assert_eq!(n as usize, partial_payload.len(), "master write failed");

        let mut partial = None;
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            if let Ok(ev) = rx.try_recv() {
                if let AppEvent::SerialPartial(p) = ev {
                    partial = Some(p);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(partial.as_deref(), Some("no-newline-yet"));

        // Monitor -> device: UI write must surface on the master side.
        assert!(session.write_line("ping"));
        let seen = read_master(master, 5);
        assert!(seen.contains("ping"), "master saw: {seen:?}");

        session.stop();
        unsafe { libc::close(master) };
    }
}

