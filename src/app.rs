use anyhow::Result;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::{
    config::Config,
    player::{EnginePreference, Player},
};

pub struct App {
    pub config: Config,
    pub player: Player,
    pub selected: usize,
    pub current_station: Option<usize>,
    pub is_playing: bool,
    pub command: String,
    pub status: String,
    pub should_quit: bool,
}

impl App {
    pub fn new(config: Config) -> Self {
        Self::with_player(config, Player::new(50))
    }

    pub fn with_engine(config: Config, engine: EnginePreference) -> Self {
        Self::with_player(config, Player::with_preference(50, engine))
    }

    fn with_player(config: Config, player: Player) -> Self {
        Self {
            config,
            player,
            selected: 0,
            current_station: None,
            is_playing: false,
            command: String::new(),
            status: String::from("Ready"),
            should_quit: false,
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }

        if self.command.starts_with(':') {
            self.handle_command_key(key);
            return;
        }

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
        let alias = self.command.trim_start_matches(':').trim().to_string();
        self.command.clear();
        if alias.is_empty() {
            return;
        }
        match self.config.station_by_alias(&alias) {
            Some(index) => {
                self.selected = index;
                self.play_station(index);
            }
            None => self.status = format!("Unknown station command: :{alias}"),
        }
    }

    fn play_station(&mut self, index: usize) {
        let station = &self.config.stations[index];
        match self.player.play(&station.url) {
            Ok(()) => {
                self.current_station = Some(index);
                self.selected = index;
                self.is_playing = true;
                self.status = format!("Playing {}", station.name);
            }
            Err(error) => self.status = format!("Playback error: {error:#}"),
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
        if let Some(index) = self.current_station {
            self.play_station(index);
        } else {
            self.status = String::from("Choose a station first");
        }
    }

    fn adjust_volume(&mut self, adjustment: i16) {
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
