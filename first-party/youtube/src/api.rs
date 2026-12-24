//! Le direct vu par l'API YouTube : lequel est en cours, combien de spectateurs, et son chat.
//!
//! Google offre 10 000 unités par jour : une lecture en coûte 1, un message 20.
use crate::google;
use novydeck_sdk::tr;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

const BASE: &str = "https://www.googleapis.com/youtube/v3";
/// Longueur d'un message accepté par le chat de YouTube.
pub const LONGEST: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub id: String,
    /// `None` : YouTube ne donne pas le nombre (personne pour l'instant, ou compteur masqué).
    pub viewers: Option<u64>,
    chat: Option<String>,
}
#[cfg(test)]
impl Live {
    pub fn sample(id: &str, viewers: Option<u64>) -> Self {
        Self {
            id: id.into(),
            viewers,
            chat: None,
        }
    }
}

/// Identifiant d'une vidéo à partir de son lien ou de lui-même. Vide : le direct du compte.
pub fn video_id(text: &str) -> Result<String, String> {
    let text = text.trim();
    let id = match url::Url::parse(text) {
        Ok(url) => {
            let host = url.host_str().unwrap_or("").trim_start_matches("www.");
            let mut parts = url.path_segments().into_iter().flatten();
            let known = host == "youtube.com" || host.ends_with(".youtube.com");
            match parts.next() {
                Some(id) if host == "youtu.be" => id.to_owned(),
                Some("live" | "video" | "embed" | "shorts") if known => {
                    parts.next().unwrap_or("").to_owned()
                }
                _ if known => url
                    .query_pairs()
                    .find(|(key, _)| key == "v")
                    .map(|(_, id)| id.into_owned())
                    .unwrap_or_default(),
                _ => String::new(),
            }
        }
        Err(_) if text.is_empty() => return Ok(String::new()),
        Err(_) => text.to_owned(),
    };
    let valid = id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_');
    valid
        .then_some(id)
        .ok_or_else(|| tr("Lien invalide", "Invalid link").into())
}

pub struct Api {
    base: String,
    http: Client,
    token: Option<(String, Instant)>,
    /// Direct en cours, par vidéo demandée : évite de le rechercher à chaque message.
    known: HashMap<String, (Live, Instant)>,
}
impl Api {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            base: BASE.into(),
            http: Client::builder()
                .timeout(Duration::from_secs(10))
                .build()
                .map_err(|e| e.to_string())?,
            token: None,
            known: HashMap::new(),
        })
    }
    /// Compte changé ou retiré : plus rien de l'ancien ne doit servir.
    pub fn forget(&mut self) {
        self.token = None;
        self.known.clear();
    }
    fn token(&mut self) -> Result<String, String> {
        if let Some((token, until)) = &self.token {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
        let secret = google::load()?
            .filter(google::Secret::connected)
            .ok_or(tr("Non connecté", "Not connected"))?;
        let (token, life) = google::access(&secret)?;
        self.token = Some((token.clone(), Instant::now() + life));
        Ok(token)
    }
    fn call(
        &mut self,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let url = format!("{}/{path}", self.base);
        let token = self.token()?;
        let request = match body {
            Some(body) => self.http.post(url).json(body),
            None => self.http.get(url),
        };
        let answer = request
            .query(query)
            .bearer_auth(token)
            .send()
            .map_err(|_| tr("Hors ligne", "Offline"))?;
        let status = answer.status();
        let value: Value = answer.json().unwrap_or_default();
        if status.is_success() {
            return Ok(value);
        }
        if status.as_u16() == 401 {
            self.token = None;
        }
        let reason = value["error"]["errors"][0]["reason"]
            .as_str()
            .unwrap_or_default();
        Err(explain(status.as_u16(), reason))
    }
    /// Le direct demandé, ou `None` s'il n'y en a pas en ce moment.
    pub fn look(&mut self, video: &str) -> Result<Option<Live>, String> {
        let id = match self.known.get(video) {
            Some((live, _)) => live.id.clone(),
            None if !video.is_empty() => video.to_owned(),
            None => {
                let found = self.call(
                    "liveBroadcasts",
                    &[
                        ("part", "id"),
                        ("broadcastStatus", "active"),
                        ("broadcastType", "all"),
                        ("maxResults", "1"),
                    ],
                    None,
                )?;
                match found["items"][0]["id"].as_str() {
                    Some(id) => id.to_owned(),
                    None => return Ok(None),
                }
            }
        };
        let found = self.call(
            "videos",
            &[("part", "liveStreamingDetails"), ("id", &id)],
            None,
        )?;
        let live = read_live(&id, &found["items"][0]["liveStreamingDetails"]);
        match &live {
            Some(live) => {
                let entry = (live.clone(), Instant::now());
                self.known.insert(video.to_owned(), entry);
            }
            None => {
                self.known.remove(video);
            }
        }
        Ok(live)
    }
    pub fn say(&mut self, video: &str, text: &str) -> Result<(), String> {
        let recent = self
            .known
            .get(video)
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(60))
            .map(|(live, _)| live.clone());
        let live = match recent {
            Some(live) => live,
            None => self
                .look(video)?
                .ok_or(tr("Aucun direct", "No live stream"))?,
        };
        let chat = live.chat.ok_or(tr("Chat fermé", "Chat closed"))?;
        let body = json!({"snippet":{"liveChatId":chat,"type":"textMessageEvent",
            "textMessageDetails":{"messageText":text}}});
        let sent = self.call("liveChat/messages", &[("part", "snippet")], Some(&body));
        if sent.is_err() {
            // Le direct a pu changer : le prochain appui le cherchera de nouveau.
            self.known.remove(video);
        }
        sent.map(|_| ())
    }
}
fn read_live(id: &str, details: &Value) -> Option<Live> {
    if details["actualStartTime"].is_null() || !details["actualEndTime"].is_null() {
        return None;
    }
    // Google envoie ce nombre sous forme de texte.
    let viewers = details["concurrentViewers"].as_str();
    Some(Live {
        id: id.to_owned(),
        viewers: viewers.and_then(|n| n.parse().ok()),
        chat: details["activeLiveChatId"].as_str().map(str::to_owned),
    })
}
/// Ce que l'utilisateur peut comprendre, et corriger, d'un refus de YouTube.
fn explain(status: u16, reason: &str) -> String {
    match reason {
        "quotaExceeded" | "dailyLimitExceeded" => tr("Quota du jour atteint", "Daily quota used"),
        "rateLimitExceeded" | "userRateLimitExceeded" => tr("Trop rapide", "Too fast"),
        "accessNotConfigured" => tr("API à activer", "Enable the API"),
        "liveStreamingNotEnabled" => tr("Direct non activé", "Live not enabled"),
        "liveChatDisabled" | "liveChatEnded" | "liveChatNotFound" => {
            tr("Chat fermé", "Chat closed")
        }
        "insufficientPermissions" | "authError" => tr("À reconnecter", "Reconnect"),
        _ => match status {
            401 => tr("À reconnecter", "Reconnect"),
            403 => tr("Refusé par YouTube", "Refused by YouTube"),
            500.. => tr("YouTube indisponible", "YouTube unavailable"),
            _ => return format!("{} {status}", tr("Erreur YouTube", "YouTube error")),
        },
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread::JoinHandle,
    };

    /// Faux YouTube : donne ces réponses dans l'ordre et rend les demandes reçues.
    fn youtube(answers: Vec<(u16, Value)>) -> (Api, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut api = Api::new().unwrap();
        api.base = format!("http://{}", listener.local_addr().unwrap());
        api.token = Some(("jeton".into(), Instant::now() + Duration::from_secs(60)));
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in answers {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut bytes = [0u8; 4096];
                loop {
                    let n = socket.read(&mut bytes).unwrap();
                    request.extend_from_slice(&bytes[..n]);
                    let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
                    let Some(head) = text.find("\r\n\r\n") else {
                        continue;
                    };
                    let size = text
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "))
                        .map_or(0, |n| n.trim().parse().unwrap());
                    if request.len() >= head + 4 + size {
                        break;
                    }
                }
                seen.push(String::from_utf8(request).unwrap());
                let body = body.to_string();
                write!(socket, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            seen
        });
        (api, server)
    }
    fn on_air(viewers: &str) -> Value {
        json!({"items":[{"liveStreamingDetails":{"actualStartTime":"2026-12-24T18:00:00Z",
            "concurrentViewers":viewers,"activeLiveChatId":"chat"}}]})
    }

    #[test]
    fn links_become_video_ids() {
        for link in [
            "dQw4w9WgXcQ",
            " https://youtu.be/dQw4w9WgXcQ?t=3 ",
            "https://www.youtube.com/watch?app=desktop&v=dQw4w9WgXcQ",
            "https://youtube.com/live/dQw4w9WgXcQ",
            "https://studio.youtube.com/video/dQw4w9WgXcQ/livestreaming",
        ] {
            assert_eq!(video_id(link).as_deref(), Ok("dQw4w9WgXcQ"), "{link}");
        }
        assert_eq!(video_id("  ").as_deref(), Ok(""));
        for link in [
            "https://exemple.fr/watch?v=dQw4w9WgXcQ",
            "https://fauxyoutube.com/live/dQw4w9WgXcQ",
            "https://youtube.com/@novydeck",
            "trop court",
        ] {
            assert!(video_id(link).is_err(), "{link}");
        }
    }
    #[test]
    fn my_live_is_found_once_then_only_counted() {
        let (mut api, server) = youtube(vec![
            (200, json!({"items":[{"id":"abcdefghijk"}]})),
            (200, on_air("41")),
            (200, on_air("42")),
        ]);
        assert_eq!(api.look("").unwrap().unwrap().viewers, Some(41));
        assert_eq!(api.look("").unwrap().unwrap().viewers, Some(42));
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("GET /liveBroadcasts?"));
        assert!(seen[0].contains("broadcastStatus=active"));
        assert!(!seen[0].contains("mine="), "un seul filtre est permis");
        assert!(seen[1].contains("id=abcdefghijk"));
        assert!(seen[2].starts_with("GET /videos?"));
    }
    #[test]
    fn no_live_and_an_ended_live_both_read_as_off() {
        let ended =
            json!({"items":[{"liveStreamingDetails":{"actualStartTime":"a","actualEndTime":"b"}}]});
        let (mut api, server) = youtube(vec![
            (200, json!({"items":[]})),
            (200, json!({"items":[{"id":"abcdefghijk"}]})),
            (200, ended),
        ]);
        assert_eq!(api.look(""), Ok(None));
        assert_eq!(api.look(""), Ok(None));
        assert!(api.known.is_empty());
        server.join().unwrap();
    }
    #[test]
    fn a_hidden_count_is_not_shown_as_zero() {
        let details = json!({"actualStartTime":"a"});
        assert_eq!(read_live("x", &details).unwrap().viewers, None);
    }
    #[test]
    fn a_message_goes_to_the_chat_of_the_live() {
        let (mut api, server) = youtube(vec![(200, on_air("3")), (200, json!({}))]);
        api.say("abcdefghijk", "Merci « à tous » !").unwrap();
        let seen = server.join().unwrap();
        assert!(seen[1].starts_with("POST /liveChat/messages?part=snippet"));
        assert!(seen[1]
            .to_lowercase()
            .contains("authorization: bearer jeton"));
        let body: Value = serde_json::from_str(seen[1].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["snippet"]["liveChatId"], "chat");
        assert_eq!(
            body["snippet"]["textMessageDetails"]["messageText"],
            "Merci « à tous » !"
        );
    }
    #[test]
    fn nothing_is_sent_without_a_live() {
        let (mut api, server) = youtube(vec![(200, json!({"items":[]}))]);
        assert!(api.say("", "Bonjour").is_err());
        assert_eq!(server.join().unwrap().len(), 1);
    }
    #[test]
    fn refusals_are_explained() {
        let refused = json!({"error":{"errors":[{"reason":"quotaExceeded"}]}});
        let (mut api, server) = youtube(vec![(403, refused), (401, json!({}))]);
        assert_eq!(api.look("abcdefghijk"), Err(explain(403, "quotaExceeded")));
        assert!(api.look("abcdefghijk").is_err());
        assert!(api.token.is_none(), "un jeton refusé n'est pas réutilisé");
        server.join().unwrap();
    }
}
