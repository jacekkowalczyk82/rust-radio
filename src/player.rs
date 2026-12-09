use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    thread,
    time::Duration,
};

#[cfg(unix)]
use std::fs;
#[cfg(windows)]
use std::fs::{File, OpenOptions};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

#[cfg(unix)]
use std::os::unix::net::UnixStream;

#[cfg(unix)]
type IpcStream = UnixStream;
#[cfg(windows)]
type IpcStream = File;

pub struct Player {
    child: Option<Child>,
    backend: Option<Backend>,
    preference: EnginePreference,
    ipc_path: Option<String>,
    volume: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnginePreference {
    #[default]
    Auto,
    Mpv,
    Vlc,
}

enum Backend {
    Mpv,
    Vlc(ChildStdin),
}

impl Player {
    pub fn new(volume: u8) -> Self {
        Self::with_preference(volume, EnginePreference::Auto)
    }

    pub fn with_preference(volume: u8, preference: EnginePreference) -> Self {
        Self {
            child: None,
            backend: None,
            preference,
            ipc_path: None,
            volume,
        }
    }

    pub fn play(&mut self, url: &str) -> Result<()> {
        validate_vlc_url(url)?;
        self.ensure_started()?;
        match self
            .backend
            .as_mut()
            .context("No playback backend is running")?
        {
            Backend::Mpv => self.send_mpv_command(json!(["loadfile", url, "replace"])),
            Backend::Vlc(stdin) => {
                write_vlc_command(stdin, "clear")?;
                write_vlc_command(stdin, &format!("add {url}"))
            }
        }
    }

    pub fn stop(&mut self) -> Result<()> {
        if self.backend.is_some() {
            self.send_stop()?;
        }
        Ok(())
    }

    pub fn set_volume(&mut self, volume: u8) -> Result<()> {
        self.volume = volume.min(100);
        if self.backend.is_some() {
            self.send_volume()?;
        }
        Ok(())
    }

    pub fn volume(&self) -> u8 {
        self.volume
    }

    pub fn backend_name(&self) -> &'static str {
        match self.backend.as_ref() {
            Some(Backend::Mpv) => "MPV",
            Some(Backend::Vlc(_)) => "VLC",
            None => match self.preference {
                EnginePreference::Auto => "AUTO",
                EnginePreference::Mpv => "MPV",
                EnginePreference::Vlc => "VLC",
            },
        }
    }

    pub fn shutdown(&mut self) {
        if self.backend.is_some() {
            let _ = self.send_quit();
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
        self.clear_backend();
    }

    fn ensure_started(&mut self) -> Result<()> {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait()?.is_none() {
                return Ok(());
            }
            self.child = None;
            self.clear_backend();
        }

        if self.preference == EnginePreference::Vlc {
            return self.start_vlc();
        }

        let ipc_path = ipc_address();
        #[cfg(unix)]
        let _ = fs::remove_file(&ipc_path);

        let mpv = Command::new("mpv")
            .arg(format!("--input-ipc-server={ipc_path}"))
            .arg("--idle=yes")
            .arg("--no-video")
            .arg("--force-window=no")
            .arg("--no-terminal")
            .arg(format!("--volume={}", self.volume))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        match mpv {
            Ok(child) => {
                self.child = Some(child);
                self.backend = Some(Backend::Mpv);
                self.ipc_path = Some(ipc_path);
                self.wait_for_ipc()
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && self.preference == EnginePreference::Auto =>
            {
                self.start_vlc()
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(error).context("mpv was requested but is not installed")
            }
            Err(error) => Err(error).context("Could not start mpv"),
        }
    }

    fn start_vlc(&mut self) -> Result<()> {
        let mut not_found = Vec::new();
        for executable in vlc_candidates() {
            let result = Command::new(&executable)
                .args([
                    "--intf",
                    "rc",
                    "--rc-fake-tty",
                    "--no-video",
                    "--no-one-instance",
                    "--quiet",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();

            match result {
                Ok(mut child) => {
                    let stdin = child
                        .stdin
                        .take()
                        .context("Could not open VLC control input")?;
                    self.child = Some(child);
                    self.backend = Some(Backend::Vlc(stdin));
                    return self.send_volume();
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    not_found.push(executable.display().to_string());
                }
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("Could not start VLC ({})", executable.display())
                    });
                }
            }
        }

        bail!(
            "VLC was requested or mpv was unavailable, but VLC was not found (tried {}). Install VLC",
            not_found.join(", ")
        )
    }

    fn wait_for_ipc(&mut self) -> Result<()> {
        for _ in 0..40 {
            if let Some(child) = self.child.as_mut() {
                if let Some(status) = child.try_wait()? {
                    self.child = None;
                    return Err(anyhow!("mpv exited during startup ({status})"));
                }
            }
            if let Some(path) = self.ipc_path.as_deref() {
                if connect_ipc(path).is_ok() {
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        bail_ipc_timeout()
    }

    fn send_mpv_command(&self, command: Value) -> Result<()> {
        let path = self.ipc_path.as_deref().context("mpv is not running")?;
        let mut stream = connect_ipc(path).context("Could not connect to mpv")?;
        let mut message = serde_json::to_vec(&json!({"command": command}))?;
        message.push(b'\n');
        stream.write_all(&message)?;

        let mut response = String::new();
        BufReader::new(stream).read_line(&mut response)?;
        let response: Value = serde_json::from_str(&response)?;
        if response["error"] != "success" {
            return Err(anyhow!("mpv command failed: {}", response["error"]));
        }
        Ok(())
    }

    fn send_stop(&mut self) -> Result<()> {
        match self
            .backend
            .as_mut()
            .context("No playback backend is running")?
        {
            Backend::Mpv => self.send_mpv_command(json!(["stop"])),
            Backend::Vlc(stdin) => write_vlc_command(stdin, "stop"),
        }
    }

    fn send_volume(&mut self) -> Result<()> {
        match self
            .backend
            .as_mut()
            .context("No playback backend is running")?
        {
            Backend::Mpv => self.send_mpv_command(json!(["set_property", "volume", self.volume])),
            Backend::Vlc(stdin) => {
                write_vlc_command(stdin, &format!("volume {}", vlc_volume(self.volume)))
            }
        }
    }

    fn send_quit(&mut self) -> Result<()> {
        match self
            .backend
            .as_mut()
            .context("No playback backend is running")?
        {
            Backend::Mpv => self.send_mpv_command(json!(["quit"])),
            Backend::Vlc(stdin) => write_vlc_command(stdin, "quit"),
        }
    }

    fn clear_backend(&mut self) {
        self.backend = None;
        #[cfg(unix)]
        if let Some(path) = self.ipc_path.take() {
            let _ = fs::remove_file(path);
        }
        #[cfg(windows)]
        {
            self.ipc_path = None;
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn ipc_address() -> String {
    #[cfg(unix)]
    {
        std::env::temp_dir()
            .join(format!("rust-radio-{}.sock", std::process::id()))
            .to_string_lossy()
            .into_owned()
    }
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\rust-radio-{}", std::process::id())
    }
}

#[cfg(unix)]
fn connect_ipc(path: &str) -> std::io::Result<IpcStream> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    Ok(stream)
}

#[cfg(windows)]
fn connect_ipc(path: &str) -> std::io::Result<IpcStream> {
    OpenOptions::new().read(true).write(true).open(path)
}

#[cfg(not(any(unix, windows)))]
fn connect_ipc(_path: &str) -> std::io::Result<IpcStream> {
    unreachable!()
}

fn bail_ipc_timeout() -> Result<()> {
    Err(anyhow!("Timed out waiting for mpv's control socket"))
}

fn write_vlc_command(stdin: &mut ChildStdin, command: &str) -> Result<()> {
    writeln!(stdin, "{command}").context("Could not write to VLC control input")
}

fn validate_vlc_url(url: &str) -> Result<()> {
    if url.contains(['\n', '\r']) {
        bail!("Stream URLs cannot contain line breaks");
    }
    Ok(())
}

fn vlc_volume(volume: u8) -> u16 {
    (u16::from(volume.min(100)) * 256 + 50) / 100
}

fn vlc_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    #[cfg(windows)]
    {
        candidates.push(PathBuf::from("vlc.exe"));
        for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(directory) = std::env::var_os(variable) {
                candidates.push(
                    PathBuf::from(directory)
                        .join("VideoLAN")
                        .join("VLC")
                        .join("vlc.exe"),
                );
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from("cvlc"));
        candidates.push(PathBuf::from("vlc"));
        candidates.push(PathBuf::from("/Applications/VLC.app/Contents/MacOS/VLC"));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        candidates.push(PathBuf::from("cvlc"));
        candidates.push(PathBuf::from("vlc"));
    }

    candidates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_percentage_to_vlc_volume_range() {
        assert_eq!(vlc_volume(0), 0);
        assert_eq!(vlc_volume(50), 128);
        assert_eq!(vlc_volume(100), 256);
        assert_eq!(vlc_volume(255), 256);
    }

    #[test]
    fn reports_auto_until_a_backend_is_started() {
        assert_eq!(Player::new(50).backend_name(), "AUTO");
        assert_eq!(
            Player::with_preference(50, EnginePreference::Vlc).backend_name(),
            "VLC"
        );
        assert_eq!(
            Player::with_preference(50, EnginePreference::Mpv).backend_name(),
            "MPV"
        );
    }

    #[test]
    fn rejects_line_breaks_in_vlc_urls() {
        assert!(validate_vlc_url("https://example.com/live").is_ok());
        assert!(validate_vlc_url("https://example.com/live\nquit").is_err());
        assert!(validate_vlc_url("https://example.com/live\rquit").is_err());
    }

    #[test]
    fn finds_vlc_on_path() {
        let candidates = vlc_candidates();
        assert!(!candidates.is_empty());
        #[cfg(unix)]
        assert!(candidates
            .iter()
            .any(|candidate| candidate.as_path() == std::path::Path::new("cvlc")));
        #[cfg(windows)]
        assert!(candidates
            .iter()
            .any(|candidate| candidate.as_path() == std::path::Path::new("vlc.exe")));
    }
}
