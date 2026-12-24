//! Application Discord de l'utilisateur, et l'accès qu'elle a reçu.
use novydeck_sdk::{secret, tr};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

const PLUGIN: &str = "com.novydeck.discord";

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Account {
    pub client_id: String,
    client_secret: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    refresh_token: String,
}
/// Ce qui empêche d'obtenir un accès.
#[derive(Debug, PartialEq)]
pub enum Denied {
    /// Passager : on réessaiera tout seul.
    Later(String),
    /// Il faut que l'utilisateur recommence.
    Refused(String),
}

impl Account {
    /// Identifiants copiés du portail Discord : les erreurs de copie sont dites tout de suite.
    pub fn new(id: &str, secret: &str) -> Result<Self, String> {
        let (id, secret) = (id.trim(), secret.trim());
        if !(15..=22).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(tr(
                "L'identifiant est un long nombre (Application ID)",
                "The ID is a long number (Application ID)",
            )
            .into());
        }
        let known = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
        if !(16..=100).contains(&secret.len()) || !secret.bytes().all(known) {
            return Err(tr(
                "Copiez le « Client Secret » en entier",
                "Copy the whole “Client Secret”",
            )
            .into());
        }
        Ok(Self {
            client_id: id.into(),
            client_secret: secret.into(),
            ..Self::default()
        })
    }
    pub fn load() -> Result<Option<Self>, String> {
        let Some(plain) = secret::load(PLUGIN)? else {
            return Ok(None);
        };
        serde_json::from_slice(&plain)
            .map(Some)
            .map_err(|_| tr("Compte illisible", "Account unreadable").into())
    }
    pub fn save(&self) -> Result<(), String> {
        let plain = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        secret::save(PLUGIN, &plain)
    }
    pub fn forget() -> Result<(), String> {
        secret::forget(PLUGIN)
    }
    pub fn renewable(&self) -> bool {
        !self.refresh_token.is_empty()
    }
    /// Échange le code donné par Discord après l'accord de l'utilisateur.
    pub fn exchange(&mut self, code: &str) -> Result<(), Denied> {
        self.token(&[("grant_type", "authorization_code"), ("code", code)])
    }
    pub fn renew(&mut self) -> Result<(), Denied> {
        let old = self.refresh_token.clone();
        self.token(&[("grant_type", "refresh_token"), ("refresh_token", &old)])
    }
    fn token(&mut self, form: &[(&str, &str)]) -> Result<(), Denied> {
        let mut form = form.to_vec();
        form.push(("client_id", &self.client_id));
        form.push(("client_secret", &self.client_secret));
        let answer = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .and_then(|client| client.post(token_url()).form(&form).send())
            .map_err(|_| Denied::Later(tr("Hors ligne", "Offline").into()))?;
        match answer.status().as_u16() {
            200 => {}
            400 | 401 => {
                return Err(Denied::Refused(
                    tr("À reconnecter", "Reconnect Discord").into(),
                ))
            }
            _ => {
                return Err(Denied::Later(
                    tr("Discord indisponible", "Discord unavailable").into(),
                ))
            }
        }
        let unreadable = || Denied::Later(tr("Réponse illisible", "Unreadable reply").into());
        let answer: Value = answer.json().map_err(|_| unreadable())?;
        let field = |name: &str| answer[name].as_str().map(str::to_owned);
        self.access_token = field("access_token").ok_or_else(unreadable)?;
        if let Some(token) = field("refresh_token") {
            self.refresh_token = token;
        }
        Ok(())
    }
}
/// Les essais remplacent Discord par un faux serveur ; la version publiée n'a que la vraie adresse.
fn token_url() -> String {
    #[cfg(debug_assertions)]
    if let Ok(url) = std::env::var("NOVYDECK_TEST_DISCORD") {
        return url;
    }
    "https://discord.com/api/oauth2/token".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_mistakes_are_caught_before_asking_discord() {
        let (id, secret) = ("199737254929760256", "abcdefghijklmnopqrstuvwxyz-_0123");
        let account = Account::new(&format!(" {id}\n"), secret).ok().unwrap();
        assert_eq!(account.client_id, id);
        assert!(!account.renewable());
        assert!(Account::new(secret, id).is_err());
        assert!(Account::new(id, "").is_err());
        assert!(Account::new(id, "deux mots avec des espaces").is_err());
    }
}
