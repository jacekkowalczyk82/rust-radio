mod app;
mod config;
mod player;
mod ui;

use std::{io, time::Duration};

use anyhow::{Context, Result};
use app::App;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self> {
        enable_raw_mode().context("Could not enable terminal raw mode")?;
        execute!(io::stdout(), EnterAlternateScreen).context("Could not enter alternate screen")?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

fn main() -> Result<()> {
    let version_argument = std::env::args().nth(1);
    if is_version_argument(version_argument.as_deref()) {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let (config, config_path) = config::Config::load()?;
    let _guard = TerminalGuard::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut app = App::new(config);
    app.status = format!("Station config: {}", config_path.display());

    while !app.should_quit {
        terminal.draw(|frame| ui::draw(frame, &app))?;
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                app.handle_key(key);
            }
        }
    }

    app.shutdown()?;
    Ok(())
}

fn is_version_argument(argument: Option<&str>) -> bool {
    matches!(argument, Some("--version" | "-V"))
}

#[cfg(test)]
mod tests {
    use super::is_version_argument;

    #[test]
    fn recognizes_long_and_short_version_flags() {
        assert!(is_version_argument(Some("--version")));
        assert!(is_version_argument(Some("-V")));
        assert!(!is_version_argument(None));
        assert!(!is_version_argument(Some("--help")));
    }
}
