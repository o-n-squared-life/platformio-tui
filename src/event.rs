use std::time::Duration;

use crossterm::event::{self, Event, KeyEvent};
use tokio::sync::mpsc;

/// Animation cadence while something is on screen that needs to move.
/// Only used to drive the busy-mode ticker.
pub const TICK_INTERVAL: Duration = Duration::from_millis(50);

pub enum AppEvent {
    Key(KeyEvent),
    /// Output from a `pio` command.
    CommandOutput(String),
    /// A complete line from the serial device.
    SerialLine(String),
    /// A line that is still being received (no newline yet). Rendered as the
    /// last row so partial output appears immediately instead of waiting for
    /// the line terminator.
    SerialPartial(String),
    CommandFinished { success: bool },
    /// The serial port dropped on its own (cable unplugged, board reset).
    /// Distinct from `CommandFinished`, which only reports `pio` commands.
    SerialClosed,
    DevicesLoaded(Vec<crate::pio::PioDevice>),
    PackagesLoaded(Vec<crate::pio::PioPackage>),
    PackagesSearched(Vec<crate::pio::PioPackage>),
    Resize,
    Tick,
}

pub struct EventHandler {
    rx: mpsc::UnboundedReceiver<AppEvent>,
    tx: mpsc::UnboundedSender<AppEvent>,
}

impl EventHandler {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let reader_tx = tx.clone();

        // Terminal reader: blocks on the next event, so input latency is
        // bounded by the kernel wakeup rather than by a poll interval.
        std::thread::spawn(move || loop {
            match event::read() {
                Ok(Event::Key(key)) => {
                    if reader_tx.send(AppEvent::Key(key)).is_err() {
                        break;
                    }
                }
                Ok(Event::Resize(_, _)) => {
                    if reader_tx.send(AppEvent::Resize).is_err() {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        });

        Self { rx, tx }
    }

    /// Emit `Tick` for as long as the returned guard is alive.
    ///
    /// The ticker is opt-in: while the UI is idle no timer runs at all, so an
    /// unfocused window costs nothing. Dropping the guard stops it.
    pub fn busy_ticker(&self) -> BusyTicker {
        let tx = self.tx.clone();
        let handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(TICK_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                if tx.send(AppEvent::Tick).is_err() {
                    break;
                }
            }
        });
        BusyTicker { handle }
    }

    pub fn tx(&self) -> mpsc::UnboundedSender<AppEvent> {
        self.tx.clone()
    }

    pub async fn next(&mut self) -> Option<AppEvent> {
        self.rx.recv().await
    }

    /// Take the next event if one is already queued, without waiting.
    ///
    /// Used to drain a burst of output in one turn so a fast device does not
    /// cost one redraw per line.
    pub fn try_next(&mut self) -> Option<AppEvent> {
        self.rx.try_recv().ok()
    }

    /// How many events are already queued. Lets the caller size its batch:
    /// a deep backlog is cheaper to consume in one pass.
    pub fn pending(&self) -> usize {
        self.rx.len()
    }
}

/// Keeps the animation ticker running while held.
pub struct BusyTicker {
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for BusyTicker {
    fn drop(&mut self) {
        self.handle.abort();
    }
}
