//! Les dernières vidéos d'une chaîne, lues dans son flux public : ni compte ni clé.
use novydeck_sdk::tr;
use reqwest::{blocking::Client, StatusCode};
use std::{collections::HashMap, io::Read, time::Duration};

const BASE: &str = "https://www.youtube.com";
/// Une page de chaîne pèse environ un mégaoctet.
const LARGEST: u64 = 6 << 20;
/// YouTube donne au plus quinze vidéos par flux.
pub const MOST: usize = 15;

#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub id: String,
    /// Date de mise en ligne, toujours au même format : l'ordre du texte est celui du temps.
    pub date: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Feed {
    pub channel: String,
    pub name: String,
    /// De la plus récente à la plus ancienne.
    pub videos: Vec<Video>,
}
impl Feed {
    pub fn since(&self, seen: &str) -> usize {
        self.videos
            .iter()
            .filter(|v| v.date.as_str() > seen)
            .count()
    }
    /// Repère à retenir : tout ce qui est déjà en ligne est vu.
    pub fn newest(&self) -> &str {
        self.videos.first().map_or("0", |v| &v.date)
    }
}

fn is_channel(id: &str) -> bool {
    id.len() == 24
        && id.starts_with("UC")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
/// Adresse d'une chaîne sur YouTube à partir de son lien, de son @nom ou de son identifiant.
pub fn channel(text: &str) -> Result<String, String> {
    let text = text.trim();
    let wrong = || tr("Lien invalide", "Invalid link").to_owned();
    if text.is_empty() {
        return Err(tr("Chaîne à choisir", "Pick a channel").into());
    }
    if is_channel(text) {
        return Ok(format!("channel/{text}"));
    }
    let link = if text.contains("://") {
        text.to_owned()
    } else if text.contains('/') {
        format!("https://{text}")
    } else {
        format!("{BASE}/@{}", text.trim_start_matches('@'))
    };
    let url = url::Url::parse(&link).map_err(|_| wrong())?;
    let host = url.host_str().unwrap_or("");
    if host != "youtube.com" && !host.ends_with(".youtube.com") {
        return Err(wrong());
    }
    let mut parts = url.path_segments().into_iter().flatten();
    match (parts.next().unwrap_or(""), parts.next().unwrap_or("")) {
        (name, _) if name.len() > 1 && name.starts_with('@') && !name.contains("%20") => {
            Ok(name.to_owned())
        }
        ("channel", id) if is_channel(id) => Ok(format!("channel/{id}")),
        (kind @ ("c" | "user"), name) if !name.is_empty() => Ok(format!("{kind}/{name}")),
        _ => Err(wrong()),
    }
}
fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &text[text.find(from)? + from.len()..];
    Some(&rest[..rest.find(to)?])
}
fn plain(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
fn read_feed(channel: &str, text: &str) -> Option<Feed> {
    let mut entries = text.split("<entry>");
    let head = entries.next().filter(|head| head.contains("<feed"))?;
    let mut videos: Vec<_> = entries
        .filter_map(|entry| {
            Some(Video {
                id: super::api::video_id(between(entry, "<yt:videoId>", "</")?)
                    .ok()
                    .filter(|id| !id.is_empty())?,
                date: between(entry, "<published>", "</")?.trim().to_owned(),
            })
        })
        .collect();
    videos.sort_by(|a, b| b.date.cmp(&a.date));
    Some(Feed {
        channel: channel.to_owned(),
        name: plain(between(head, "<title>", "</").unwrap_or("").trim()),
        videos,
    })
}
/// Identifiant de la chaîne dans sa propre page, jamais celui d'une chaîne qu'elle recommande.
fn find_channel(page: &str) -> Option<String> {
    [
        "feeds/videos.xml?channel_id=",
        "rel=\"canonical\" href=\"https://www.youtube.com/channel/",
        "\"externalId\":\"",
    ]
    .iter()
    .filter_map(|mark| page.split_once(mark)?.1.get(..24))
    .find(|id| is_channel(id))
    .map(str::to_owned)
}

pub struct Reader {
    base: String,
    http: Client,
    /// Identifiant des chaînes données par leur nom.
    known: HashMap<String, String>,
}
impl Reader {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            base: BASE.into(),
            http: Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .map_err(|e| e.to_string())?,
            known: HashMap::new(),
        })
    }
    fn page(&self, path: &str) -> Result<String, String> {
        let answer = self
            .http
            .get(format!("{}/{path}", self.base))
            // Répond « tout refuser » à la demande de cookies, qui remplacerait sinon la page.
            .header("Cookie", "SOCS=CAI")
            .send()
            .map_err(|_| tr("Hors ligne", "Offline"))?;
        match answer.status() {
            status if status.is_success() => {}
            StatusCode::NOT_FOUND => {
                return Err(tr("Chaîne introuvable", "Channel not found").into())
            }
            _ => return Err(tr("YouTube indisponible", "YouTube unavailable").into()),
        }
        let mut bytes = Vec::new();
        answer
            .take(LARGEST)
            .read_to_end(&mut bytes)
            .map_err(|_| tr("Hors ligne", "Offline"))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    pub fn read(&mut self, path: &str) -> Result<Feed, String> {
        let id = match (path.strip_prefix("channel/"), self.known.get(path)) {
            (Some(id), _) => id.to_owned(),
            (_, Some(id)) => id.clone(),
            _ => {
                let id = find_channel(&self.page(path)?)
                    .ok_or(tr("Chaîne introuvable", "Channel not found"))?;
                self.known.insert(path.to_owned(), id.clone());
                id
            }
        };
        let text = self.page(&format!("feeds/videos.xml?channel_id={id}"))?;
        read_feed(&id, &text)
            .ok_or_else(|| tr("YouTube indisponible", "YouTube unavailable").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener};
    const ID: &str = "UCabcdefghijklmnopqrstuv";
    const FEED: &str = r#"<?xml version="1.0"?><feed xmlns:yt="x"><title>Pains &amp; Jeux</title><published>2015-01-01T00:00:00+00:00</published>
<entry><yt:videoId>aaaaaaaaaaa</yt:videoId><title>Une</title><published>2026-12-01T10:00:00+00:00</published></entry>
<entry><yt:videoId>bbbbbbbbbbb</yt:videoId><title>Deux</title><published>2026-12-20T10:00:00+00:00</published></entry></feed>"#;

    #[test]
    fn channels_are_read_from_links_names_and_ids() {
        for (text, path) in [
            ("@NovyDeck", "@NovyDeck"),
            (" NovyDeck ", "@NovyDeck"),
            ("youtube.com/@NovyDeck", "@NovyDeck"),
            ("https://www.youtube.com/@NovyDeck/videos?x=1", "@NovyDeck"),
            ("https://m.youtube.com/user/ancien", "user/ancien"),
            ("https://youtube.com/c/Perso", "c/Perso"),
            (ID, "channel/UCabcdefghijklmnopqrstuv"),
            (
                "https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv",
                "channel/UCabcdefghijklmnopqrstuv",
            ),
        ] {
            assert_eq!(channel(text).as_deref(), Ok(path), "{text}");
        }
        for text in [
            "",
            "@",
            "https://exemple.fr/@NovyDeck",
            "https://fauxyoutube.com/@NovyDeck",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/channel/UC123",
        ] {
            assert!(channel(text).is_err(), "{text}");
        }
    }
    #[test]
    fn only_videos_after_the_last_visit_are_new() {
        let feed = read_feed(ID, FEED).unwrap();
        assert_eq!(feed.name, "Pains & Jeux");
        assert_eq!(feed.videos[0].id, "bbbbbbbbbbb", "la plus récente d'abord");
        assert_eq!(feed.since("0"), 2);
        assert_eq!(feed.since("2026-12-01T10:00:00+00:00"), 1);
        assert_eq!(feed.since(feed.newest()), 0);
        let empty = read_feed(ID, "<feed><title>Vide</title></feed>").unwrap();
        assert_eq!(empty.newest(), "0", "sa première vidéo sera nouvelle");
        assert!(read_feed(ID, "<html>panne</html>").is_none());
    }
    #[test]
    fn a_name_is_looked_up_once() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut reader = Reader::new().unwrap();
        reader.base = format!("http://{}", listener.local_addr().unwrap());
        let page = format!(
            r#"<a href="/channel/UCzzzzzzzzzzzzzzzzzzzzzz">autre</a><link rel="canonical" href="https://www.youtube.com/channel/{ID}">"#
        );
        let answers = vec![
            (200, page),
            (200, FEED.into()),
            (200, FEED.into()),
            (404, String::new()),
        ];
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in answers {
                let (mut socket, _) = listener.accept().unwrap();
                let mut bytes = [0u8; 4096];
                let n = socket.read(&mut bytes).unwrap();
                let request = String::from_utf8_lossy(&bytes[..n]).into_owned();
                seen.push(request.lines().next().unwrap().to_owned());
                write!(
                    socket,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            seen
        });
        assert_eq!(reader.read("@pains").unwrap().channel, ID);
        assert_eq!(reader.read("@pains").unwrap().videos.len(), 2);
        assert!(reader.read("@absente").is_err());
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("GET /@pains "));
        assert!(seen[1].contains(&format!("channel_id={ID} ")));
        assert!(
            seen[2].contains("feeds/videos.xml"),
            "la page n'est plus relue"
        );
    }
    /// YOUTUBE_CHANNELS : chaînes à lire pour de vrai ; YOUTUBE_BASE : autre adresse de YouTube.
    #[test]
    #[ignore = "lit le vrai YouTube"]
    fn live_real_channels_are_read() {
        let mut reader = Reader::new().unwrap();
        if let Ok(base) = std::env::var("YOUTUBE_BASE") {
            reader.base = base;
        }
        for text in std::env::var("YOUTUBE_CHANNELS").unwrap().split(',') {
            let feed = reader.read(&channel(text).unwrap()).unwrap();
            println!(
                "{text} : {} ({}), {} vidéos, la dernière du {}",
                feed.name,
                feed.channel,
                feed.videos.len(),
                feed.newest()
            );
            assert!(!feed.name.is_empty() && !feed.videos.is_empty());
        }
    }
}
