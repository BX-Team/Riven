use std::io::{self, Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use serde_json::{Value, json};

pub const APPLICATION_ID: &str = "1576746960935719032";
const LOGO: &str = "riven";
const RETRY: Duration = Duration::from_secs(15);

/// What Discord shows under "Playing Minecraft".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    pub details: String,
    pub state: String,
    /// When the game started, in Unix seconds; without it Discord times from when it got the status.
    pub start: u64,
}

/// Keeps Discord's status in step with the activity given last, on a thread of its own.
pub struct Presence {
    tx: mpsc::Sender<Option<Activity>>,
}

impl Presence {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || run(rx))
            .expect("spawn the Discord thread");
        Self { tx }
    }

    /// Shows `activity`, or clears the status with `None`.
    pub fn set(&self, activity: Option<Activity>) {
        let _ = self.tx.send(activity);
    }
}

fn run(rx: mpsc::Receiver<Option<Activity>>) {
    let mut wanted: Option<Activity> = None;
    let mut shown: Option<Activity> = None;
    let mut ipc: Option<Ipc> = None;
    loop {
        match rx.recv_timeout(RETRY) {
            Ok(activity) => wanted = activity,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Ok(activity) = rx.try_recv() {
            wanted = activity;
        }
        let Some(activity) = &wanted else {
            // Closing the connection clears the status.
            ipc = None;
            shown = None;
            continue;
        };
        if ipc.is_none() {
            ipc = Ipc::open();
            shown = None;
        }
        let Some(open) = &mut ipc else { continue };
        if shown.as_ref() == Some(activity) {
            continue;
        }
        match open.set(activity) {
            Ok(()) => shown = Some(activity.clone()),
            Err(e) => {
                tracing::debug!("discord: {e}");
                ipc = None;
            }
        }
    }
}

trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

struct Ipc {
    stream: Box<dyn Stream>,
    nonce: u64,
}

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

impl Ipc {
    fn open() -> Option<Self> {
        if APPLICATION_ID.is_empty() {
            return None;
        }
        let stream = (0..10).find_map(connect)?;
        let mut ipc = Self { stream, nonce: 0 };
        ipc.write(HANDSHAKE, &json!({ "v": 1, "client_id": APPLICATION_ID }))
            .ok()?;
        ipc.read().ok()?;
        Some(ipc)
    }

    fn set(&mut self, activity: &Activity) -> io::Result<()> {
        self.nonce += 1;
        let mut body = json!({
            "details": clip(&activity.details),
            "assets": { "large_image": LOGO, "large_text": "Riven Launcher" },
            "timestamps": { "start": activity.start },
        });
        if activity.state.chars().count() >= 2 {
            body["state"] = json!(clip(&activity.state));
        }
        self.write(
            FRAME,
            &json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": std::process::id(), "activity": body },
                "nonce": self.nonce.to_string(),
            }),
        )?;
        let reply = self.read()?;
        if reply["evt"] == "ERROR" {
            tracing::warn!("discord refused the status: {}", reply["data"]);
        }
        Ok(())
    }

    fn write(&mut self, op: u32, body: &Value) -> io::Result<()> {
        let body = body.to_string();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(body.as_bytes());
        self.stream.write_all(&frame)
    }

    /// The next reply, answering Discord's pings on the way.
    fn read(&mut self) -> io::Result<Value> {
        loop {
            let mut head = [0u8; 8];
            self.stream.read_exact(&mut head)?;
            let op = u32::from_le_bytes(head[..4].try_into().expect("4 bytes"));
            let len = u32::from_le_bytes(head[4..].try_into().expect("4 bytes"));
            let mut body = vec![0u8; len as usize];
            self.stream.read_exact(&mut body)?;
            let value: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            match op {
                PING => self.write(PONG, &value)?,
                CLOSE => return Err(io::Error::other(format!("closed: {value}"))),
                _ => return Ok(value),
            }
        }
    }
}

/// Discord limits each line to 128 characters.
fn clip(text: &str) -> String {
    text.chars().take(128).collect()
}

#[cfg(unix)]
fn connect(n: u32) -> Option<Box<dyn Stream>> {
    let name = format!("discord-ipc-{n}");
    let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(std::env::var_os)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "/tmp".into());
    // Flatpak and Snap builds of Discord put the socket in a folder of their own.
    let paths = [
        base.join(&name),
        base.join("app/com.discordapp.Discord").join(&name),
        base.join("snap.discord").join(&name),
    ];
    paths.iter().find_map(|path| {
        let stream = std::os::unix::net::UnixStream::connect(path).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        Some(Box::new(stream) as Box<dyn Stream>)
    })
}

#[cfg(windows)]
fn connect(n: u32) -> Option<Box<dyn Stream>> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\discord-ipc-{n}"))
        .ok()
        .map(|pipe| Box::new(pipe) as Box<dyn Stream>)
}

#[cfg(not(any(unix, windows)))]
fn connect(_: u32) -> Option<Box<dyn Stream>> {
    None
}

/// Where the player is, as the game log tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A singleplayer world.
    World,
    /// A server, by the address typed in.
    Server(String),
}

/// What a game log line says about where the player went: `Some(None)` is back to the menu.
pub fn place(line: &str) -> Option<Option<Place>> {
    let message = line.split_once("]: ").map_or(line, |(_, m)| m);
    if let Some(target) = message.strip_prefix("Connecting to ") {
        let (host, port) = target.rsplit_once(", ")?;
        let address = match port.trim() {
            "25565" => host.to_owned(),
            port => format!("{host}:{port}"),
        };
        return Some(Some(Place::Server(address)));
    }
    if message.starts_with("Starting integrated minecraft server") {
        return Some(Some(Place::World));
    }
    if message.starts_with("Stopping server") {
        return Some(None);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_reads_server_worlds_and_ignores_chat() {
        let server = "[12:00:01] [Render thread/INFO]: Connecting to play.example.org, 25565";
        assert_eq!(
            place(server),
            Some(Some(Place::Server("play.example.org".into())))
        );
        let port = "[12:00:01] [Render thread/INFO]: Connecting to 10.0.0.2, 25570";
        assert_eq!(
            place(port),
            Some(Some(Place::Server("10.0.0.2:25570".into())))
        );
        let world =
            "[12:00:02] [Server thread/INFO]: Starting integrated minecraft server version 1.21.4";
        assert_eq!(place(world), Some(Some(Place::World)));
        let chat = "[12:00:03] [Render thread/INFO]: [CHAT] <Steve> Connecting to a.b, 1";
        assert_eq!(place(chat), None);
        assert_eq!(
            place("[12:00:04] [Server thread/INFO]: Stopping server"),
            Some(None)
        );
    }
}
