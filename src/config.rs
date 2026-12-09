use std::{collections::HashSet, fs, path::PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

const DEFAULT_STATIONS: &str = include_str!("../stations.toml");

#[derive(Clone, Debug, Deserialize)]
pub struct Station {
    pub name: String,
    pub alias: String,
    pub icon: String,
    pub url: String,
}

#[derive(Debug, Deserialize)]
pub struct Config {
    pub stations: Vec<Station>,
}

impl Config {
    pub fn load() -> Result<(Self, PathBuf)> {
        let path = match std::env::var_os("RUST_RADIO_CONFIG") {
            Some(path) => PathBuf::from(path),
            None => dirs::config_dir()
                .context("Could not find a user config directory")?
                .join("rust-radio")
                .join("stations.toml"),
        };

        if !path.exists() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Could not create {}", parent.display()))?;
            }
            fs::write(&path, DEFAULT_STATIONS)
                .with_context(|| format!("Could not create {}", path.display()))?;
        }

        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Could not read {}", path.display()))?;
        let config: Self = toml::from_str(&contents)
            .with_context(|| format!("Could not parse {}", path.display()))?;
        config.validate()?;
        Ok((config, path))
    }

    fn validate(&self) -> Result<()> {
        if self.stations.is_empty() {
            bail!("The station list must contain at least one station");
        }

        let mut aliases = HashSet::new();
        for station in &self.stations {
            if station.name.trim().is_empty()
                || station.icon.trim().is_empty()
                || station.alias.trim().is_empty()
            {
                bail!("Station names, aliases, and icons cannot be empty");
            }
            if station.alias.starts_with(':') || station.alias.chars().any(char::is_whitespace) {
                bail!(
                    "Station alias '{}' must not start with ':' or contain spaces",
                    station.alias
                );
            }
            if !station.url.starts_with("http://") && !station.url.starts_with("https://") {
                bail!("Station '{}' must use an http or https URL", station.name);
            }
            if !aliases.insert(station.alias.to_lowercase()) {
                bail!("Station alias '{}' is duplicated", station.alias);
            }
        }
        Ok(())
    }

    pub fn station_by_alias(&self, alias: &str) -> Option<usize> {
        self.stations
            .iter()
            .position(|station| station.alias.eq_ignore_ascii_case(alias))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_station_catalog_is_valid_and_complete() {
        let config: Config = toml::from_str(DEFAULT_STATIONS).unwrap();
        config.validate().unwrap();
        assert_eq!(config.stations.len(), 28);
        assert_eq!(config.station_by_alias("rmf"), Some(0));
        assert!(config.station_by_alias("YAN").is_some());
    }
}
