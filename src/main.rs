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

        // Start/stop the ticker to match whether anything needs animating.
        let busy = app.is_busy();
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
            }
            Some(AppEvent::CommandFinished { success }) => {
                app.command_finished(success);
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
                // Repaint while an animation is on screen; the busy check above
                // stops the ticker once nothing is in flight.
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
