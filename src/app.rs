use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use tokio::sync::mpsc;

use crate::event::AppEvent;
use crate::pio::{self, PioDevice, PioEnv, PioPackage};

/// Maximum number of log lines kept per buffer. Older lines are dropped so
/// that rendering cost stays flat no matter how long the device talks.
const LOG_CAPACITY: usize = 20_000;

/// Lines are dropped in blocks rather than one at a time, so the trim cost is
/// amortised instead of paid on every line once the buffer is full.
const LOG_TRIM_BLOCK: usize = 1_000;

/// Drop the oldest lines once a buffer exceeds `LOG_CAPACITY`, keeping the
/// scroll position pointing at the same content.
fn trim_log(lines: &mut Vec<String>, scroll: &mut usize) {
    if lines.len() <= LOG_CAPACITY + LOG_TRIM_BLOCK {
        return;
    }
    let excess = lines.len() - LOG_CAPACITY;
    lines.drain(..excess);
    *scroll = scroll.saturating_sub(excess);
}

/// Build the `pio run -t upload` argument list, optionally pinning a port.
fn upload_args(env_name: &str, port: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "run".to_string(),
        "-t".to_string(),
        "upload".to_string(),
        "-e".to_string(),
        env_name.to_string(),
    ];
    if let Some(p) = port {
        args.push("--upload-port".to_string());
        args.push(p.to_string());
    }
    args
}

// ── Tabs ────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Project,
    Output,
    Library,
    Devices,
    Serial,
}

impl Tab {
    pub const ALL: &[Tab] = &[
        Tab::Project,
        Tab::Output,
        Tab::Library,
        Tab::Devices,
        Tab::Serial,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Project => "Project",
            Tab::Output => "Output",
            Tab::Library => "Libraries",
            Tab::Devices => "Devices",
            Tab::Serial => "Serial",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

// ── Input mode ──────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Search,       // library search bar
    SerialInput,  // typing into serial monitor
    PortInput,    // typing a serial port path
}

// ── Popup ───────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popup {
    PortPicker,
    PortPickerUploadMonitor,  // port picker but for upload+monitor flow
}

// ── Upload & Monitor phase ──────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadMonitorPhase {
    Uploading,
    Monitoring,
}

// ── Port picker option ──────────────────────────────────

/// One entry in the port picker. The port value is stored directly rather than
/// parsed back out of the display label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortOption {
    pub label: String,
    /// `None` means "let PlatformIO decide".
    pub value: Option<String>,
    /// Prompt the user to type a port instead of using `value`.
    pub type_prompt: bool,
    /// True when the value comes from `platformio.ini` for this environment.
    pub from_ini: bool,
}

// ── Library sub-view ────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryView {
    Installed,
    Search,
}

// ── App state ───────────────────────────────────────────

pub struct App {
    pub should_quit: bool,
    pub tab: Tab,
    pub input_mode: InputMode,

    // Project
    pub project_dir: PathBuf,
    pub has_project: bool,
    pub environments: Vec<PioEnv>,
    pub selected_env: usize,

    // Command output
    pub output_lines: Vec<String>,
    pub output_scroll: usize,
    /// While true, new output keeps the view pinned to the bottom. Scrolling up
    /// clears it so incoming lines no longer yank the view away.
    pub output_follow: bool,
    pub command_running: bool,
    pub last_command: String,
    pub last_success: Option<bool>,

    // Library
    pub lib_view: LibraryView,
    pub installed_pkgs: Vec<PioPackage>,
    pub search_query: String,
    pub search_results: Vec<PioPackage>,
    pub lib_selected: usize,
    pub lib_loading: bool,
    pub search_loading: bool,
    /// True while an install/uninstall is in flight, so the installed list can
    /// be refreshed once it finishes.
    pub pkg_op_running: bool,

    // Devices
    pub devices: Vec<PioDevice>,
    pub device_selected: usize,
    pub devices_loading: bool,
    pub selected_device_port: Option<String>,

    // Serial
    pub serial_lines: Vec<String>,
    pub serial_scroll: usize,
    /// Same semantics as `output_follow`, for the monitor pane.
    pub serial_follow: bool,
    /// The line currently being received, without its terminator. Rendered as
    /// the last row so partial output shows up immediately.
    pub serial_partial: Option<String>,
    pub serial_input: String,
    pub serial_session: Option<pio::SerialSession>,
    pub serial_active: bool,
    /// Port and baud of the live monitor, for the sidebar. Kept even after the
    /// session ends so the last-used values stay visible.
    pub serial_port: Option<String>,
    pub serial_baud: u32,

    // Upload & Monitor
    pub upload_monitor: Option<UploadMonitorPhase>,
    pub upload_monitor_port: Option<String>,
    pub upload_output_lines: Vec<String>,
    pub upload_output_scroll: usize,

    // Port picker popup
    pub popup: Option<Popup>,
    /// Wrap long log lines instead of clipping them. Applies to the Output tab
    /// and the monitor panes.
    pub wrap: bool,
    pub port_picker_items: Vec<PortOption>,
    pub port_picker_selected: usize,
    pub port_picker_loading: bool,
    /// Text being typed into the "type a port" entry.
    pub port_input: String,

    // Event channel (to spawn async commands)
    tx: mpsc::UnboundedSender<AppEvent>,

    /// Animation frame counter, advanced on each tick.
    pub frame: u64,
}

impl App {
    pub fn new(
        project_dir: PathBuf,
        has_project: bool,
        tx: mpsc::UnboundedSender<AppEvent>,
    ) -> Self {
        Self {
            should_quit: false,
            tab: Tab::Project,
            input_mode: InputMode::Normal,
            project_dir,
            has_project,
            environments: Vec::new(),
            selected_env: 0,
            output_lines: Vec::new(),
            output_scroll: 0,
            output_follow: true,
            command_running: false,
            last_command: String::new(),
            last_success: None,
            lib_view: LibraryView::Installed,
            installed_pkgs: Vec::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            lib_selected: 0,
            lib_loading: false,
            search_loading: false,
            pkg_op_running: false,
            devices: Vec::new(),
            device_selected: 0,
            devices_loading: false,
            selected_device_port: None,
            serial_lines: Vec::new(),
            serial_scroll: 0,
            serial_follow: true,
            serial_partial: None,
            serial_input: String::new(),
            serial_session: None,
            serial_active: false,
            serial_port: None,
            serial_baud: 115200,
            upload_monitor: None,
            upload_monitor_port: None,
            upload_output_lines: Vec::new(),
            upload_output_scroll: 0,
            popup: None,
            wrap: true,
            port_picker_items: Vec::new(),
            port_picker_selected: 0,
            port_picker_loading: false,
            port_input: String::new(),
            tx,
            frame: 0,
        }
    }

    // ── Init ────────────────────────────────────────────

    pub fn load_project(&mut self) {
        if !self.has_project {
            return;
        }
        let ini = self.project_dir.join("platformio.ini");
        match pio::parse_platformio_ini(&ini) {
            Ok(envs) => self.environments = envs,
            Err(e) => {
                self.output_lines
                    .push(format!("Error parsing platformio.ini: {e}"));
            }
        }
    }

    // ── Output ──────────────────────────────────────────

    pub fn push_output(&mut self, line: String) {
        self.output_lines.push(line);
        // Only chase the bottom while following; otherwise a scroll-up would be
        // undone by the very next line.
        if self.output_follow {
            self.output_scroll = self.output_lines.len().saturating_sub(1);
        }
        // Keep the log bounded. A chatty device would otherwise grow the
        // buffer without limit, and every frame would pay for the whole
        // history.
        trim_log(&mut self.output_lines, &mut self.output_scroll);

        // Upload & Monitor uploading phase: mirror the build log.
        if self.upload_monitor == Some(UploadMonitorPhase::Uploading) {
            let last = self.output_lines.last().cloned().unwrap_or_default();
            self.upload_output_lines.push(last);
            self.upload_output_scroll = self.upload_output_lines.len().saturating_sub(1);
            trim_log(&mut self.upload_output_lines, &mut self.upload_output_scroll);
        }
    }

    /// A complete line arriving from the serial device.
    ///
    /// Kept separate from `push_output`, which is also used for `pio` command
    /// output: mixing the two would put a build log line into the serial pane.
    pub fn push_serial_line(&mut self, line: String) {
        if !self.serial_active {
            return;
        }
        self.serial_lines.push(line);
        // The pending partial line has now been completed.
        self.serial_partial = None;
        if self.serial_follow {
            self.serial_scroll = self.serial_lines.len().saturating_sub(1);
        }
        trim_log(&mut self.serial_lines, &mut self.serial_scroll);
    }

    /// A line that has not been terminated yet. Shown as the last row.
    pub fn push_serial_partial(&mut self, text: String) {
        if !self.serial_active {
            return;
        }
        self.serial_partial = Some(text);
    }

    pub fn command_finished(&mut self, success: bool) {
        self.command_running = false;
        self.last_success = Some(success);
        let status = if success { "SUCCESS" } else { "FAILED" };
        self.output_lines.push(format!("== {status} =="));
        if self.output_follow {
            self.output_scroll = self.output_lines.len().saturating_sub(1);
        }

        // Upload & Monitor: upload done -> auto start serial
        if self.upload_monitor == Some(UploadMonitorPhase::Uploading) {
            self.upload_output_lines.push(format!("== {status} =="));
            self.upload_output_scroll = self.upload_output_lines.len().saturating_sub(1);

            if success {
                self.upload_monitor = Some(UploadMonitorPhase::Monitoring);
                self.start_serial_with_port(self.upload_monitor_port.clone());
            } else {
                self.upload_monitor = None;
            }
        }

        // An install/uninstall just finished: the installed list on the Library
        // tab is now stale, so reload it in the background.
        if self.pkg_op_running {
            self.pkg_op_running = false;
            if success && self.has_project {
                self.installed_pkgs.clear();
                self.refresh_installed();
            }
        }
    }

    /// The serial port dropped on its own. This is *not* a command result, so it
    /// must not disturb `command_running` — a build may still be in flight.
    pub fn on_serial_closed(&mut self) {
        if self.serial_session.is_none() && !self.serial_active {
            return;
        }
        self.serial_session = None;
        self.serial_active = false;
        self.input_mode = InputMode::Normal;

        if self.upload_monitor == Some(UploadMonitorPhase::Monitoring) {
            self.upload_monitor = None;
            self.serial_lines.push("-- Serial disconnected --".into());
        } else if self.upload_monitor.is_none() {
            self.serial_lines.push("-- Serial disconnected --".into());
        }
    }

    // ── Key handling ────────────────────────────────────
    //
    // Everything here is synchronous: long-running `pio` work is dispatched to
    // background tasks, so a keypress is handled and redrawn in one turn.

    pub fn handle_key(&mut self, key: KeyEvent) {
        // Only handle Press events
        if key.kind != KeyEventKind::Press {
            return;
        }

        // Typing a port must win over popup navigation: the popup is the
        // backdrop for the entry, not the key target. Without this, typed
        // characters get interpreted as popup commands.
        if self.input_mode == InputMode::PortInput {
            self.handle_port_input_key(key);
            return;
        }

        // Popup takes priority
        if self.popup.is_some() {
            self.handle_popup_key(key);
            return;
        }

        match self.input_mode {
            InputMode::Search => self.handle_search_key(key),
            InputMode::SerialInput => self.handle_serial_key(key),
            InputMode::PortInput => self.handle_port_input_key(key),
            InputMode::Normal => self.handle_normal_key(key),
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent) {
        match key.code {
            // Quit
            KeyCode::Char('q') => {
                if self.serial_active {
                    self.stop_serial();
                } else {
                    self.should_quit = true;
                }
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if self.command_running || self.serial_active {
                    self.stop_serial();
                    self.command_running = false;
                } else {
                    self.should_quit = true;
                }
            }

            // Tab navigation
            KeyCode::Tab => {
                let idx = self.tab.index();
                let next = (idx + 1) % Tab::ALL.len();
                self.tab = Tab::ALL[next];
                self.on_tab_enter();
            }
            KeyCode::BackTab => {
                let idx = self.tab.index();
                let next = if idx == 0 { Tab::ALL.len() - 1 } else { idx - 1 };
                self.tab = Tab::ALL[next];
                self.on_tab_enter();
            }
            KeyCode::Char('1') => { self.tab = Tab::Project; self.on_tab_enter(); }
            KeyCode::Char('2') => { self.tab = Tab::Output; self.on_tab_enter(); }
            KeyCode::Char('3') => { self.tab = Tab::Library; self.on_tab_enter(); }
            KeyCode::Char('4') => { self.tab = Tab::Devices; self.on_tab_enter(); }
            KeyCode::Char('5') => { self.tab = Tab::Serial; self.on_tab_enter(); }

            // Tab-specific keys
            _ => match self.tab {
                Tab::Project => self.handle_project_key(key),
                Tab::Output => self.handle_output_key(key),
                Tab::Library => self.handle_library_key(key),
                Tab::Devices => self.handle_devices_key(key),
                Tab::Serial => self.handle_serial_tab_key(key),
            },
        }
    }

    pub fn on_tab_enter(&mut self) {
        match self.tab {
            Tab::Devices => self.refresh_devices(),
            Tab::Library => {
                if self.installed_pkgs.is_empty() && self.has_project && !self.lib_loading {
                    self.refresh_installed();
                }
            }
            _ => {}
        }
    }

    // ── Background loaders ──────────────────────────────
    //
    // All `pio` invocations that can take a noticeable amount of time
    // (device scan, package list, network search) run off the event loop so
    // keypresses and redraws stay immediate.

    fn refresh_devices(&mut self) {
        self.devices_loading = true;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let mut devs = pio::list_devices().await;
            devs.retain(|d| d.description != "n/a");
            let _ = tx.send(AppEvent::DevicesLoaded(devs));
        });
    }

    fn refresh_installed(&mut self) {
        self.lib_loading = true;
        let tx = self.tx.clone();
        let dir = self.project_dir.clone();
        tokio::spawn(async move {
            let pkgs = pio::list_packages(&dir).await;
            let _ = tx.send(AppEvent::PackagesLoaded(pkgs));
        });
    }

    fn run_search(&mut self) {
        let query = self.search_query.clone();
        self.search_loading = true;
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let results = pio::search_packages(&query).await;
            let _ = tx.send(AppEvent::PackagesSearched(results));
        });
    }

    pub fn on_packages_loaded(&mut self, pkgs: Vec<PioPackage>) {
        self.lib_loading = false;
        // `pio pkg list` reports platforms, toolchains and libraries together.
        // Only libraries are installable/removable here, and trying to remove a
        // platform fails with an opaque PackageSpec error, so filter them out.
        self.installed_pkgs = pkgs.into_iter().filter(|p| p.kind == "library").collect();
        self.lib_selected = 0;
    }

    pub fn on_packages_searched(&mut self, pkgs: Vec<PioPackage>) {
        self.search_loading = false;
        self.search_results = pkgs;
        self.lib_selected = 0;
    }

    /// Advance animation frame. Called on every `Tick` so spinners keep moving
    /// even while a command runs and no terminal output arrives.
    pub fn on_tick(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    /// True while something is in flight; used to keep repainting.
    /// True when something on screen is actually animating, so a redraw is
    /// worth the cost.
    ///
    /// A live serial monitor on its own is *not* animated: new data triggers
    /// its own redraw. Only spinners need a periodic tick, and redrawing a
    /// static screen every 50ms would both waste CPU and add queueing delay
    /// to incoming output.
    pub fn needs_animation(&self) -> bool {
        self.command_running
            || self.devices_loading
            || self.lib_loading
            || self.search_loading
            || self.port_picker_loading
            || self.upload_monitor == Some(UploadMonitorPhase::Uploading)
    }

    // ── Project actions (shared by Project/Output/Serial views) ──

    /// Build / Upload / Upload+Monitor / Clean. Available from any view so the
    /// user never has to walk back to the Project tab to run the next step.
    ///
    /// Returns true when the key was a project action.
    fn handle_project_action(&mut self, key: KeyEvent) -> bool {
        if !self.has_project || self.environments.is_empty() {
            return false;
        }
        match key.code {
            KeyCode::Char('b') => {
                self.prepare_command_start();
                self.run_pio(&["run"]);
                true
            }
            KeyCode::Char('u') => {
                self.prepare_command_start();
                self.open_port_picker(Popup::PortPicker);
                true
            }
            KeyCode::Char('U') => {
                self.prepare_command_start();
                self.open_port_picker(Popup::PortPickerUploadMonitor);
                true
            }
            KeyCode::Char('x') => {
                self.prepare_command_start();
                self.run_pio(&["run", "-t", "clean"]);
                true
            }
            _ => false,
        }
    }

    /// Free the serial port before a flash/upload and drop out of the monitor
    /// split view. A build alone does not touch the port, so it leaves any live
    /// monitor running.
    fn prepare_command_start(&mut self) {
        if self.serial_session.is_some() {
            self.stop_serial();
        }
        self.upload_monitor = None;
    }

    // ── Project tab ─────────────────────────────────────

    fn handle_project_key(&mut self, key: KeyEvent) {
        if !self.has_project || self.command_running {
            return;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected_env = self.selected_env.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.environments.is_empty() {
                    self.selected_env =
                        (self.selected_env + 1).min(self.environments.len() - 1);
                }
            }
            KeyCode::Char('m') => self.start_serial(),
            _ => {
                self.handle_project_action(key);
            }
        }
    }

    fn run_pio(&mut self, base_args: &[&str]) {
        if self.environments.is_empty() {
            return;
        }
        let env_name = &self.environments[self.selected_env].name;
        let mut args: Vec<&str> = base_args.to_vec();
        args.push("-e");
        // We need to handle the borrow carefully
        let env_name = env_name.clone();
        let label = match base_args {
            ["run"] => format!("Build ({env_name})"),
            ["run", "-t", "upload"] => format!("Upload ({env_name})"),
            ["run", "-t", "clean"] => format!("Clean ({env_name})"),
            _ => format!("pio {}", base_args.join(" ")),
        };

        self.output_lines.clear();
        self.output_lines.push(format!("── {label} ──"));
        self.output_scroll = 0;
        self.output_follow = true;
        self.command_running = true;
        self.last_command = label;
        self.last_success = None;
        self.tab = Tab::Output;

        let mut full_args: Vec<String> = base_args.iter().map(|s| s.to_string()).collect();
        full_args.push("-e".to_string());
        full_args.push(env_name);
        let full_refs: Vec<&str> = full_args.iter().map(|s| s.as_str()).collect();

        pio::spawn_pio_command(&full_refs, &self.project_dir, self.tx.clone());
    }

    // ── Port picker popup ──────────────────────────────

    fn open_port_picker(&mut self, kind: Popup) {
        if self.environments.is_empty() || self.command_running {
            return;
        }
        self.popup = Some(kind);
        self.port_picker_selected = 0;
        self.port_input.clear();
        self.port_picker_items = self.port_options(None);
        // The list is usable right away: the environment's own port and the
        // typed entry need no device scan. The scan only adds detected boards.
        self.refresh_devices();
        self.port_picker_loading = self.devices_loading;
    }

    /// Options for the picker. `devices` adds detected ports when available.
    fn port_options(&self, devices: Option<&[PioDevice]>) -> Vec<PortOption> {
        let mut opts = vec![PortOption {
            label: "Auto (detect)".to_string(),
            value: None,
            type_prompt: false,
            from_ini: false,
        }];

        // The environment's configured port first — this is the "custom port
        // per environment" workflow, and it needs no scanning.
        if let Some(port) = self
            .environments
            .get(self.selected_env)
            .and_then(|e| e.upload_port.clone())
        {
            opts.push(PortOption {
                label: format!("{port}  (from platformio.ini)"),
                value: Some(port),
                type_prompt: false,
                from_ini: true,
            });
        }

        if let Some(devs) = devices {
            for dev in devs {
                // Skip a duplicate of the ini port.
                if opts
                    .iter()
                    .any(|o| o.value.as_deref() == Some(dev.port.as_str()))
                {
                    continue;
                }
                let label = if dev.description.is_empty() || dev.description == "n/a" {
                    dev.port.clone()
                } else {
                    format!("{}  {}", dev.port, dev.description)
                };
                opts.push(PortOption {
                    label,
                    value: Some(dev.port.clone()),
                    type_prompt: false,
                    from_ini: false,
                });
            }
        }

        // Escape hatch for anything PlatformIO does not report (e.g. a udev
        // symlink, a /tmp pty, a socket).
        opts.push(PortOption {
            label: "Type a port...".to_string(),
            value: None,
            type_prompt: true,
            from_ini: false,
        });

        opts
    }

    pub fn on_devices_loaded(&mut self, devs: Vec<PioDevice>) {
        self.devices_loading = false;
        self.port_picker_loading = false;
        // Rebuild from the freshly scanned devices, keeping ini + typed entries.
        self.port_picker_items = self.port_options(Some(&devs));
        self.devices = devs;
    }

    fn handle_popup_key(&mut self, key: KeyEvent) {
        match self.popup {
            Some(Popup::PortPicker) | Some(Popup::PortPickerUploadMonitor) => {
                self.handle_port_picker_key(key)
            }
            None => {}
        }
    }

    fn handle_port_picker_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.popup = None;
                self.port_input.clear();
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.port_picker_selected = self.port_picker_selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.port_picker_items.is_empty() {
                    self.port_picker_selected =
                        (self.port_picker_selected + 1).min(self.port_picker_items.len() - 1);
                }
            }
            // Entry point for a port PlatformIO does not report.
            KeyCode::Char('p') | KeyCode::Char('/') => {
                self.port_input.clear();
                self.input_mode = InputMode::PortInput;
            }
            KeyCode::Enter => {
                let Some(opt) = self.port_picker_items.get(self.port_picker_selected) else {
                    return;
                };
                if opt.type_prompt {
                    self.port_input.clear();
                    self.input_mode = InputMode::PortInput;
                    return;
                }
                let port = opt.value.clone();
                let mode = self.popup;
                self.popup = None;
                match mode {
                    Some(Popup::PortPickerUploadMonitor) => self.upload_and_monitor(port),
                    _ => self.upload_with_port(port),
                }
            }
            _ => {}
        }
    }

    fn handle_port_input_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
                self.port_input.clear();
            }
            KeyCode::Backspace => {
                self.port_input.pop();
            }
            KeyCode::Enter => {
                let typed = self.port_input.trim().to_string();
                self.input_mode = InputMode::Normal;
                self.port_input.clear();
                if typed.is_empty() {
                    return;
                }
                let mode = self.popup;
                self.popup = None;
                match mode {
                    Some(Popup::PortPickerUploadMonitor) => self.upload_and_monitor(Some(typed)),
                    _ => self.upload_with_port(Some(typed)),
                }
            }
            KeyCode::Char(c) => {
                self.port_input.push(c);
            }
            _ => {}
        }
    }

    fn upload_with_port(&mut self, port: Option<String>) {
        if self.environments.is_empty() {
            return;
        }
        let env_name = self.environments[self.selected_env].name.clone();
        let port_label = port.as_deref().unwrap_or("auto");
        let label = format!("Upload ({env_name}) -> {port_label}");

        self.output_lines.clear();
        self.output_lines.push(format!("-- {label} --"));
        self.output_scroll = 0;
        self.output_follow = true;
        self.command_running = true;
        self.last_command = label;
        self.last_success = None;
        self.tab = Tab::Output;

        let full_args = upload_args(&env_name, port.as_deref());
        let full_refs: Vec<&str> = full_args.iter().map(|s| s.as_str()).collect();
        pio::spawn_pio_command(&full_refs, &self.project_dir, self.tx.clone());
    }

    /// Upload, then automatically start the serial monitor on success.
    /// Uses the dedicated split-pane view on the Serial tab.
    fn upload_and_monitor(&mut self, port: Option<String>) {
        if self.environments.is_empty() {
            return;
        }
        let env_name = self.environments[self.selected_env].name.clone();
        let port_label = port.as_deref().unwrap_or("auto");
        let label = format!("Upload+Monitor ({env_name}) -> {port_label}");

        self.upload_monitor = Some(UploadMonitorPhase::Uploading);
        self.upload_monitor_port = port.clone();
        self.upload_output_lines.clear();
        self.upload_output_lines.push(format!("-- {label} --"));
        self.upload_output_scroll = 0;

        self.output_lines.clear();
        self.output_lines.push(format!("-- {label} --"));
        self.output_scroll = 0;
        self.output_follow = true;
        self.command_running = true;
        self.last_command = label;
        self.last_success = None;
        self.tab = Tab::Serial;

        let full_args = upload_args(&env_name, port.as_deref());
        let full_refs: Vec<&str> = full_args.iter().map(|s| s.as_str()).collect();
        pio::spawn_pio_command(&full_refs, &self.project_dir, self.tx.clone());
    }

    // ── Output tab ──────────────────────────────────────

    fn handle_output_key(&mut self, key: KeyEvent) {
        match key.code {
            // Repeat the previous step without leaving this tab.
            KeyCode::Char('b') | KeyCode::Char('u') | KeyCode::Char('U') | KeyCode::Char('x')
                if !self.command_running =>
            {
                self.handle_project_action(key);
            }
            KeyCode::Char('w') => self.wrap = !self.wrap,
            KeyCode::Up | KeyCode::Char('k') => {
                self.output_follow = false;
                self.output_scroll = self.output_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let max = self.output_lines.len().saturating_sub(1);
                self.output_scroll = (self.output_scroll + 1).min(max);
                // Reaching the last line resumes following.
                self.output_follow = self.output_scroll >= max;
            }
            KeyCode::Home | KeyCode::Char('g') => {
                self.output_follow = false;
                self.output_scroll = 0;
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.output_follow = true;
                self.output_scroll = self.output_lines.len().saturating_sub(1);
            }
            _ => {}
        }
    }

    // ── Library tab ─────────────────────────────────────

    fn handle_library_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('/') => {
                self.input_mode = InputMode::Search;
                self.lib_view = LibraryView::Search;
                self.search_query.clear();
                self.search_results.clear();
                self.lib_selected = 0;
            }
            KeyCode::Char('r') => {
                // Refresh installed (background; UI stays responsive)
                self.refresh_installed();
                self.lib_view = LibraryView::Installed;
                self.lib_selected = 0;
            }
            KeyCode::Char('i') => {
                // Install selected search result
                if self.lib_view == LibraryView::Search && !self.search_results.is_empty() {
                    let pkg = &self.search_results[self.lib_selected];
                    let name = pkg.name.clone();
                    self.output_lines.clear();
                    self.output_lines.push(format!("-- Installing {name} --"));
                    self.command_running = true;
                    self.pkg_op_running = true;
                    self.tab = Tab::Output;
                    pio::spawn_pkg_install(&name, &self.project_dir, self.tx.clone());
                }
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                // Uninstall selected installed package
                if self.lib_view == LibraryView::Installed && !self.installed_pkgs.is_empty() {
                    let pkg = &self.installed_pkgs[self.lib_selected];
                    let name = pkg.name.clone();
                    self.output_lines.clear();
                    self.output_lines.push(format!("-- Uninstalling {name} --"));
                    self.command_running = true;
                    self.pkg_op_running = true;
                    self.tab = Tab::Output;
                    pio::spawn_pkg_uninstall(&name, &self.project_dir, self.tx.clone());
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.lib_selected = self.lib_selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let max = match self.lib_view {
                    LibraryView::Installed => self.installed_pkgs.len(),
                    LibraryView::Search => self.search_results.len(),
                };
                if max > 0 {
                    self.lib_selected = (self.lib_selected + 1).min(max - 1);
                }
            }
            KeyCode::Esc => {
                self.lib_view = LibraryView::Installed;
                self.lib_selected = 0;
            }
            _ => {}
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Enter => {
                self.input_mode = InputMode::Normal;
                if !self.search_query.is_empty() {
                    // Network query runs in the background.
                    self.run_search();
                }
            }
            KeyCode::Backspace => {
                self.search_query.pop();
            }
            KeyCode::Char(c) => {
                self.search_query.push(c);
            }
            _ => {}
        }
    }

    // ── Devices tab ─────────────────────────────────────

    fn handle_devices_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.device_selected = self.device_selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.devices.is_empty() {
                    self.device_selected =
                        (self.device_selected + 1).min(self.devices.len() - 1);
                }
            }
            KeyCode::Char('r') => {
                self.refresh_devices();
                self.device_selected = 0;
            }
            KeyCode::Enter => {
                // Pin the highlighted device for the serial monitor.
                if let Some(dev) = self.devices.get(self.device_selected) {
                    self.selected_device_port = Some(dev.port.clone());
                    self.tab = Tab::Serial;
                }
            }
            _ => {}
        }
    }

    // ── Serial tab ──────────────────────────────────────

    fn handle_serial_tab_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('m') if !self.serial_active && self.upload_monitor.is_none() => {
                self.start_serial();
            }
            KeyCode::Char('s') if self.serial_active => {
                self.stop_serial();
            }
            KeyCode::Char('i') if self.serial_active => {
                self.input_mode = InputMode::SerialInput;
            }
            // Abort the upload+monitor pipeline regardless of phase.
            KeyCode::Esc if self.upload_monitor.is_some() => {
                self.upload_monitor = None;
                self.upload_monitor_port = None;
                if self.serial_session.is_some() {
                    self.stop_serial();
                }
            }
            // Reflash or rebuild straight from the monitor view; this releases
            // the port first so the upload can claim it.
            KeyCode::Char('b') | KeyCode::Char('u') | KeyCode::Char('U')
                if !self.command_running =>
            {
                self.handle_project_action(key);
            }
            KeyCode::Char('x') if !self.command_running => {
                self.handle_project_action(key);
            }
            KeyCode::Char('w') => self.wrap = !self.wrap,
            KeyCode::Up | KeyCode::Char('k') => {
                self.serial_follow = false;
                self.serial_scroll = self.serial_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let max = self.serial_lines.len().saturating_sub(1);
                self.serial_scroll = (self.serial_scroll + 1).min(max);
                self.serial_follow = self.serial_scroll >= max;
            }
            KeyCode::Home | KeyCode::Char('g') => {
                self.serial_follow = false;
                self.serial_scroll = 0;
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.serial_follow = true;
                self.serial_scroll = self.serial_lines.len().saturating_sub(1);
            }
            _ => {}
        }
    }

    fn handle_serial_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Enter => {
                if let Some(session) = &self.serial_session {
                    session.write_line(&self.serial_input);
                }
                self.serial_input.clear();
            }
            KeyCode::Backspace => {
                self.serial_input.pop();
            }
            KeyCode::Char(c) => {
                self.serial_input.push(c);
            }
            _ => {}
        }
    }

    fn start_serial(&mut self) {
        let pinned = self.selected_device_port.clone();
        self.start_serial_with_port(pinned);
    }

    fn start_serial_with_port(&mut self, explicit_port: Option<String>) {
        if self.environments.is_empty() {
            return;
        }
        let env = &self.environments[self.selected_env];
        let port = explicit_port
            .or_else(|| env.upload_port.clone())
            .or_else(|| self.devices.first().map(|d| d.port.clone()))
            .unwrap_or_else(|| "/dev/ttyUSB0".to_string());
        let baud = env.monitor_speed.unwrap_or(115200);

        self.serial_lines.clear();
        self.serial_lines
            .push(format!("-- Connecting to {port} @ {baud} --"));
        self.serial_scroll = 0;
        self.serial_follow = true;
        self.serial_active = true;
        self.serial_port = Some(port.clone());
        self.serial_baud = baud;

        // Only switch tab for standalone monitor, not upload+monitor split view
        if self.upload_monitor.is_none() {
            self.tab = Tab::Serial;
        }

        match pio::spawn_serial_monitor(&port, baud, self.tx.clone()) {
            Ok(session) => {
                self.serial_session = Some(session);
            }
            Err(e) => {
                self.serial_active = false;
                let msg = format!("-- Failed to open {port}: {e} --");
                self.serial_lines.push(msg.clone());
                if self.upload_monitor.is_some() {
                    self.upload_monitor = None;
                }
            }
        }
    }

    fn stop_serial(&mut self) {
        if let Some(session) = self.serial_session.take() {
            session.stop();
        }
        self.serial_active = false;
        // Leaving the split view entirely
        self.upload_monitor = None;
    }

    // ── Status bar helpers ──────────────────────────────

    pub fn status_text(&self) -> String {
        if let Some(phase) = self.upload_monitor {
            let port = self.upload_monitor_port.as_deref().unwrap_or("auto");
            let env = self
                .environments
                .get(self.selected_env)
                .map(|e| e.name.as_str())
                .unwrap_or("?");
            return match phase {
                UploadMonitorPhase::Uploading => {
                    format!("Uploading {env} -> {port} (auto-open monitor after)")
                }
                UploadMonitorPhase::Monitoring => {
                    format!("Monitoring {port} - upload complete")
                }
            };
        }
        if self.command_running {
            return format!("Running: {}", self.last_command);
        }
        if self.serial_active {
            return "Serial monitor active".to_string();
        }
        if let Some(ok) = self.last_success {
            let icon = if ok { "OK" } else { "ERR" };
            return format!("{icon} {}", self.last_command);
        }
        if self.has_project {
            format!("Ready - {}", self.project_dir.display())
        } else {
            "No platformio.ini found. Pass project path as argument.".to_string()
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop_serial();
    }
}
