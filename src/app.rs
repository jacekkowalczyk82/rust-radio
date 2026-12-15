use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::{
    config::Config,
    debug_log::DebugLog,
    player::{EnginePreference, Player},
};

// `App` owns the state that changes while the program runs. `pub` makes the
// type and these fields accessible to the other modules in this crate.
pub struct App {
    pub config: Config,
    pub player: Player,
    pub selected: usize,
    // `Option<usize>` represents either `Some(index)` or `None` when no station
    // has been played yet; this avoids using a fake index such as -1.
    pub current_station: Option<usize>,
    pub is_playing: bool,
    pub command: String,
    pub status: String,
    pub should_quit: bool,
    debug_log: Option<DebugLog>,
}

impl App {
    // `config` is moved into App, while the constructed Player is moved into
    // the private helper below. Rust prevents accidental use after a move.
    pub fn new(config: Config) -> Self {
        Self::with_player(config, Player::new(50))
    }

    pub fn with_engine(config: Config, engine: EnginePreference) -> Self {
        Self::with_player(config, Player::with_preference(50, engine))
    }

    fn with_player(config: Config, player: Player) -> Self {
        // This struct literal initializes every field. Rust reports an error if
        // a field is forgotten or initialized with the wrong type.
        Self {
            config,
            player,
            selected: 0,
            current_station: None,
            is_playing: false,
            command: String::new(),
            status: String::from("Ready"),
            should_quit: false,
            debug_log: None,
        }
    }

    pub fn set_debug_log(&mut self, log: DebugLog) {
        self.player.set_debug_log(log.clone());
        self.debug_log = Some(log);
    }

    // `&mut self` is an exclusive, temporary borrow: this method may change App,
    // but Rust prevents another mutable access at the same time.
    pub fn handle_key(&mut self, key: KeyEvent) {
        // Windows terminals may send Repeat events for a held key. We respond to
        // the initial Press only, so one press causes one action.
        if key.kind != KeyEventKind::Press {
            return;
        }

        if self.command.starts_with(':') {
            self.handle_command_key(key);
            return;
        }

        // Crossterm represents modifier keys as flags. Combining flags with `|`
        // asks whether both are present; macOS Command is named SUPER here.
        let volume_modifier = key
            .modifiers
            .contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT)
            || key
                .modifiers
                .contains(KeyModifiers::SUPER | KeyModifiers::SHIFT);
        if volume_modifier {
            match key.code {
                KeyCode::Up => {
                    self.adjust_volume(10);
                    return;
                }
                KeyCode::Down => {
                    self.adjust_volume(-10);
                    return;
                }
                _ => {}
            }
        }

        // Handle Ctrl shortcuts before ordinary keys. Returning here prevents a
        // Ctrl+key combination from also being treated as an unmodified key.
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') => self.should_quit = true,
                KeyCode::Char('s') => self.stop(),
                KeyCode::Char('p') => self.resume(),
                KeyCode::Char('+') | KeyCode::Char('=') => self.adjust_volume(10),
                KeyCode::Char('-') => self.adjust_volume(-10),
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char(':') => self.command = String::from(":"),
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => {
                self.selected = (self.selected + 1).min(self.config.stations.len() - 1)
            }
            KeyCode::Enter => self.play_station(self.selected),
            _ => {}
        }
    }

    // When the user has typed `:`, keystrokes edit a command instead of moving
    // through the station list.
    fn handle_command_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.command.clear(),
            KeyCode::Backspace => {
                self.command.pop();
                if self.command.is_empty() {
                    self.status = String::from("Ready");
                }
            }
            KeyCode::Enter => self.run_command(),
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.command.push(character);
            }
            _ => {}
        }
    }

    fn run_command(&mut self) {
        // Build an owned String before clearing `self.command`; otherwise a
        // borrowed slice would point into the String while we try to mutate it.
        let command = self.command.clone();
        self.command.clear();
        self.run_station_command(&command);
    }

    pub fn run_station_command(&mut self, command: &str) {
        let alias = command.trim_start_matches(':').trim();
        if alias.is_empty() {
            return;
        }
        match self.config.station_by_alias(alias) {
            Some(index) => {
                self.selected = index;
                self.play_station(index);
            }
            None => self.status = format!("Unknown station command: :{alias}"),
        }
    }

    fn play_station(&mut self, index: usize) {
        // This is an immutable borrow of the station. Rust can still mutably
        // borrow the separate `player` field while this reference is used.
        let station = &self.config.stations[index];
        if let Some(log) = &self.debug_log {
            log.record(format!("Tuning station: {}", station.name));
        }
        // `Result` has two cases: `Ok` for success and `Err` for failure. `match`
        // makes both outcomes explicit rather than hiding a playback error.
        match self.player.play(&station.url) {
            Ok(()) => {
                self.current_station = Some(index);
                self.selected = index;
                self.is_playing = true;
                self.status = format!("Playing {}", station.name);
            }
            Err(error) => {
                if let Some(log) = &self.debug_log {
                    log.record(format!("Playback error: {error:#}"));
                }
                self.status = format!("Playback error: {error:#}");
            }
        }
    }

    fn stop(&mut self) {
        match self.player.stop() {
            Ok(()) => {
                self.is_playing = false;
                self.status = String::from("Playback stopped");
            }
            Err(error) => self.status = format!("Playback error: {error:#}"),
        }
    }

    fn resume(&mut self) {
        // `if let Some(index)` handles only the Some case; if there is no saved
        // station, the else branch explains why resume cannot proceed.
        if let Some(index) = self.current_station {
            self.play_station(index);
        } else {
            self.status = String::from("Choose a station first");
        }
    }

    fn adjust_volume(&mut self, adjustment: i16) {
        // Use a signed number so the same calculation handles +10 and -10.
        // `clamp` prevents the result from leaving the valid 0..=100 range.
        let volume = (i16::from(self.player.volume()) + adjustment).clamp(0, 100) as u8;
        match self.player.set_volume(volume) {
            Ok(()) => self.status = format!("Volume {}%", self.player.volume()),
            Err(error) => self.status = format!("Volume error: {error:#}"),
        }
    }

    pub fn shutdown(&mut self) -> Result<()> {
        self.player.shutdown();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Station;

    fn test_app() -> App {
        App::new(Config {
            stations: vec![
                Station {
                    name: String::from("First"),
                    alias: String::from("first"),
                    icon: String::from("1"),
                    url: String::from("https://example.com/first"),
                },
                Station {
                    name: String::from("Second"),
                    alias: String::from("second"),
                    icon: String::from("2"),
                    url: String::from("https://example.com/second"),
                },
            ],
        })
    }

    #[test]
    fn ctrl_shift_arrows_adjust_volume_without_changing_station_selection() {
        let mut app = test_app();

        app.handle_key(KeyEvent::new(
            KeyCode::Up,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ));
        assert_eq!(app.player.volume(), 60);
        assert_eq!(app.selected, 0);

        app.handle_key(KeyEvent::new(
            KeyCode::Down,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ));
        assert_eq!(app.player.volume(), 50);
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn command_shift_arrows_adjust_volume() {
        let mut app = test_app();

        app.handle_key(KeyEvent::new(
            KeyCode::Up,
            KeyModifiers::SUPER | KeyModifiers::SHIFT,
        ));
        assert_eq!(app.player.volume(), 60);

        app.handle_key(KeyEvent::new(
            KeyCode::Down,
            KeyModifiers::SUPER | KeyModifiers::SHIFT,
        ));
        assert_eq!(app.player.volume(), 50);
    }

    #[test]
    fn repeated_arrow_events_do_not_move_selection_twice() {
        let mut app = test_app();

        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new_with_kind(
            KeyCode::Down,
            KeyModifiers::NONE,
            KeyEventKind::Repeat,
        ));

        assert_eq!(app.selected, 1);
    }

    #[test]
    fn repeated_character_events_do_not_duplicate_command_text() {
        let mut app = test_app();

        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new_with_kind(
            KeyCode::Char('r'),
            KeyModifiers::NONE,
            KeyEventKind::Repeat,
        ));

        assert_eq!(app.command, ":r");
    }
}
