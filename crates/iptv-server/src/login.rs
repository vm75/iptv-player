//! Password exchange for server-provisioned client identities. Passwords are
//! never retained; bearer sessions are revocable, bounded and expire.
use crate::{api::{self, Error, Result}, config, state::{Grant, Shared}};
use axum::{extract::State, http::{HeaderMap, header}, Json};
use ring::pbkdf2::{self, PBKDF2_HMAC_SHA256};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, num::NonZeroU32, sync::{Arc, Mutex}, time::{Duration, Instant}};

const ROUNDS: u32 = 600_000;
const SESSION_TTL: Duration = Duration::from_secs(7 * 24 * 3600);
const WINDOW: Duration = Duration::from_secs(60);
type Digest32 = [u8; 32];

fn digest(token: &str) -> Digest32 { Sha256::digest(token.as_bytes()).into() }
fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
fn decode<const N: usize>(value: &str) -> Option<[u8; N]> {
    if value.len() != N * 2 || !value.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i*2..i*2+2], 16).ok()?;
    }
    Some(bytes)
}
fn iterations() -> NonZeroU32 { NonZeroU32::new(ROUNDS).unwrap() }
fn valid_password(password: &str) -> bool { (12..=256).contains(&password.len()) }

#[derive(Clone)]
struct Password { salt: [u8; 16], hash: Digest32 }
impl Password {
    fn parse(raw: &str) -> Option<Self> {
        let mut parts = raw.split('$');
        if parts.next()? != "pbkdf2-sha256" || parts.next()? != "600000" { return None; }
        let result = Self { salt: decode(parts.next()?)?, hash: decode(parts.next()?)? };
        if parts.next().is_some() { return None; }
        Some(result)
    }
    fn verify(&self, password: &str) -> bool {
        pbkdf2::verify(PBKDF2_HMAC_SHA256, iterations(), &self.salt, password.as_bytes(), &self.hash).is_ok()
    }
}

pub fn hash_password(password: &str) -> std::result::Result<String, String> {
    if !valid_password(password) { return Err("Password must be 12–256 UTF-8 bytes".into()); }
    let mut salt = [0; 16];
    getrandom::fill(&mut salt).map_err(|_| "Cannot generate password salt")?;
    let mut hash = [0; 32];
    pbkdf2::derive(PBKDF2_HMAC_SHA256, iterations(), &salt, password.as_bytes(), &mut hash);
    Ok(format!("pbkdf2-sha256${ROUNDS}${}${}", hex(&salt), hex(&hash)))
}

struct Session { client: String, until: Instant }
#[derive(Default)]
struct Inner {
    sessions: HashMap<Digest32, Session>,
    attempts: Vec<Instant>,
    clients: HashMap<String, Vec<Instant>>,
}
pub struct Login {
    passwords: HashMap<String, Password>,
    inner: Mutex<Inner>,
    capacity: Arc<tokio::sync::Semaphore>,
}
impl Login {
    pub fn new(clients: &[config::Client]) -> std::result::Result<Self, String> {
        let passwords = match std::env::var_os("IPTV_SERVER_PASSWORD_FILE") {
            Some(path) => {
                let raw: HashMap<String, String> = config::private_json(std::path::Path::new(&path))?;
                let mut passwords = HashMap::new();
                for (client, hash) in raw {
                    if !clients.iter().any(|c| c.id == client) { return Err("Unknown password client identity".into()); }
                    passwords.insert(client, Password::parse(&hash).ok_or("Invalid password hash")?);
                }
                passwords
            }
            None => HashMap::new(),
        };
        Ok(Self::from_passwords(passwords))
    }

    #[cfg(test)]
    pub(crate) fn disabled() -> Self { Self::from_passwords(HashMap::new()) }

    fn from_passwords(passwords: HashMap<String, Password>) -> Self {
        Self { passwords, inner: Mutex::new(Inner::default()), capacity: Arc::new(tokio::sync::Semaphore::new(2)) }
    }
    fn attempt(&self, client: &str) -> Result<()> {
        let now = Instant::now();
        let mut inner = self.inner.lock().map_err(|_| Error::internal())?;
        inner.attempts.retain(|when| now.duration_since(*when) < WINDOW);
        if inner.attempts.len() >= 30 { return Err(Error::busy()); }
        inner.attempts.push(now);
        // Unknown names use the global limit; never grow a map from untrusted names.
        if self.passwords.contains_key(client) {
            let attempts = inner.clients.entry(client.to_owned()).or_default();
            attempts.retain(|when| now.duration_since(*when) < WINDOW);
            if attempts.len() >= 5 { return Err(Error::busy()); }
            attempts.push(now);
        }
        Ok(())
    }
    async fn exchange(&self, client: String, password: String) -> Result<String> {
        self.attempt(&client)?;
        let permit = self.capacity.clone().try_acquire_owned().map_err(|_| Error::busy())?;
        let known = self.passwords.get(&client).cloned();
        let exists = known.is_some();
        // Verify a dummy hash for an unknown account to avoid a cheap timing oracle.
        let hash = known.unwrap_or(Password { salt: [0;16], hash:[0;32] });
        let valid = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            hash.verify(&password)
        }).await.map_err(|_| Error::internal())?;
        if !exists || !valid { return Err(Error::unauthorized()); }
        let mut bytes = [0;32];
        getrandom::fill(&mut bytes).map_err(|_| Error::internal())?;
        let token = hex(&bytes);
        let mut inner = self.inner.lock().map_err(|_| Error::internal())?;
        let now = Instant::now();
        inner.sessions.retain(|_, session| session.until > now);
        if inner.sessions.len() >= 512 || inner.sessions.values().filter(|s| s.client == client).count() >= 32 {
            return Err(Error::busy());
        }
        inner.sessions.insert(digest(&token), Session { client, until: now + SESSION_TTL });
        Ok(token)
    }
    pub fn client(&self, token: &str) -> Option<(String, Digest32)> {
        let key = digest(token);
        let inner = self.inner.lock().ok()?;
        let session = inner.sessions.get(&key).filter(|s| s.until > Instant::now())?;
        Some((session.client.clone(),key))
    }
    pub fn valid(&self, key: &Digest32) -> bool {
        self.inner.lock().is_ok_and(|inner| inner.sessions.get(key).is_some_and(|s| s.until > Instant::now()))
    }
    pub fn revoke(&self, key: &Digest32) -> bool {
        self.inner.lock().is_ok_and(|mut inner| inner.sessions.remove(key).is_some())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest { client: String, password: String }

pub async fn login(State(app): State<Shared>, headers: HeaderMap, Json(input): Json<LoginRequest>) -> Result<Json<Value>> {
    // A browser login is same-origin; native clients send no Origin and enforce HTTPS.
    if let Some(origin) = headers.get(header::ORIGIN) {
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok())
            .and_then(|h| h.parse::<axum::http::uri::Authority>().ok()).ok_or_else(Error::forbidden)?;
        let origin = origin.to_str().map_err(|_| Error::forbidden())?;
        let local = matches!(host.host(), "localhost" | "127.0.0.1" | "[::1]");
        if !origin.eq_ignore_ascii_case(&format!("https://{host}")) &&
            !(local && origin.eq_ignore_ascii_case(&format!("http://{host}"))) { return Err(Error::forbidden()); }
    }
    if !config::valid_id(&input.client) || !valid_password(&input.password) { return Err(Error::unauthorized()); }
    let token = app.login.exchange(input.client, input.password).await?;
    Ok(Json(json!({"token":token,"expires_seconds":SESSION_TTL.as_secs()})))
}
pub async fn logout(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant: Grant = api::auth(&app,&headers).await?;
    let revoked = grant.session_key.as_ref().is_some_and(|key| app.login.revoke(key));
    Ok(Json(json!({"revoked":revoked})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn password_hash_roundtrip() {
        let raw = hash_password("example-password").unwrap();
        let password = Password::parse(&raw).unwrap();
        assert!(password.verify("example-password"));
        assert!(!password.verify("another-password"));
        assert!(!raw.contains("example-password"));
        assert!(Password::parse("invalid").is_none());
    }
    #[tokio::test]
    async fn sessions_are_random_expiring_and_revocable() {
        let password = Password::parse(&hash_password("example-password").unwrap()).unwrap();
        let login = Login {
            passwords: HashMap::from([("client".to_owned(),password)]),
            inner: Mutex::new(Inner::default()),
            capacity: Arc::new(tokio::sync::Semaphore::new(2)),
        };
        let token = login.exchange("client".into(),"example-password".into()).await.ok().unwrap();
        let (client,key) = login.client(&token).unwrap();
        assert_eq!(client,"client");
        assert!(login.valid(&key));
        assert!(login.revoke(&key));
        assert!(login.client(&token).is_none());
        assert!(!login.valid(&key));
    }
}
