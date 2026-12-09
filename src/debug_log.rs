use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};

// Cloning a DebugLog shares one file handle between the UI and player.
#[derive(Clone)]
pub struct DebugLog {
    file: Arc<Mutex<File>>,
    path: PathBuf,
}

impl DebugLog {
    pub fn beside_executable() -> Result<Self> {
        let executable = std::env::current_exe().context("Could not locate the executable")?;
        let directory = executable
            .parent()
            .context("The executable path has no parent directory")?;
        Self::open(directory.join("rust-radio.log"))
    }

    fn open(path: PathBuf) -> Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("Could not open debug log {}", path.display()))?;
        let logger = Self {
            file: Arc::new(Mutex::new(file)),
            path,
        };
        logger.record("Debug logging started");
        Ok(logger)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn record(&self, message: impl AsRef<str>) {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        if let Ok(mut file) = self.file.lock() {
            let _ = writeln!(
                file,
                "[{}.{:03}] {}",
                elapsed.as_secs(),
                elapsed.subsec_millis(),
                message.as_ref()
            );
            let _ = file.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_timestamped_messages_to_the_log_file() {
        let path = std::env::temp_dir().join(format!(
            "rust-radio-debug-log-test-{}.log",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let logger = DebugLog::open(path.clone()).unwrap();
        logger.record("test diagnostic");
        drop(logger);

        let contents = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(path);
        assert!(contents.contains("Debug logging started"));
        assert!(contents.contains("test diagnostic"));
    }
}
