use std::{
    io::{BufRead, BufReader, Read, Write},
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

use crate::debug_log::DebugLog;

#[cfg(unix)]
use std::os::unix::net::UnixStream;

#[cfg(unix)]
type IpcStream = UnixStream;
#[cfg(windows)]
type IpcStream = File;

// `Child` is the operating-system process handle. `Option` lets it be absent
// before playback starts or after shutdown. Backend stores how we control it.
pub struct Player {
    child: Option<Child>,
    backend: Option<Backend>,
    preference: EnginePreference,
    ipc_path: Option<String>,
    volume: u8,
    debug_log: Option<DebugLog>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
// An enum represents one choice from a fixed set. `Copy` is safe here because
// these variants carry no heap data; `Default` makes Auto the usual choice.
pub enum EnginePreference {
    #[default]
    Auto,
    Mpv,
    Vlc,
}

enum Backend {
    Mpv,
    // VLC commands are written to the child's stdin, so we keep ownership of
    // that pipe alongside the selected backend.
    Vlc(ChildStdin),
}

impl Player {
    // A convenience constructor for the normal automatic mode.
    pub fn new(volume: u8) -> Self {
        Self::with_preference(volume, EnginePreference::Auto)
    }

    pub fn with_preference(volume: u8, preference: EnginePreference) -> Self {
        // `None` means no process/backend has been started yet. `Some` is set
        // only after a player process is successfully launched.
        Self {
            child: None,
            backend: None,
            preference,
            ipc_path: None,
            volume,
            debug_log: None,
        }
    }

    pub fn play(&mut self, url: &str) -> Result<()> {
        // Reject newlines because VLC's RC protocol treats each line as a
        // separate command; a newline inside a URL could inject another command.
        validate_vlc_url(url)?;
        self.ensure_started()?;
        self.log_debug(format!("Sending play command to {}", self.backend_name()));
        // Match the backend enum to send the same user action through each
        // program's different control protocol.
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
            self.log_debug(format!("Sending stop command to {}", self.backend_name()));
            self.send_stop()?;
        }
        Ok(())
    }

    pub fn set_volume(&mut self, volume: u8) -> Result<()> {
        self.volume = volume.min(100);
        if self.backend.is_some() {
            self.log_debug(format!("Setting volume to {}%", self.volume));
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

    pub fn set_debug_log(&mut self, log: DebugLog) {
        self.debug_log = Some(log);
        self.log_debug("Debug logging attached to player");
    }

    pub fn log_debug(&self, message: impl AsRef<str>) {
        if let Some(log) = &self.debug_log {
            log.record(message);
        }
    }

    pub fn shutdown(&mut self) {
        // `let _ =` means shutdown is best-effort: Drop cannot return an error.
        if self.backend.is_some() {
            let _ = self.send_quit();
        }
        // `take` moves the Child out of its Option and leaves None behind.
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
        self.clear_backend();
    }

    fn ensure_started(&mut self) -> Result<()> {
        // `try_wait` checks whether a previously started child has exited.
        // If it is still running, there is no need to launch another instance.
        if let Some(child) = self.child.as_mut() {
            if child.try_wait()?.is_none() {
                return Ok(());
            }
            self.child = None;
            self.clear_backend();
        }

        // An explicit VLC choice skips mpv entirely. Auto and explicit mpv try mpv.
        if self.preference == EnginePreference::Vlc {
            self.log_debug("Starting explicitly selected VLC backend");
            return self.start_vlc();
        }

        self.log_debug("Trying mpv backend");
        let ipc_path = ipc_address();
        #[cfg(unix)]
        let _ = fs::remove_file(&ipc_path);

        let debugging = self.debug_log.is_some();
        let mut command = Command::new("mpv");
        command
            .arg(format!("--input-ipc-server={ipc_path}"))
            .arg("--idle=yes")
            .arg("--no-video")
            .arg("--force-window=no")
            .arg("--no-terminal")
            .arg(format!("--volume={}", self.volume));
        if debugging {
            command
                .arg("--msg-level=all=debug")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        } else {
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }
        let mpv = command.stdin(Stdio::null()).spawn();

        // Only a missing mpv executable triggers Auto fallback. Other startup
        // errors are reported rather than silently switching programs.
        match mpv {
            Ok(mut child) => {
                self.log_debug("mpv process started; waiting for its IPC socket");
                capture_child_output(&mut child, self.debug_log.as_ref(), "mpv");
                self.child = Some(child);
                self.backend = Some(Backend::Mpv);
                self.ipc_path = Some(ipc_path);
                self.wait_for_ipc()
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && self.preference == EnginePreference::Auto =>
            {
                self.log_debug("mpv was not found; falling back to VLC");
                self.start_vlc()
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.log_debug("mpv was requested but was not found");
                Err(error).context("mpv was requested but is not installed")
            }
            Err(error) => {
                self.log_debug(format!("Could not start mpv: {error}"));
                Err(error).context("Could not start mpv")
            }
        }
    }

    fn start_vlc(&mut self) -> Result<()> {
        // Different operating systems have different executable names and
        // install locations; try each candidate until one can be spawned.
        let mut not_found = Vec::new();
        let debugging = self.debug_log.is_some();
        for executable in vlc_candidates() {
            self.log_debug(format!("Trying VLC executable: {}", executable.display()));
            let mut command = Command::new(&executable);
            command.args([
                "--intf",
                "rc",
                "--rc-fake-tty",
                "--no-video",
                "--no-one-instance",
            ]);
            if debugging {
                command
                    .arg("--verbose=2")
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
            } else {
                command
                    .arg("--quiet")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
            }
            let result = command.stdin(Stdio::piped()).spawn();

            match result {
                Ok(mut child) => {
                    self.log_debug(format!("VLC process started from {}", executable.display()));
                    capture_child_output(&mut child, self.debug_log.as_ref(), "VLC");
                    let stdin = child
                        .stdin
                        .take()
                        .context("Could not open VLC control input")?;
                    self.child = Some(child);
                    self.backend = Some(Backend::Vlc(stdin));
                    return self.send_volume();
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    self.log_debug(format!(
                        "VLC executable not found: {}",
                        executable.display()
                    ));
                    not_found.push(executable.display().to_string());
                }
                Err(error) => {
                    self.log_debug(format!(
                        "Could not start VLC from {}: {error}",
                        executable.display()
                    ));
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
        // mpv creates its IPC socket asynchronously. Poll briefly instead of
        // assuming the socket exists the instant its process is spawned.
        for _ in 0..40 {
            if let Some(child) = self.child.as_mut() {
                if let Some(status) = child.try_wait()? {
                    self.log_debug(format!("mpv exited before IPC became ready: {status}"));
                    self.child = None;
                    return Err(anyhow!("mpv exited during startup ({status})"));
                }
            }
            if let Some(path) = self.ipc_path.as_deref() {
                if connect_ipc(path).is_ok() {
                    self.log_debug("mpv IPC socket is ready");
                    return Ok(());
                }
            }
            thread::sleep(Duration::from_millis(50));
        }
        self.log_debug("Timed out waiting for mpv IPC socket");
        bail_ipc_timeout()
    }

    fn send_mpv_command(&self, command: Value) -> Result<()> {
        // mpv's IPC uses one JSON object per line. A fresh socket connection is
        // opened for each command; the response confirms whether it succeeded.
        let path = self.ipc_path.as_deref().context("mpv is not running")?;
        let mut stream = connect_ipc(path).context("Could not connect to mpv")?;
        let mut message = serde_json::to_vec(&json!({"command": command}))?;
        message.push(b'\n');
        stream.write_all(&message)?;

        let mut response = String::new();
        BufReader::new(stream).read_line(&mut response)?;
        let response: Value = serde_json::from_str(&response)?;
        if response["error"] != "success" {
            self.log_debug(format!("mpv command failed: {}", response["error"]));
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
        // Dropping the backend closes VLC's stdin pipe. On Unix we also remove
        // mpv's temporary socket file so the next start can reuse its path.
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

fn capture_child_output(child: &mut Child, logger: Option<&DebugLog>, engine: &'static str) {
    let Some(logger) = logger.cloned() else {
        return;
    };

    if let Some(stdout) = child.stdout.take() {
        capture_output(stdout, logger.clone(), engine, "stdout");
    }
    if let Some(stderr) = child.stderr.take() {
        capture_output(stderr, logger, engine, "stderr");
    }
}

fn capture_output<R>(reader: R, logger: DebugLog, engine: &'static str, stream: &'static str)
where
    R: Read + Send + 'static,
{
    let _ = thread::Builder::new()
        .name(format!("{engine}-{stream}-logger"))
        .spawn(move || {
            for line in BufReader::new(reader).lines() {
                match line {
                    Ok(line) => logger.record(format!("{engine} {stream}: {line}")),
                    Err(error) => {
                        logger.record(format!("Could not read {engine} {stream}: {error}"));
                        break;
                    }
                }
            }
        });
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
    // VLC's RC interface reads newline-terminated commands from standard input.
    writeln!(stdin, "{command}").context("Could not write to VLC control input")
}

fn validate_vlc_url(url: &str) -> Result<()> {
    if url.contains(['\n', '\r']) {
        bail!("Stream URLs cannot contain line breaks");
    }
    Ok(())
}

fn vlc_volume(volume: u8) -> u16 {
    // VLC's RC volume scale is 0..=256, while the app exposes 0..=100 percent.
    // The `+ 50` rounds to the nearest integer instead of always rounding down.
    (u16::from(volume.min(100)) * 256 + 50) / 100
}

fn vlc_candidates() -> Vec<PathBuf> {
    // Build an owned list of executable paths. `cfg` includes only the block
    // relevant to the target OS, so Windows paths do not compile into Unix builds.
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
