<p align="center">
  <img src="docs/demo.svg" alt="pio-tui showing a finished build in the build log" width="770">
</p>

# pio-tui

*Build, flash, and monitor PlatformIO projects without leaving the terminal.*

[Features](#features) · [Install](#install) · [Usage](#usage) · [Keys](#keys) · [Serial monitor](#serial-monitor)

pio-tui is a terminal interface for PlatformIO. It reads `platformio.ini` for your environments, runs builds and uploads against the `pio` binary you already have, streams command output into a scrollable log, and opens the serial device directly so the monitor stays interactive while output arrives.

<p align="center">
  <img src="docs/portpicker.svg" alt="pio-tui port picker with the configured port and detected boards" width="770">
</p>

## Features

- Build, clean, upload, or upload-then-monitor the selected environment, from any view.
- Port picker with the port from `platformio.ini`, boards reported by `pio device list`, and a manual entry for paths PlatformIO does not detect.
- Serial monitor that reads the tty directly, shows partial lines as they arrive, and sends typed lines back to the device.
- Upload & monitor view that flashes the board and opens the monitor when the flash succeeds.
- Libraries tab with installed libraries, registry search, install and uninstall.
- Devices tab backed by `pio device list`, with pinning for the monitor.
- Log panes with follow mode, wrapping, line numbers, and a 20,000 line cap.
- Sidebar on wide terminals, plain tab bar on narrow ones.

## Requirements

- Linux. The serial monitor talks to the tty through `golang.org/x/sys/unix`.
- Go 1.26 or newer.
- PlatformIO Core. pio-tui looks for `~/.platformio/penv/bin/pio` first, then `pio` on `PATH`.
- A project directory containing `platformio.ini`.

> [!NOTE]
> Opening the serial device usually requires membership in the `uucp` or `dialout` group.

## Install

```bash
go install pio-tui/cmd/pio-tui@latest
```

Or build from a checkout:

```bash
go build -o pio-tui ./cmd/pio-tui
```

## Usage

```bash
pio-tui                 # current directory
pio-tui ~/src/firmware  # another project
```

Without a `platformio.ini`, the Project tab says so and the rest of the app still opens.

## Views

| Key | View | Contents |
| --- | --- | --- |
| `1` | Project | Environments from `platformio.ini`, with board, platform, framework, port, and baud. |
| `2` | Output | Streamed stdout and stderr from the last `pio` command. |
| `3` | Libraries | Installed libraries and registry search. |
| `4` | Devices | Boards reported by `pio device list`. |
| `5` | Serial | Serial monitor, or the upload & monitor split view. |

## Keys

These work in every view:

| Key | Action |
| --- | --- |
| `1` to `5` | Jump to a view. |
| `Tab` / `Shift-Tab` | Cycle through views. |
| `q` | Stop a running monitor, or quit when nothing is running. |
| `Ctrl-C` | Stop the monitor, or quit when idle. A running build is not killed. |

Project view:

| Key | Action |
| --- | --- |
| `j` / `k`, arrows | Select an environment. |
| `b` | Build. |
| `u` / `U` | Upload, or upload and monitor, after picking a port. |
| `x` | Clean. |
| `m` | Start the serial monitor. |

Output view:

| Key | Action |
| --- | --- |
| `b`, `u`, `U`, `x` | Run the same project actions without leaving the log. |
| `j` / `k` | Scroll. Scrolling up pauses following. |
| `g` / `G` | Jump to the top, or back to the bottom and follow. |
| `w` | Toggle line wrapping. |

Libraries view:

| Key | Action |
| --- | --- |
| `/` | Open the registry search. `Enter` submits; the registry needs network access. |
| `i` | Install the selected search result. |
| `d` | Uninstall the selected installed library. |
| `r` | Reload the installed list. |
| `Esc` | Leave search input, then return to installed libraries. |

Devices view:

| Key | Action |
| --- | --- |
| `r` | Rescan devices. |
| `Enter` | Pin the selected device and switch to the Serial view. |

Serial view:

| Key | Action |
| --- | --- |
| `m` / `s` | Connect or stop the monitor. |
| `i` | Type into the serial input box. `Enter` sends the line, `Esc` leaves input mode. |
| `b`, `u`, `U`, `x` | Rebuild, reflash, reflash and monitor, or clean. A live monitor is closed first. |
| `j` / `k`, `g` / `G`, `w` | Scroll, follow, and wrap, same as the Output view. |
| `Esc` | Abort an upload and monitor run. |

Port picker:

| Key | Action |
| --- | --- |
| `j` / `k` | Move through ports. |
| `Enter` | Use the selected port. |
| `p` | Type a port path, for example `/dev/serial/by-id/...`. |
| `Esc` | Cancel. |

## Serial monitor

The monitor opens the tty directly instead of running `pio device monitor`, which refuses to work with piped stdin and stdout. A background goroutine polls the file descriptor, splits input on newlines, and shows an incomplete line right away, so progress output and partial JSON appear before the terminator arrives.

The port comes from the device pinned on the Devices tab, then `upload_port` for the selected environment, then the first detected board, then `/dev/ttyUSB0`. The baud rate comes from `monitor_speed` and defaults to 115200. Accepted rates: 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, and 921600.

## platformio.ini

For each `[env:name]` section, pio-tui reads:

```ini
[env:teensy]
board = teensy41
framework = arduino
platform = teensy
monitor_speed = 115200
upload_port = /dev/ttyACM0
```

`extends` and defaults from the global `[env]` section are not resolved. If an environment inherits its board or port, the Project tab shows `?` or omits the field.

## Limitations

- `pio` runs with stdin closed, so a command that prompts for input may fail or wait until it times out.
- Library install and uninstall handle libraries only; platforms and toolchains from `pio pkg list` are filtered out.
- The sidebar shows at most three environments; the Project tab lists all of them.
- There is no config file. Behavior comes from `platformio.ini` and the optional project path argument.

## Development

```bash
go build ./cmd/pio-tui
go vet ./...
gofmt -l .
```

The layout lives in `internal/app` (model, key handling, rendering), `internal/pio` (CLI wrapper and ini parsing), `internal/serial` (direct serial access), and `internal/theme` (palette and panel rendering).
