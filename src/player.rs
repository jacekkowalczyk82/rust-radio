use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

#[cfg(unix)]
use std::fs;
#[cfg(windows)]
use std::fs::{File, OpenOptions};

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};

#[cfg(unix)]
use std::os::unix::net::UnixStream;

#[cfg(unix)]
type IpcStream = UnixStream;
#[cfg(windows)]
type IpcStream = File;

pub struct Player {
    child: Option<Child>,
    ipc_path: Option<String>,
    volume: u8,
}

impl Player {
    pub fn new(volume: u8) -> Self {
        Self {
            child: None,
            ipc_path: None,
            volume,
        }
    }

    pub fn play(&mut self, url: &str) -> Result<()> {
        self.ensure_started()?;
        self.send_command(json!(["loadfile", url, "replace"]))
    }

    pub fn stop(&mut self) -> Result<()> {
        if self.child.is_some() {
            self.send_command(json!(["stop"]))?;
        }
        Ok(())
    }

    pub fn set_volume(&mut self, volume: u8) -> Result<()> {
        self.volume = volume.min(100);
        if self.child.is_some() {
            self.send_command(json!(["set_property", "volume", self.volume]))?;
        }
        Ok(())
    }

    pub fn volume(&self) -> u8 {
        self.volume
    }

    pub fn shutdown(&mut self) {
        if self.child.is_some() {
            let _ = self.send_command(json!(["quit"]));
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
        #[cfg(unix)]
        if let Some(path) = self.ipc_path.take() {
            let _ = fs::remove_file(path);
        }
    }

    fn ensure_started(&mut self) -> Result<()> {
        if let Some(child) = self.child.as_mut() {
            if child.try_wait()?.is_none() {
                return Ok(());
            }
            self.child = None;
            self.ipc_path = None;
        }

        let ipc_path = ipc_address();
        #[cfg(unix)]
        let _ = fs::remove_file(&ipc_path);

        let child = Command::new("mpv")
            .arg(format!("--input-ipc-server={ipc_path}"))
            .arg("--idle=yes")
            .arg("--no-video")
            .arg("--force-window=no")
            .arg("--no-terminal")
            .arg(format!("--volume={}", self.volume))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Could not start mpv. Install mpv and make sure it is on PATH")?;

        self.child = Some(child);
        self.ipc_path = Some(ipc_path);
        self.wait_for_ipc()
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

    fn send_command(&self, command: Value) -> Result<()> {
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
