<p align="center">
  <img src="docs/demo.svg" alt="pio-tui showing an upload followed by a live serial monitor" width="900">
</p>

# pio-tui

A terminal interface for PlatformIO projects. Pick an environment, build it, flash it, and read the serial output without leaving the keyboard.

Everything runs against the `pio` binary you already have. `pio-tui` parses `platformio.ini` for environments and ports, streams command output into a log pane, and opens the serial device directly so the monitor stays interactive.

## Features

- Build, clean, upload, and upload-then-monitor the selected environment.
- Port picker with the port from `platformio.ini`, boards reported by `pio device list`, and a manual entry for paths PlatformIO does not detect.
- Serial monitor that shows partial lines as they arrive and sends typed lines back to the device.
- Upload and Monitor view that flashes the board, then starts the monitor when the upload succeeds.
- Libraries tab with installed libraries, registry search, and install or uninstall.
- Devices tab backed by `pio device list`.
- Log panes with follow mode, wrapping, line numbers, and a 20,000 line cap.
- `pio` work runs in background tasks, so keys and redraws stay responsive during a build.
- Sidebar on wide terminals, plain tab bar on narrow ones.

<p align="center">
  <img src="docs/portpicker.svg" alt="pio-tui port picker with an environment port, a detected board, and a manual entry" width="900">
</p>

## Requirements

- Linux or another Unix system. The serial monitor uses termios through `libc`.
- A Rust toolchain with edition 2024 support (Rust 1.85 or newer).
- PlatformIO Core. The app looks for `~/.platformio/penv/bin/pio` first, then `pio` on `PATH`.
- A project directory containing `platformio.ini`.
- Permission to open the serial device, usually membership in the `uucp` or `dialout` group.

## Build and run

```bash
cargo build --release
./target/release/pio-tui /path/to/firmware
```

> [!NOTE]
> The package is named `platformio-tui`; the binary it builds is `pio-tui`.

`cargo install --path .` also works and puts `pio-tui` on `PATH`.

## Usage

```bash
pio-tui                 # current directory
pio-tui ~/src/firmware  # another project
```

If the directory has no `platformio.ini`, the Project tab says so and the rest of the app still opens.

## Views

| Key | View | Contents |
| --- | --- | --- |
| `1` | Project | Environments from `platformio.ini`, with board, platform, framework, configured port, and baud. |
| `2` | Output | Streamed stdout and stderr from the last `pio` command. |
| `3` | Libraries | Installed libraries and registry search. |
| `4` | Devices | Boards reported by `pio device list`. |
| `5` | Serial | Serial monitor, or the upload and monitor split view. |

## Keys

These work in normal mode in every view:

| Key | Action |
| --- | --- |
| `1` to `5` | Jump to a view. |
| `Tab` / `Shift-Tab` | Cycle through views. |
| `q` | Stop a running monitor, or quit when nothing is running. |
| `Ctrl-C` | Stop the monitor, or quit when idle. It does not terminate a running build. |

Project view:

| Key | Action |
| --- | --- |
| `j` / `k`, arrows | Select an environment. |
| `b` | Build. |
| `u` | Upload, after picking a port. |
| `U` | Upload and monitor, after picking a port. |
| `x` | Clean. |
| `m` | Start the serial monitor. |

Output view:

| Key | Action |
| --- | --- |
| `b`, `u`, `U`, `x` | Run the same project actions without leaving the log. |
| `j` / `k` | Scroll. Scrolling up stops the view from following new output. |
| `g` / `G` | Jump to the top or back to the bottom and follow. |
| `w` | Toggle line wrapping. |

Libraries view:

| Key | Action |
| --- | --- |
| `/` | Open the registry search. |
| `Enter` | Submit the query. Search uses the PlatformIO registry, so it needs network access. |
| `i` | Install the selected search result. |
| `d` / `Delete` | Uninstall the selected installed library. |
| `r` | Reload the installed list. |
| `Esc` | Exit search input. Press it again to return to installed libraries. |
| `j` / `k` | Select an entry. |

Devices view:

| Key | Action |
| --- | --- |
| `r` | Rescan devices. |
| `Enter` | Pin the selected device and switch to the Serial view. |
| `j` / `k` | Select a device. |

Serial view:

| Key | Action |
| --- | --- |
| `m` | Connect the monitor. |
| `s` | Stop the monitor. |
| `i` | Type into the serial input box. `Enter` sends the line, `Esc` leaves input mode. |
| `b`, `u`, `U`, `x` | Rebuild, reflash, reflash and monitor, or clean. A live monitor is closed first. |
| `j` / `k` | Scroll. |
| `g` / `G` | Jump to the top or resume following. |
| `w` | Toggle line wrapping. |
| `Esc` | Abort an upload and monitor run. |

Port picker:

| Key | Action |
| --- | --- |
| `j` / `k` | Move through ports. |
| `Enter` | Use the selected port. |
| `p` or `/` | Type a port path. |
| `Esc` | Cancel. |

## Serial monitor

The monitor opens the tty directly instead of running `pio device monitor`, which refuses to work with piped stdin and stdout. It reads in a background thread, splits input on newlines, and publishes an incomplete line right away so progress output and partial JSON show up before the terminator arrives.

The port comes from the device pinned on the Devices tab, then `upload_port` for the selected environment, then the first detected board, then `/dev/ttyUSB0`. The baud rate comes from `monitor_speed` and defaults to 115200. The accepted rates are 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, and 921600.

## platformio.ini

For each `[env:name]` section the app reads:

```ini
[env:teensy]
board = teensy41
framework = arduino
platform = teensy
monitor_speed = 115200
upload_port = /dev/ttyACM0
```

`extends` and defaults from the global `[env]` section are not resolved. If an environment inherits its board or port, the Project tab shows `?` or omits the field.

## How it works

The event loop redraws only when something changes, and the animation ticker runs only while a spinner is on screen, so an idle window costs nothing. Device scans, package listings, registry searches, and builds each run in a separate `tokio` task that reports back over a channel. Output bursts are drained in batches so a chatty device does not force one redraw per line.

## Limitations

- `pio` runs with stdin closed. A command that prompts for input cannot be answered from the interface, so it may fail or wait until it times out.
- Uploads and installs do not pass `--noconfirm`, so PlatformIO may still ask for confirmation.
- Library install and uninstall handle libraries only. Platforms and toolchains from `pio pkg list` are filtered out.
- The sidebar shows at most three environments; the Project tab lists all of them.
- There is no config file. Behavior comes from `platformio.ini` and the optional project path argument.

## Development

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets --all-features
```

The serial monitor test opens a pseudo-terminal, so it needs no attached hardware.
