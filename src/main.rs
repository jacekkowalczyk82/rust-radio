mod app;
mod config;
mod player;
mod ui;

use std::{io, time::Duration};

use anyhow::{bail, Context, Result};
use app::App;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use player::EnginePreference;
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
    let options = parse_args(std::env::args().skip(1))?;
    if options.show_version {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if options.show_help {
        print_help();
        return Ok(());
    }

    let (config, config_path) = config::Config::load()?;
    let _guard = TerminalGuard::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut app = match options.engine {
        EnginePreference::Auto => App::new(config),
        engine => App::with_engine(config, engine),
    };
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

#[derive(Default)]
struct CliOptions {
    show_version: bool,
    show_help: bool,
    engine: EnginePreference,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliOptions> {
    let mut options = CliOptions::default();
    let mut args = args.into_iter();

    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--version" | "-V" => options.show_version = true,
            "--help" | "-h" => options.show_help = true,
            "--engine" => {
                let value = args.next().context("--engine requires auto, mpv, or vlc")?;
                options.engine = parse_engine(&value)?;
            }
            _ if argument.starts_with("--engine=") => {
                options.engine = parse_engine(&argument[9..])?;
            }
            _ => bail!("Unknown argument '{argument}'. Use --help for usage."),
        }
    }

    Ok(options)
}

fn parse_engine(value: &str) -> Result<EnginePreference> {
    match value.to_ascii_lowercase().as_str() {
        "auto" => Ok(EnginePreference::Auto),
        "mpv" => Ok(EnginePreference::Mpv),
        "vlc" => Ok(EnginePreference::Vlc),
        _ => bail!("Unknown engine '{value}'. Choose auto, mpv, or vlc."),
    }
}

fn print_help() {
    println!("Usage: rust-radio [OPTIONS]");
    println!("  --engine <auto|mpv|vlc>  Select playback engine (default: auto)");
    println!("  --version, -V            Print version");
    println!("  --help, -h               Print help");
}

#[cfg(test)]
mod tests {
    use super::{parse_args, EnginePreference};

    fn parse(arguments: &[&str]) -> anyhow::Result<super::CliOptions> {
        parse_args(arguments.iter().map(|argument| String::from(*argument)))
    }

    #[test]
    fn engine_defaults_to_auto() {
        assert_eq!(parse(&[]).unwrap().engine, EnginePreference::Auto);
    }

    #[test]
    fn accepts_engine_as_separate_or_equals_argument() {
        assert_eq!(
            parse(&["--engine", "vlc"]).unwrap().engine,
            EnginePreference::Vlc
        );
        assert_eq!(
            parse(&["--engine=VLC"]).unwrap().engine,
            EnginePreference::Vlc
        );
        assert_eq!(
            parse(&["--engine", "mpv"]).unwrap().engine,
            EnginePreference::Mpv
        );
    }

    #[test]
    fn rejects_unknown_engine() {
        assert!(parse(&["--engine", "other"]).is_err());
    }
}
