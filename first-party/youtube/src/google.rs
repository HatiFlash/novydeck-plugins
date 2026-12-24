//! Connexion au compte Google : identifiant fourni par l'utilisateur, retour sur ce PC, PKCE,
//! et secrets chiffrés par Windows pour sa session.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use novydeck_sdk::tr;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

/// Le seul droit qui permette d'écrire dans le chat ; il couvre aussi la lecture du direct.
const SCOPE: &str = "https://www.googleapis.com/auth/youtube.force-ssl";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const PATIENCE: Duration = Duration::from_secs(300);

#[derive(Clone, Serialize, Deserialize)]
pub struct Secret {
    client_id: String,
    client_secret: String,
    refresh_token: String,
}
impl Secret {
    pub fn connected(&self) -> bool {
        !self.refresh_token.is_empty()
    }
}

fn path() -> Result<PathBuf, String> {
    Ok(PathBuf::from(
        std::env::var_os("APPDATA").ok_or(tr("Dossier introuvable", "Folder not found"))?,
    )
    .join("NovyDeck/plugins/com.novydeck.youtube/secrets.bin"))
}
fn crypt(data: &[u8], decrypt: bool) -> Result<Vec<u8>, String> {
    let failed = || {
        tr(
            "Chiffrement Windows indisponible",
            "Windows encryption unavailable",
        )
        .to_owned()
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| failed())?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY : `input` vit pendant l'appel ; Windows alloue `output`, copié puis libéré ici.
    unsafe {
        let ok = if decrypt {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(failed());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData as *mut _);
        Ok(bytes)
    }
}
pub fn load() -> Result<Option<Secret>, String> {
    let bytes = match fs::read(path()?) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(tr("Compte illisible", "Account unreadable").into()),
    };
    serde_json::from_slice(&crypt(&bytes, true)?)
        .map(Some)
        .map_err(|_| tr("Compte illisible", "Account unreadable").into())
}
pub fn save(secret: &Secret) -> Result<(), String> {
    let failed = |_| tr("Enregistrement impossible", "Could not save").to_owned();
    let path = path()?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let plain = serde_json::to_vec(secret).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, crypt(&plain, false)?).map_err(failed)?;
    fs::rename(tmp, path).map_err(failed)
}
pub fn forget() -> Result<(), String> {
    match fs::remove_file(path()?) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(tr("Suppression impossible", "Could not delete").into())
        }
        _ => Ok(()),
    }
}

/// Fichier JSON d'un client OAuth « Application de bureau ».
pub fn parse_client(raw: &str) -> Result<Secret, String> {
    if raw.len() > 65_536 {
        return Err(tr("Fichier trop grand", "File too large").into());
    }
    let data: Value =
        serde_json::from_str(raw).map_err(|_| tr("Fichier JSON invalide", "Invalid JSON file"))?;
    let field = |name: &str| {
        data["installed"][name]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                tr(
                    "Il faut un identifiant de type « Application de bureau »",
                    "The credentials must be of type “Desktop app”",
                )
                .to_owned()
            })
    };
    Ok(Secret {
        client_id: field("client_id")?,
        client_secret: field("client_secret")?,
        refresh_token: String::new(),
    })
}

fn token(form: &[(&str, &str)]) -> Result<Value, String> {
    let answer = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .and_then(|client| client.post(TOKEN_URL).form(form).send())
        .map_err(|_| tr("Hors ligne", "Offline"))?;
    // 400 et 401 : accès retiré ou expiré. Tout le reste est passager.
    match answer.status().as_u16() {
        200 => answer
            .json()
            .map_err(|_| tr("Réponse illisible", "Unreadable reply").into()),
        400 | 401 => Err(tr("À reconnecter", "Reconnect").into()),
        _ => Err(tr("Google indisponible", "Google unavailable").into()),
    }
}
/// Jeton d'accès et sa durée de vie.
pub fn access(secret: &Secret) -> Result<(String, Duration), String> {
    let answer = token(&[
        ("client_id", &secret.client_id),
        ("client_secret", &secret.client_secret),
        ("refresh_token", &secret.refresh_token),
        ("grant_type", "refresh_token"),
    ])?;
    let access = answer["access_token"]
        .as_str()
        .ok_or(tr("Réponse illisible", "Unreadable reply"))?;
    let life = answer["expires_in"].as_u64().unwrap_or(3600);
    Ok((
        access.to_owned(),
        Duration::from_secs(life.saturating_sub(60)),
    ))
}

fn random() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Une demande d'accès en cours : la page à ouvrir, et l'écoute du retour sur ce PC.
pub struct Login {
    pub link: String,
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    secret: Secret,
}
impl Login {
    pub fn new(secret: Secret) -> Result<Self, String> {
        let busy = |_| tr("Port local indisponible", "Local port unavailable").to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").map_err(busy)?;
        listener.set_nonblocking(true).map_err(busy)?;
        let port = listener.local_addr().map_err(busy)?.port();
        let redirect = format!("http://127.0.0.1:{port}/callback");
        let (state, verifier) = (random(), random());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let link = url::Url::parse_with_params(
            "https://accounts.google.com/o/oauth2/v2/auth",
            [
                ("client_id", secret.client_id.as_str()),
                ("redirect_uri", &redirect),
                ("response_type", "code"),
                ("scope", SCOPE),
                ("access_type", "offline"),
                ("prompt", "consent"),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("state", &state),
            ],
        )
        .map_err(|e| e.to_string())?
        .into();
        Ok(Self {
            link,
            listener,
            redirect,
            state,
            verifier,
            secret,
        })
    }
    /// Attend le retour du navigateur, puis échange le code contre un accès durable.
    pub fn wait(self, cancelled: impl Fn() -> bool) -> Result<Secret, String> {
        let code = self.code(cancelled)?;
        let answer = token(&[
            ("client_id", &self.secret.client_id),
            ("client_secret", &self.secret.client_secret),
            ("code", &code),
            ("code_verifier", &self.verifier),
            ("redirect_uri", &self.redirect),
            ("grant_type", "authorization_code"),
        ])?;
        let refresh_token = answer["refresh_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(tr(
                "Google n'a pas donné d'accès durable",
                "Google did not grant lasting access",
            ))?
            .to_owned();
        Ok(Secret {
            refresh_token,
            ..self.secret
        })
    }
    fn code(&self, cancelled: impl Fn() -> bool) -> Result<String, String> {
        let limit = Instant::now() + PATIENCE;
        while Instant::now() < limit && !cancelled() {
            let Ok((mut socket, _)) = self.listener.accept() else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let _ = socket.set_nonblocking(false);
            let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
            let mut bytes = [0u8; 4096];
            let n = socket.read(&mut bytes).unwrap_or(0);
            let answer = answer(&String::from_utf8_lossy(&bytes[..n]), &self.state);
            let (status, text) = match &answer {
                Some(Ok(_)) => (
                    "200 OK",
                    tr(
                        "Connexion reçue. Vous pouvez fermer cette page.",
                        "Connected. You can close this page.",
                    ),
                ),
                Some(Err(_)) => (
                    "200 OK",
                    tr(
                        "Accès refusé. Vous pouvez fermer cette page.",
                        "Access denied. You can close this page.",
                    ),
                ),
                None => (
                    "400 Bad Request",
                    tr("Demande inconnue.", "Unknown request."),
                ),
            };
            let body = format!("<!doctype html><meta charset=utf-8><title>NovyDeck</title><body style='font:18px system-ui;background:#0b0d12;color:#fff;display:grid;place-items:center;height:90vh'>{text}</body>");
            let _ = write!(socket, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            if let Some(answer) = answer {
                return answer;
            }
        }
        Err(tr(
            "Connexion abandonnée (5 minutes maximum)",
            "Sign-in dropped (5 minutes at most)",
        )
        .into())
    }
}
/// Lit le retour du navigateur. `None` : ce n'est pas la réponse attendue, on continue d'écouter.
fn answer(request: &str, state: &str) -> Option<Result<String, String>> {
    let target = request.lines().next()?.split_whitespace().nth(1)?;
    let url = url::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let get = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if url.path() != "/callback" || get("state").as_deref() != Some(state) {
        return None;
    }
    match get("code") {
        Some(code) => Some(Ok(code)),
        None => get("error").map(|_| Err(tr("Accès refusé", "Access denied").into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn secret() -> Secret {
        parse_client(r#"{"installed":{"client_id":"id","client_secret":"s"}}"#).unwrap()
    }
    #[test]
    fn only_desktop_credentials_are_accepted() {
        assert!(!secret().connected());
        assert!(parse_client(r#"{"web":{"client_id":"id","client_secret":"s"}}"#).is_err());
        assert!(parse_client("pas du json").is_err());
        assert!(parse_client(&" ".repeat(70_000)).is_err());
    }
    #[test]
    fn the_page_asks_for_one_right_and_uses_pkce() {
        let login = Login::new(secret()).unwrap();
        let url = url::Url::parse(&login.link).unwrap();
        let get = |k: &str| {
            url.query_pairs()
                .find(|(n, _)| n == k)
                .unwrap()
                .1
                .into_owned()
        };
        assert_eq!(get("scope"), SCOPE);
        assert_eq!(get("code_challenge_method"), "S256");
        assert_eq!(get("state"), login.state);
        assert!(get("redirect_uri").starts_with("http://127.0.0.1:"));
        assert!(!login.link.contains(&login.verifier));
    }
    #[test]
    fn only_the_expected_answer_is_taken() {
        let ask = |target: &str| answer(&format!("GET {target} HTTP/1.1\r\n\r\n"), "abc");
        assert_eq!(
            ask("/callback?state=abc&code=4%2F1"),
            Some(Ok("4/1".into()))
        );
        assert!(ask("/callback?state=autre&code=1").is_none());
        assert!(ask("/favicon.ico").is_none());
        assert!(ask("/callback?state=abc&error=access_denied")
            .unwrap()
            .is_err());
    }
    #[test]
    fn windows_encrypts_the_account() {
        let hidden = crypt(b"jeton", false).unwrap();
        assert!(!hidden.windows(5).any(|w| w == b"jeton"));
        assert_eq!(crypt(&hidden, true).unwrap(), b"jeton");
    }
}
