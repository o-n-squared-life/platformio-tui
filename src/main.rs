mod app;
mod event;
mod pio;
mod ui;

use std::io;
use std::path::PathBuf;

use anyhow::Result;
use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::prelude::*;

use app::App;
use event::{AppEvent, EventHandler};

/// Maximum number of queued output events consumed in one turn. Bounds how
/// long a burst can delay the next redraw. Kept modest so a heavy flood still
/// produces frequent frames rather than one long stall.
const MAX_DRAIN_BATCH: usize = 256;

/// Batch size used when a lot of output is already queued. A big backlog is
/// cheaper to consume in one go: each batch costs one full redraw, so many
/// small batches mean many redraws for the same data.
const MAX_DRAIN_BATCH_LARGE: usize = 8_192;

#[tokio::main]
async fn main() -> Result<()> {
    let project_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    // Find platformio.ini
    let ini_path = project_dir.join("platformio.ini");
    let (project_dir, has_project) = if ini_path.exists() {
        (project_dir, true)
    } else {
        (project_dir, false)
    };

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let events = EventHandler::new();
    let mut app = App::new(project_dir, has_project, events.tx());

    let result = run(&mut terminal, &mut app, events).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

/// Consume already-queued output events in one turn.
///
/// A device that emits hundreds of lines a second would otherwise cost one
/// full redraw per line: a 400-line burst measured at ~700KB of terminal
/// output before this existed. Batches are bounded by the backlog depth so a
/// deep queue is consumed in one pass, while a shallow one is consumed in
/// small steps and the UI keeps updating.
///
/// Returns true when a key event was handled, which needs a redraw.
fn drain_burst(app: &mut App, events: &mut EventHandler) -> bool {
    let limit = if events.pending() > 512 {
        MAX_DRAIN_BATCH_LARGE
    } else {
        MAX_DRAIN_BATCH
    };
    let mut drained = 0usize;
    let mut key_seen = false;

    while drained < limit {
        let Some(ev) = events.try_next() else { break };
        match ev {
            // Input never waits behind a flood of output.
            AppEvent::Key(key) => {
                app.handle_key(key);
                key_seen = true;
                break;
            }
            AppEvent::CommandOutput(l) => {
                app.push_output(l);
                drained += 1;
            }
            AppEvent::SerialLine(l) => {
                app.push_serial_line(l);
                drained += 1;
            }
            AppEvent::SerialPartial(p) => app.push_serial_partial(p),
            AppEvent::CommandFinished { success } => app.command_finished(success),
            AppEvent::SerialClosed => app.on_serial_closed(),
            _ => {}
        }
    }
    key_seen
}

async fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    mut events: EventHandler,
) -> Result<()> {
    app.load_project();
    app.on_tab_enter();

    // Draw once up front, then only when something actually changed.
    terminal.draw(|frame| ui::render(frame, app))?;
    let mut needs_redraw = false;

    // The animation ticker exists only while an animation is on screen, so an
    // idle UI wakes for nothing and burns no CPU.
    let mut ticker: Option<event::BusyTicker> = None;

    loop {
        if needs_redraw {
            terminal.draw(|frame| ui::render(frame, app))?;
            needs_redraw = false;
        }

        // Start/stop the ticker to match whether anything is actually
        // animating on screen. A live monitor with no spinner does not need
        // a periodic redraw — new output triggers its own.
        let busy = app.needs_animation();
        match (busy, ticker.is_some()) {
            (true, false) => ticker = Some(events.busy_ticker()),
            (false, true) => ticker = None,
            _ => {}
        }

        match events.next().await {
            Some(AppEvent::Key(key)) => {
                app.handle_key(key);
                needs_redraw = true;
            }
            Some(AppEvent::CommandOutput(line)) => {
                app.push_output(line);
                needs_redraw = true;
                if drain_burst(app, &mut events) {
                    needs_redraw = true;
                }
            }
            Some(AppEvent::SerialPartial(text)) => {
                app.push_serial_partial(text);
                needs_redraw = true;
            }
            Some(AppEvent::SerialLine(line)) => {
                app.push_serial_line(line);
                needs_redraw = true;
                if drain_burst(app, &mut events) {
                    needs_redraw = true;
                }
            }
            Some(AppEvent::CommandFinished { success }) => {
                app.command_finished(success);
                needs_redraw = true;
            }
            Some(AppEvent::SerialClosed) => {
                app.on_serial_closed();
                needs_redraw = true;
            }
            Some(AppEvent::DevicesLoaded(devs)) => {
                app.on_devices_loaded(devs);
                needs_redraw = true;
            }
            Some(AppEvent::PackagesLoaded(pkgs)) => {
                app.on_packages_loaded(pkgs);
                needs_redraw = true;
            }
            Some(AppEvent::PackagesSearched(pkgs)) => {
                app.on_packages_searched(pkgs);
                needs_redraw = true;
            }
            Some(AppEvent::Resize) => {
                terminal.autoresize()?;
                needs_redraw = true;
            }
            Some(AppEvent::Tick) => {
                app.on_tick();
                // Repaint only while an animation is on screen; the busy check
                // above stops the ticker once nothing is in flight.
                if busy {
                    needs_redraw = true;
                }
            }
            None => break,
        }

        if app.should_quit {
            break;
        }
    }

    Ok(())
}
