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
pub(crate) struct Password { salt: [u8; 16], hash: Digest32 }
impl Password {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let mut parts = raw.split('$');
        if parts.next()? != "pbkdf2-sha256" || parts.next()? != "600000" { return None; }
        let result = Self { salt: decode(parts.next()?)?, hash: decode(parts.next()?)? };
        if parts.next().is_some() { return None; }
        Some(result)
    }
    pub(crate) fn verify(&self, password: &str) -> bool {
        pbkdf2::verify(PBKDF2_HMAC_SHA256, iterations(), &self.salt, password.as_bytes(), &self.hash).is_ok()
    }
}

pub fn hash_password(password: &str) -> std::result::Result<String, String> {
    if !valid_password(password) { return Err("Password must be 12–256 UTF-8 bytes".into()); }
    hash_secret(password)
}
pub(crate) fn hash_secret(password:&str)->std::result::Result<String,String>{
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
    inner: Mutex<Inner>,
    capacity: Arc<tokio::sync::Semaphore>,
}
impl Login {
    pub fn new() -> Self {
        Self { inner: Mutex::new(Inner::default()), capacity: Arc::new(tokio::sync::Semaphore::new(2)) }
    }
    fn attempt(&self, client: &str, known: bool) -> Result<()> {
        let now = Instant::now();
        let mut inner = self.inner.lock().map_err(|_| Error::internal())?;
        inner.attempts.retain(|when| now.duration_since(*when) < WINDOW);
        if inner.attempts.len() >= 30 { return Err(Error::busy()); }
        inner.attempts.push(now);
        // Unknown names use the global limit; never grow a map from untrusted names.
        if known {
            let attempts = inner.clients.entry(client.to_owned()).or_default();
            attempts.retain(|when| now.duration_since(*when) < WINDOW);
            if attempts.len() >= 5 { return Err(Error::busy()); }
            attempts.push(now);
        }
        Ok(())
    }
    async fn exchange(app: &Shared, client: String, password: String) -> Result<String> {
        let binding = app.password_binding(&client);
        app.login.attempt(&client, binding.is_some())?;
        let permit = app.login.capacity.clone().try_acquire_owned().map_err(|_| Error::busy())?;
        let known = if let Some(binding) = binding {
            let name = client.clone();
            app.store.run(move |db| db.client_password(&name, &binding))
                .await.map_err(|_| Error::internal())?
        } else { None };
        // Verify a dummy hash for an unknown or unconfigured client.
        let hash = known.as_deref().and_then(Password::parse);
        let exists = hash.is_some();
        let hash = hash.unwrap_or(Password { salt: [0;16], hash:[0;32] });
        let valid = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            hash.verify(&password)
        }).await.map_err(|_| Error::internal())?;
        if !exists || !valid { return Err(Error::unauthorized()); }
        let binding = binding.ok_or_else(Error::unauthorized)?;
        // Check the exact salted hash again on the serialized writer before
        // issuing a session. A concurrent reset must not admit an old password.
        let state = app.clone();
        app.store.run(move |db| {
            let current = db.client_password(&client, &binding)?;
            Ok::<_, rusqlite::Error>(if current == known { state.login.issue(client) } else { Err(Error::unauthorized()) })
        }).await.map_err(|_| Error::internal())?
    }

    fn issue(&self, client: String) -> Result<String> {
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
    fn revoke_client(&self, client: &str) {
        // A successful password reset invalidates all password sessions for
        // this client, even if the initiating HTTP request is disconnected.
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.sessions.retain(|_, session| session.client != client);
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

pub(crate) fn check_origin(headers: &HeaderMap) -> Result<()> {
    // A browser login is same-origin; native clients send no Origin and enforce HTTPS.
    if let Some(origin) = headers.get(header::ORIGIN) {
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok())
            .and_then(|h| h.parse::<axum::http::uri::Authority>().ok()).ok_or_else(Error::forbidden)?;
        let origin = origin.to_str().map_err(|_| Error::forbidden())?;
        let local = matches!(host.host(), "localhost" | "127.0.0.1" | "[::1]");
        if !origin.eq_ignore_ascii_case(&format!("https://{host}")) &&
            !(local && origin.eq_ignore_ascii_case(&format!("http://{host}"))) { return Err(Error::forbidden()); }
    }
    Ok(())
}

pub async fn login(State(app): State<Shared>, headers: HeaderMap, Json(input): Json<LoginRequest>) -> Result<Json<Value>> {
    check_origin(&headers)?;
    if !config::valid_id(&input.client) || !valid_password(&input.password) { return Err(Error::unauthorized()); }
    let token = Login::exchange(&app, input.client, input.password).await?;
    Ok(Json(json!({"token":token,"expires_seconds":SESSION_TTL.as_secs()})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasswordRequest { password: String, token: Option<String> }

/// Require explicit proof of the original token for the current client, even
/// if the request is already authenticated by a saved provisioned grant.
pub(crate) fn verify_recovery_token(app: &Shared, grant: &Grant, token: Option<&str>) -> Result<()> {
    let recovery = token.and_then(|token| app.authenticate(token)).ok_or_else(Error::forbidden)?;
    if recovery.session_key.is_some() || recovery.client != grant.client {
        return Err(Error::forbidden());
    }
    Ok(())
}

pub async fn password_status(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let binding = app.password_binding(&grant.client).ok_or_else(Error::unauthorized)?;
    let client = grant.client;
    let configured = app.store.run(move |db| db.client_password(&client, &binding))
        .await.map_err(|_| Error::internal())?.is_some();
    Ok(Json(json!({"configured": configured, "can_reset": true})))
}

pub async fn set_password(State(app): State<Shared>, headers: HeaderMap, Json(input): Json<PasswordRequest>) -> Result<Json<Value>> {
    check_origin(&headers)?;
    let grant = api::auth(&app, &headers).await?;
    verify_recovery_token(&app, &grant, input.token.as_deref())?;
    if !valid_password(&input.password) { return Err(Error::invalid()); }
    let binding = app.password_binding(&grant.client).ok_or_else(Error::unauthorized)?;
    let permit = app.login.capacity.clone().try_acquire_owned().map_err(|_| Error::busy())?;
    let hash = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        hash_password(&input.password)
    }).await.map_err(|_| Error::internal())?.map_err(|_| Error::internal())?;
    let state = app.clone();
    let client = grant.client;
    app.store.run(move |db| {
        db.set_client_password(&client, &binding, &hash)?;
        state.login.revoke_client(&client);
        Ok::<_, rusqlite::Error>(())
    }).await.map_err(|_| Error::internal())?;
    Ok(Json(json!({"configured":true,"can_reset":true})))
}

pub async fn logout(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant: Grant = api::auth(&app,&headers).await?;
    app.parental.revoke_scope(&grant);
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
        let login = Login::new();
        let token = login.issue("client".into()).ok().unwrap();
        let (client,key) = login.client(&token).unwrap();
        assert_eq!(client,"client");
        assert!(login.valid(&key));
        assert!(login.revoke(&key));
        assert!(login.client(&token).is_none());
        assert!(!login.valid(&key));
    }
}
