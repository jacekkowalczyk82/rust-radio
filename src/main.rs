// `mod` makes another source file part of this crate. The code can then refer
// to its public items through paths such as `app::App`.
mod app;
mod config;
mod debug_log;
mod player;
mod ui;

use std::{io, time::Duration};

use anyhow::{Context, Result, bail};
use app::App;
use crossterm::{
    event::{self, Event},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use debug_log::DebugLog;
use player::EnginePreference;
use ratatui::{Terminal, backend::CrosstermBackend};

// This zero-sized struct is a cleanup guard: creating one enters terminal mode,
// and its `Drop` implementation restores the terminal when it leaves scope.
struct TerminalGuard;

impl TerminalGuard {
    // `Result<Self>` means this returns either a TerminalGuard or an error.
    // `?` below returns early from this function if a terminal operation fails.
    fn enter() -> Result<Self> {
        enable_raw_mode().context("Could not enable terminal raw mode")?;
        execute!(io::stdout(), EnterAlternateScreen).context("Could not enter alternate screen")?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // Rust calls `drop` automatically, including when `main` returns early.
        // `let _ =` deliberately ignores cleanup errors so they do not panic.
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

fn main() -> Result<()> {
    // Skip the first argument: it is the executable's own name. The remaining
    // arguments are consumed by the parser, which returns an error for bad input.
    let options = parse_args(std::env::args().skip(1))?;
    if options.show_version {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if options.show_help {
        print_help();
        return Ok(());
    }

    // Keep diagnostics opt-in. The log lives beside the executable so users
    // can find it next to a downloaded build or a local Cargo build.
    let debug_log = if options.debug_log {
        Some(DebugLog::beside_executable()?)
    } else {
        None
    };
    if let Some(log) = &debug_log {
        log.record(format!("Starting rust-radio {}", env!("CARGO_PKG_VERSION")));
        log.record(format!("Requested engine: {:?}", options.engine));
    }

    // `?` propagates errors to the caller; `main` returns them to the runtime.
    let (config, config_path) = config::Config::load()?;
    // Keep this guard in scope for the whole UI loop so the terminal is restored
    // even if drawing or reading an event returns an error.
    let _guard = TerminalGuard::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    // `match` handles every engine choice. `config` is moved into exactly one
    // constructor, so Rust guarantees it cannot be accidentally used twice.
    let mut app = match options.engine {
        EnginePreference::Auto => App::new(config),
        engine => App::with_engine(config, engine),
    };
    if let Some(log) = debug_log {
        app.set_debug_log(log.clone());
        app.status = format!(
            "Config: {} | Log: {}",
            config_path.display(),
            log.path().display()
        );
        log.record(format!("Loaded station config: {}", config_path.display()));
    } else {
        app.status = format!("Station config: {}", config_path.display());
    }
    if let Some(command) = &options.station_command {
        app.run_station_command(command);
    }
    app.player.log_debug("Terminal UI started");

    while !app.should_quit {
        // The closure borrows `app` for this draw call. It does not take
        // ownership of the app, so the loop can continue using it afterwards.
        terminal.draw(|frame| ui::draw(frame, &app))?;
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                app.handle_key(key);
            }
        }
    }

    app.shutdown()?;
    app.player.log_debug("Application shutdown");
    Ok(())
}

#[derive(Default)]
// `Default` provides sensible initial values: false for these flags and Auto
// for the engine preference (whose enum variant is marked `#[default]`).
struct CliOptions {
    show_version: bool,
    show_help: bool,
    debug_log: bool,
    engine: EnginePreference,
    station_command: Option<String>,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliOptions> {
    let mut options = CliOptions::default();
    // `IntoIterator` lets this accept different iterable types. Calling
    // `into_iter` takes ownership of the input and gives us its values one by one.
    let mut args = args.into_iter();

    // `while let` repeats while `next()` returns `Some(argument)`, and ends on `None`.
    while let Some(argument) = args.next() {
        // `as_str()` borrows the String instead of copying it. The guarded arm
        // handles `--engine=value`; `bail!` returns an error immediately.
        match argument.as_str() {
            "--version" | "-V" => options.show_version = true,
            "--help" | "-h" => options.show_help = true,
            "--debug-log" => options.debug_log = true,
            "--engine" => {
                let value = args.next().context("--engine requires auto, mpv, or vlc")?;
                options.engine = parse_engine(&value)?;
            }
            _ if argument.starts_with("--engine=") => {
                options.engine = parse_engine(&argument[9..])?;
            }
            _ if argument.starts_with(':') => {
                if options.station_command.replace(argument).is_some() {
                    bail!("Only one station command can be provided.");
                }
            }
            _ => bail!("Unknown argument '{argument}'. Use --help for usage."),
        }
    }

    Ok(options)
}

fn parse_engine(value: &str) -> Result<EnginePreference> {
    // `&str` is a borrowed string slice. We only need it during this call, so
    // there is no reason to allocate and take ownership of another String.
    match value.to_ascii_lowercase().as_str() {
        "auto" => Ok(EnginePreference::Auto),
        "mpv" => Ok(EnginePreference::Mpv),
        "vlc" => Ok(EnginePreference::Vlc),
        _ => bail!("Unknown engine '{value}'. Choose auto, mpv, or vlc."),
    }
}

fn print_help() {
    println!("Usage: rust-radio [OPTIONS]");
    println!("  :<alias>                 Start a station by alias, e.g. :prk or :rmf");
    println!("  --engine <auto|mpv|vlc>  Select playback engine (default: auto)");
    println!("  --debug-log              Write diagnostics beside the executable");
    println!("  --version, -V            Print version");
    println!("  --help, -h               Print help");
}

#[cfg(test)]
mod tests {
    use super::{EnginePreference, parse_args};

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

    #[test]
    fn recognizes_debug_log_flag() {
        assert!(parse(&["--debug-log"]).unwrap().debug_log);
        assert!(!parse(&[]).unwrap().debug_log);
    }

    #[test]
    fn accepts_station_command() {
        assert_eq!(
            parse(&[":prk"]).unwrap().station_command.as_deref(),
            Some(":prk")
        );
    }

    #[test]
    fn rejects_multiple_station_commands() {
        assert!(parse(&[":prk", ":rmf"]).is_err());
    }
}
