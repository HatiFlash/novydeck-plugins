//! Commande locale officielle de Discord : un tube nommé, des trames et du JSON.
//! https://docs.discord.com/developers/topics/rpc
use novydeck_sdk::tr;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::io::AsRawHandle,
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Pipes::PeekNamedPipe;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// Un message plus grand n'est pas de Discord.
const LARGEST: usize = 16 << 20;
pub const QUICK: Duration = Duration::from_secs(5);

/// Réponse négative de Discord, ou tube fermé.
#[derive(Debug, PartialEq)]
pub enum Fault {
    /// Discord a répondu non : la liaison reste bonne.
    Said(i64, String),
    /// Plus personne au bout.
    Gone,
}
impl Fault {
    pub fn text(self) -> String {
        match self {
            Self::Said(_, text) => text,
            Self::Gone => closed(),
        }
    }
}
pub fn closed() -> String {
    tr("Discord est fermé", "Discord is closed").into()
}

pub struct Session {
    pipe: File,
    count: u64,
    /// Nouvelles arrivées pendant l'attente d'une réponse : (nom, contenu).
    news: VecDeque<(String, Value)>,
    pub user: String,
}
impl Session {
    /// Cherche un Discord qui accepte cette application ; d'autres logiciels ouvrent aussi ce tube.
    pub fn open(client_id: &str) -> Result<Self, Fault> {
        let mut fault = Fault::Gone;
        for i in 0..10 {
            let path = format!(r"\\?\pipe\discord-ipc-{i}");
            let Ok(pipe) = OpenOptions::new().read(true).write(true).open(path) else {
                continue;
            };
            match Self::greet(pipe, client_id) {
                Ok(session) => return Ok(session),
                Err(said @ Fault::Said(..)) => fault = said,
                Err(Fault::Gone) => {}
            }
        }
        Err(fault)
    }
    fn greet(pipe: File, client_id: &str) -> Result<Self, Fault> {
        let mut session = Self {
            pipe,
            count: 0,
            news: VecDeque::new(),
            user: String::new(),
        };
        session.write(HANDSHAKE, &json!({"v": 1, "client_id": client_id}))?;
        let limit = Instant::now() + QUICK;
        while Instant::now() < limit {
            let Some(message) = session.read()? else {
                sleep(Duration::from_millis(20));
                continue;
            };
            if message["evt"] == "READY" {
                let user = &message["data"]["user"];
                let name = user["global_name"].as_str().or(user["username"].as_str());
                session.user = name.unwrap_or("").into();
                return Ok(session);
            }
        }
        Err(Fault::Gone)
    }
    fn write(&mut self, kind: u32, body: &Value) -> Result<(), Fault> {
        let body = body.to_string();
        let mut frame = Vec::with_capacity(body.len() + 8);
        frame.extend(kind.to_le_bytes());
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body.as_bytes());
        self.pipe.write_all(&frame).map_err(|_| Fault::Gone)
    }
    /// Message suivant, sans attendre.
    fn read(&mut self) -> Result<Option<Value>, Fault> {
        let mut ready = 0u32;
        // SAFETY : le tube est ouvert, et Windows n'écrit que dans `ready`.
        let alive = unsafe {
            PeekNamedPipe(
                self.pipe.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut ready,
                std::ptr::null_mut(),
            )
        };
        if alive == 0 {
            return Err(Fault::Gone);
        }
        if ready < 8 {
            return Ok(None);
        }
        let mut head = [0u8; 8];
        self.pipe.read_exact(&mut head).map_err(|_| Fault::Gone)?;
        let number = |at: usize| u32::from_le_bytes([0, 1, 2, 3].map(|i| head[at + i]));
        let (kind, size) = (number(0), number(4) as usize);
        if size > LARGEST {
            return Err(Fault::Gone);
        }
        let mut body = vec![0u8; size];
        self.pipe.read_exact(&mut body).map_err(|_| Fault::Gone)?;
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        match kind {
            FRAME => Ok(Some(body)),
            PING => self.write(PONG, &body).map(|()| None),
            CLOSE => Err(match body["code"].as_i64() {
                // Identifiant d'application inconnu.
                Some(4000) => Fault::Said(4000, tr("Identifiant refusé", "ID refused").into()),
                _ => Fault::Gone,
            }),
            _ => Ok(None),
        }
    }
    /// Envoie une commande et attend sa réponse ; les nouvelles reçues entre-temps sont gardées.
    pub fn call(&mut self, cmd: &str, args: Value, patience: Duration) -> Result<Value, Fault> {
        self.send(json!({"cmd": cmd, "args": args}), patience)
    }
    pub fn subscribe(&mut self, event: &str) -> Result<Value, Fault> {
        self.send(json!({"cmd": "SUBSCRIBE", "evt": event, "args": {}}), QUICK)
    }
    fn send(&mut self, mut message: Value, patience: Duration) -> Result<Value, Fault> {
        self.count += 1;
        let nonce = format!("novydeck-{}", self.count);
        message["nonce"] = json!(nonce);
        self.write(FRAME, &message)?;
        let limit = Instant::now() + patience;
        while Instant::now() < limit {
            match self.read()? {
                Some(mut answer) if answer["nonce"] == json!(nonce) => {
                    let data = answer["data"].take();
                    if answer["evt"] == "ERROR" {
                        let text = data["message"].as_str().unwrap_or("Discord");
                        return Err(Fault::Said(data["code"].as_i64().unwrap_or(0), text.into()));
                    }
                    return Ok(data);
                }
                Some(news) => self.keep(news),
                None => sleep(Duration::from_millis(10)),
            }
        }
        let late = tr("Discord ne répond pas", "Discord does not answer");
        Err(Fault::Said(0, late.into()))
    }
    fn keep(&mut self, mut message: Value) {
        if message["cmd"] == "DISPATCH" {
            if let Some(name) = message["evt"].as_str().map(str::to_owned) {
                self.news.push_back((name, message["data"].take()));
            }
        }
    }
    /// Nouvelles arrivées depuis la dernière fois.
    pub fn news(&mut self) -> Result<Vec<(String, Value)>, Fault> {
        while let Some(message) = self.read()? {
            self.keep(message);
        }
        Ok(self.news.drain(..).collect())
    }
}
