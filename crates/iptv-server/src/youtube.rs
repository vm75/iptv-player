//! Official Google OAuth and YouTube Data API. No stream extraction.
use crate::{api::{self, Error, Result}, state::Shared};
use axum::{extract::{Path, Query, State}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response, Redirect}, Json};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{Client, Url};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, io::Write, path::{Path as FsPath, PathBuf}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use tokio::sync::Mutex;
use subtle::ConstantTimeEq;

const SCOPE: &str = "https://www.googleapis.com/auth/youtube.readonly";
pub const CATEGORIES: [&str; 8] = ["sponsor","selfpromo","interaction","intro","outro","preview","music_offtopic","filler"];
const MAX_RESPONSE: usize = 2 * 1024 * 1024;

struct Settings { id: String, secret: String, redirect: Url, owner: String, key: LessSafeKey, path: PathBuf, embed_origin: Option<String> }
struct Pending { state: String, verifier: String, until: Instant }
struct Access { token: String, until: Instant }
#[derive(Default)]
struct Account { refresh: Option<String>, access: Option<Access>, pending: Option<Pending> }

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Segment { segment: [f64; 2], category: String, #[serde(rename = "actionType")] action: String }
type CachedSegments = HashMap<String, (Instant, Vec<Segment>)>;

pub struct Youtube {
    http: Client,
    config: Option<Settings>,
    account: Mutex<Account>,
    segments: Mutex<CachedSegments>,
}

fn random() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error::internal())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn key_from_hex(value: &str) -> std::result::Result<LessSafeKey, String> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("Invalid YouTube encryption key".into()); }
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i*2..i*2+2], 16).map_err(|_| "Invalid YouTube encryption key")?;
    }
    Ok(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| "Invalid YouTube encryption key")?))
}
fn seal(key: &LessSafeKey, token: &str) -> std::result::Result<Vec<u8>, String> {
    let mut nonce = [0; 12];
    getrandom::fill(&mut nonce).map_err(|_| "Cannot generate nonce")?;
    let mut data = token.as_bytes().to_vec();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(b"iptv-youtube-v1"), &mut data)
        .map_err(|_| "Cannot encrypt YouTube credentials")?;
    let mut out = nonce.to_vec(); out.extend(data); Ok(out)
}
fn unseal(key: &LessSafeKey, mut data: Vec<u8>) -> std::result::Result<String, String> {
    if data.len() < 28 || data.len() > 16384 { return Err("Invalid encrypted credentials".into()); }
    let nonce: [u8; 12] = data[..12].try_into().map_err(|_| "Invalid nonce")?;
    let token = key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(b"iptv-youtube-v1"), &mut data[12..])
        .map_err(|_| "Cannot decrypt YouTube credentials")?;
    String::from_utf8(token.to_vec()).map_err(|_| "Invalid YouTube credentials".into())
}
fn read_token(config: &Settings) -> std::result::Result<Option<String>, String> {
    let file = match fs::symlink_metadata(&config.path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot inspect YouTube credentials".into()),
    };
    if !file.is_file() || file.len() > 16384 { return Err("Invalid YouTube credential file".into()); }
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        if file.permissions().mode() & 0o077 != 0 { return Err("YouTube credentials must be owner-only".into()); }
    }
    Ok(Some(unseal(&config.key, fs::read(&config.path).map_err(|_| "Cannot read credentials")?)?))
}
fn save_token(config: &Settings, token: &str) -> Result<()> {
    let bytes = seal(&config.key, token).map_err(|_| Error::internal())?;
    let temp = config.path.with_extension(format!("tmp-{}", random()?));
    let result = (|| -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        let mut file = options.open(&temp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temp, &config.path)
    })();
    if result.is_err() { let _ = fs::remove_file(&temp); return Err(Error::internal()); }
    Ok(())
}
fn valid_video(id: &str) -> bool { id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') }
fn valid_channel(id: &str) -> bool { id.len() == 24 && id.starts_with("UC") && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') }
fn same(a: &str, b: &str) -> bool { bool::from(a.as_bytes().ct_eq(b.as_bytes())) }

fn validate_embed_origin(raw: &str, redirect: &Url) -> std::result::Result<String,String> {
    let url = Url::parse(raw).map_err(|_| "Invalid YouTube embed origin")?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() ||
        url.password().is_some() || url.path() != "/" || url.query().is_some() || url.fragment().is_some() ||
        url.origin() == redirect.origin() {
        return Err("YouTube embed requires a separate HTTPS origin (no path)".into());
    }
    Ok(url.origin().ascii_serialization())
}
impl Youtube {
    pub fn browser_embed(&self) -> Option<(String,String)> {
        let config = self.config.as_ref()?;
        Some((config.redirect.origin().ascii_serialization(),config.embed_origin.clone()?))
    }
    pub fn new(database: &FsPath) -> std::result::Result<Self, String> {
        let config = match std::env::var("IPTV_YOUTUBE_CLIENT_ID") {
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err("Invalid YouTube configuration".into()),
            Ok(id) => {
                let env = |name: &str| std::env::var(name).map_err(|_| format!("Missing {name}"));
                let redirect = Url::parse(&env("IPTV_YOUTUBE_REDIRECT_URI")?).map_err(|_| "Invalid YouTube redirect")?;
                if redirect.scheme() != "https" || redirect.path() != "/api/v1/youtube/callback" ||
                    redirect.query().is_some() || redirect.fragment().is_some() || !redirect.username().is_empty() ||
                    redirect.password().is_some() || redirect.host_str().is_none() || database.as_os_str() == ":memory:" {
                    return Err("YouTube requires an HTTPS callback and persistent database".into());
                }
                let secret = env("IPTV_YOUTUBE_CLIENT_SECRET")?;
                let owner = env("IPTV_YOUTUBE_OWNER_CLIENT")?;
                if id.is_empty() || secret.is_empty() || !crate::config::valid_id(&owner) { return Err("Invalid YouTube configuration".into()); }
                let embed_origin = match std::env::var("IPTV_YOUTUBE_EMBED_ORIGIN") {
                    Ok(raw) => Some(validate_embed_origin(&raw,&redirect)?),
                    Err(std::env::VarError::NotPresent) => None,
                    Err(_) => return Err("Invalid YouTube embed origin".into()),
                };
                Some(Settings { id, secret, redirect, owner, embed_origin, key: key_from_hex(&env("IPTV_YOUTUBE_TOKEN_KEY")?)?,
                    path: database.with_extension("youtube.enc") })
            }
        };
        let refresh = config.as_ref().map(read_token).transpose()?.flatten();
        let http = Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(15))
            .build().map_err(|_| "Cannot initialize YouTube HTTP client")?;
        Ok(Self { http, config, account: Mutex::new(Account { refresh, ..Default::default() }), segments: Mutex::new(HashMap::new()) })
    }
    pub fn validate_owner(&self, clients: &[crate::config::Client]) -> std::result::Result<(), String> {
        if let Some(c) = &self.config {
            if !clients.iter().any(|client| client.id == c.owner) { return Err("Unknown YouTube owner client".into()); }
        }
        Ok(())
    }
    fn owner(&self, client: &str) -> Result<&Settings> {
        self.config.as_ref().filter(|c| c.owner == client).ok_or_else(Error::forbidden)
    }
    async fn access(&self, account: &mut Account, config: &Settings) -> Result<String> {
        if let Some(access) = &account.access {
            if access.until > Instant::now() { return Ok(access.token.clone()); }
        }
        let refresh = account.refresh.as_deref().ok_or_else(Error::forbidden)?;
        let response = self.http.post("https://oauth2.googleapis.com/token").form(&[
            ("client_id", config.id.as_str()), ("client_secret", config.secret.as_str()),
            ("refresh_token", refresh), ("grant_type", "refresh_token"),
        ]).send().await.map_err(|_| Error::portal())?;
        let value = response_json(response).await?;
        let token = access_from(&value)?;
        let result = token.token.clone();
        account.access = Some(token);
        Ok(result)
    }
}
async fn response_json(mut response: reqwest::Response) -> Result<Value> {
    if !response.status().is_success() { return Err(Error::portal()); }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::portal())? {
        if bytes.len() + chunk.len() > MAX_RESPONSE { return Err(Error::portal()); }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Error::portal())
}
fn access_from(value: &Value) -> Result<Access> {
    let token = value["access_token"].as_str().filter(|s| !s.is_empty() && s.len() <= 8192).ok_or_else(Error::portal)?;
    let seconds = value["expires_in"].as_u64().unwrap_or(0).min(3600);
    if seconds < 60 { return Err(Error::portal()); }
    Ok(Access { token: token.into(), until: Instant::now() + Duration::from_secs(seconds - 30) })
}
pub async fn status(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let configured = app.youtube.owner(&grant.client).is_ok();
    let connected = configured && app.youtube.account.lock().await.refresh.is_some();
    let embed_origin = app.youtube.owner(&grant.client).ok().and_then(|c| c.embed_origin.as_deref());
    Ok(Json(json!({"configured":configured,"connected":connected,"playback":"official_handoff","tv_code":false,"automatic_skip":false,"embed_origin":embed_origin})))
}
pub async fn connect(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let config = app.youtube.owner(&grant.client)?;
    let mut account = app.youtube.account.lock().await;
    if account.refresh.is_some() { return Err(Error::conflict()); }
    let state = random()?; let verifier = random()?;
    let mut url = config.redirect.clone();
    url.set_path("/api/v1/youtube/authorize");
    url.query_pairs_mut().append_pair("state", &state);
    account.pending = Some(Pending { state, verifier, until: Instant::now() + Duration::from_secs(600) });
    Ok(Json(json!({"url":url.as_str(),"expires_seconds":600,"challenge_method":"S256"})))
}
#[derive(Deserialize)]
pub struct OAuthQuery { state: String, code: Option<String>, error: Option<String> }
pub async fn authorize(State(app): State<Shared>, Query(query): Query<OAuthQuery>) -> Response {
    let Some(config) = &app.youtube.config else { return oauth_message(false); };
    let account = app.youtube.account.lock().await;
    let Some(p) = account.pending.as_ref().filter(|p| p.until > Instant::now() && same(&p.state, &query.state)) else { return oauth_message(false); };
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(p.verifier.as_bytes()));
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").expect("constant URL");
    url.query_pairs_mut().extend_pairs([
        ("client_id", config.id.as_str()), ("redirect_uri", config.redirect.as_str()), ("response_type","code"),
        ("scope", SCOPE), ("access_type","offline"), ("prompt","consent"), ("state",p.state.as_str()),
        ("code_challenge",challenge.as_str()), ("code_challenge_method","S256"),
    ]);
    ([("cache-control","no-store"),("referrer-policy","no-referrer")], Redirect::to(url.as_str())).into_response()
}
fn oauth_message(success: bool) -> Response {
    let (status, message) = if success { (StatusCode::OK, "YouTube connected. Return to Media Player and refresh account status.") }
        else { (StatusCode::BAD_REQUEST, "YouTube authorization failed or expired. Return to Media Player and retry.") };
    (status, [("cache-control","no-store"),("referrer-policy","no-referrer")], message).into_response()
}
pub async fn callback(State(app): State<Shared>, Query(query): Query<OAuthQuery>) -> Response {
    oauth_message(finish(&app, query).await.is_ok())
}
async fn finish(app: &Shared, query: OAuthQuery) -> Result<()> {
    let config = app.youtube.config.as_ref().ok_or_else(Error::forbidden)?;
    let mut account = app.youtube.account.lock().await;
    if !account.pending.as_ref().is_some_and(|p| p.until > Instant::now() && same(&p.state,&query.state)) { return Err(Error::forbidden()); }
    let pending = account.pending.take().ok_or_else(Error::forbidden)?;
    if query.error.is_some() { return Err(Error::forbidden()); }
    let code = query.code.filter(|s| !s.is_empty() && s.len() <= 4096).ok_or_else(Error::invalid)?;
    let response = app.youtube.http.post("https://oauth2.googleapis.com/token").form(&[
        ("client_id",config.id.as_str()),("client_secret",config.secret.as_str()),("code",code.as_str()),
        ("redirect_uri",config.redirect.as_str()),("grant_type","authorization_code"),("code_verifier",pending.verifier.as_str()),
    ]).send().await.map_err(|_| Error::portal())?;
    let value = response_json(response).await?;
    if !value["scope"].as_str().unwrap_or("").split_whitespace().any(|s| s == SCOPE) { return Err(Error::forbidden()); }
    let refresh = value["refresh_token"].as_str().filter(|s| !s.is_empty() && s.len() <= 8192).ok_or_else(Error::portal)?;
    let access = access_from(&value)?;
    save_token(config, refresh)?;
    account.refresh = Some(refresh.into()); account.access = Some(access);
    Ok(())
}
pub async fn disconnect(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    let config = app.youtube.owner(&grant.client)?;
    let mut account = app.youtube.account.lock().await;
    let mut revoked = true;
    if let Some(token) = account.refresh.as_deref() {
        revoked = app.youtube.http.post("https://oauth2.googleapis.com/revoke").form(&[("token",token)])
            .send().await.is_ok_and(|r| r.status().is_success());
    }
    match fs::remove_file(&config.path) {
        Ok(()) => (), Err(e) if e.kind() == std::io::ErrorKind::NotFound => (), Err(_) => return Err(Error::internal()),
    }
    *account = Account::default();
    let (key, client, base) = (app.portal(&grant).key.clone(), grant.client.clone(), grant.base_profile);
    app.store.run(move |db| {
        for profile in db.connection_profiles(&key,&client,base)? {
            db.set_preference(profile.id,"youtube_watch_next","[]")?;
            db.set_preference(profile.id,PROGRESS_KEY,"[]")?;
        }
        Ok::<_, rusqlite::Error>(())
    }).await.map_err(|_| Error::internal())?;
    Ok(Json(json!({"connected":false,"revoked":revoked})))
}
#[derive(Deserialize)]
pub struct Browse { channel: Option<String>, q: Option<String>, page: Option<String> }
fn page_params(query: &Browse) -> Result<Vec<(&str, &str)>> {
    let mut pairs = vec![("part","snippet"),("maxResults","25")];
    if let Some(page) = query.page.as_deref() {
        if page.is_empty() || page.len()>512 || page.chars().any(char::is_control) { return Err(Error::invalid()); }
        pairs.push(("pageToken",page));
    }
    Ok(pairs)
}
async fn data(app: &Shared, headers: &HeaderMap, resource: &str, params: &[(&str,&str)]) -> Result<Value> {
    let grant = api::auth(app,headers).await?;
    let config = app.youtube.owner(&grant.client)?;
    // Serialize token refresh and keep disconnect from racing in-flight authorized data.
    let mut account = app.youtube.account.lock().await;
    let token = app.youtube.access(&mut account,config).await?;
    let response = app.youtube.http.get(format!("https://www.googleapis.com/youtube/v3/{resource}"))
        .bearer_auth(token).query(params).send().await.map_err(|_| Error::portal())?;
    if response.status() == StatusCode::UNAUTHORIZED { account.access = None; }
    response_json(response).await
}
async fn fetch_data(http: &Client, token: &str, resource: &str, params: &[(&str,&str)]) -> Result<Value> {
    response_json(http.get(format!("https://www.googleapis.com/youtube/v3/{resource}"))
        .bearer_auth(token).query(params).send().await.map_err(|_| Error::portal())?).await
}
fn video_row(row: &Value) -> Option<Value> {
    let s = &row["snippet"];
    let id = row["id"]["videoId"].as_str().or_else(|| s["resourceId"]["videoId"].as_str()).filter(|s| valid_video(s))?;
    if s["title"] == "Private video" || s["title"] == "Deleted video" { return None; }
    Some(json!({"id":id,"title":text(s,"title"),"channel":s["videoOwnerChannelTitle"].as_str().unwrap_or_else(||s["channelTitle"].as_str().unwrap_or("")),"published":text(s,"publishedAt"),"artwork":thumbnail(s)}))
}
async fn subscription_feed(app: &Shared, headers: &HeaderMap, query: &Browse) -> Result<Json<Value>> {
    use futures_util::{stream, StreamExt};
    let grant = api::auth(app,headers).await?;
    let config = app.youtube.owner(&grant.client)?;
    let mut params = page_params(query)?;
    params[1].1 = "10";
    params.extend([("mine","true"),("order","alphabetical")]);
    let mut account = app.youtube.account.lock().await;
    let token = app.youtube.access(&mut account,config).await?;
    let http = &app.youtube.http;
    let subs = fetch_data(http,&token,"subscriptions",&params).await?;
    let ids = subs["items"].as_array().into_iter().flatten().filter_map(|row|
        row["snippet"]["resourceId"]["channelId"].as_str().filter(|s| valid_channel(s))).collect::<Vec<_>>().join(",");
    if ids.is_empty() { return Ok(Json(json!({"items":[],"next":subs["nextPageToken"].as_str(),"partial":false}))); }
    let channels = fetch_data(http,&token,"channels",&[("part","contentDetails"),("id",&ids)]).await?;
    // Own each playlist ID and request context so the buffered futures are
    // Send without a higher-ranked borrowed-argument closure in the Axum handler.
    let playlists: Vec<String> = channels["items"].as_array().into_iter().flatten().filter_map(|row|
        row["contentDetails"]["relatedPlaylists"]["uploads"].as_str().map(str::to_owned)).collect();
    let http = app.youtube.http.clone();
    let pages = stream::iter(playlists).map(move |playlist: String| {
        let http = http.clone();
        let token = token.clone();
        async move {
            fetch_data(&http,&token,"playlistItems",&[("part","snippet"),("maxResults","5"),("playlistId",&playlist)]).await
        }
    }).buffer_unordered(4).collect::<Vec<_>>().await;
    let mut partial = false;
    let mut rows = Vec::new();
    for result in pages {
        match result {
            Ok(value) => rows.extend(value["items"].as_array().into_iter().flatten().filter_map(video_row)),
            Err(_) => partial = true,
        }
    }
    if partial && rows.is_empty() { return Err(Error::portal()); }
    rows.sort_by(|a,b| b["published"].as_str().cmp(&a["published"].as_str()));
    let mut seen = std::collections::HashSet::new();
    rows.retain(|row| seen.insert(row["id"].as_str().unwrap_or("").to_owned()));
    Ok(Json(json!({"items":rows,"next":subs["nextPageToken"].as_str(),"partial":partial})))
}
fn thumbnail(s: &Value) -> Option<&str> {
    ["medium","high","default"].iter().find_map(|k| s["thumbnails"][*k]["url"].as_str()
        .filter(|u| Url::parse(u).is_ok_and(|url| url.scheme()=="https" && url.host_str().is_some_and(|h| h=="i.ytimg.com" || h.ends_with(".googleusercontent.com")))))
}
fn text(s: &Value, key: &str) -> String { s[key].as_str().unwrap_or("").chars().take(512).collect() }
fn page(value: &Value, convert: impl Fn(&Value)->Option<Value>) -> Json<Value> {
    let items: Vec<_> = value["items"].as_array().into_iter().flatten().filter_map(convert).collect();
    Json(json!({"items":items,"next":value["nextPageToken"].as_str()}))
}
pub async fn subscriptions(State(app): State<Shared>, headers: HeaderMap, Query(query): Query<Browse>) -> Result<Json<Value>> {
    let mut params = page_params(&query)?;
    params.extend([("mine","true"),("order","alphabetical")]);
    let value = data(&app,&headers,"subscriptions",&params).await?;
    Ok(page(&value, |row| {
        let s = &row["snippet"]; let id = s["resourceId"]["channelId"].as_str().filter(|s| valid_channel(s))?;
        Some(json!({"id":id,"title":text(s,"title"),"artwork":thumbnail(s)}))
    }))
}
pub async fn videos(State(app): State<Shared>, headers: HeaderMap, Query(query): Query<Browse>) -> Result<Json<Value>> {
    if query.channel.is_none() && query.q.as_deref().is_none_or(|q| q.trim().is_empty()) {
        return subscription_feed(&app,&headers,&query).await;
    }
    let mut params = page_params(&query)?;
    let value;
    if let Some(q) = query.q.as_deref().filter(|q| !q.trim().is_empty()) {
        if q.len()>200 || q.chars().any(char::is_control) { return Err(Error::invalid()); }
        params.extend([("type","video"),("q",q)]);
        if let Some(channel) = query.channel.as_deref() {
            if !valid_channel(channel) { return Err(Error::invalid()); } params.push(("channelId",channel));
        }
        value = data(&app,&headers,"search",&params).await?;
    } else {
        let channel = query.channel.as_deref().filter(|s| valid_channel(s)).ok_or_else(Error::invalid)?;
        // Obtain uploads playlist from channels.list rather than assuming a private ID convention.
        let detail = data(&app,&headers,"channels",&[("part","contentDetails"),("id",channel)]).await?;
        let playlist = detail["items"][0]["contentDetails"]["relatedPlaylists"]["uploads"].as_str().ok_or_else(Error::missing)?;
        params.push(("playlistId",playlist));
        value = data(&app,&headers,"playlistItems",&params).await?;
    }
    Ok(page(&value, video_row))
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences { categories: Vec<String>, #[serde(default = "default_next")] include_next: bool, #[serde(default)] include_resume: bool }
fn default_next() -> bool { true }
impl Default for Preferences { fn default()->Self { Self { categories: vec![], include_next: true, include_resume: false } } }
fn valid_preferences(p: &Preferences) -> bool {
    p.categories.len() <= CATEGORIES.len() && p.categories.iter().all(|s| CATEGORIES.contains(&s.as_str())) &&
        p.categories.iter().enumerate().all(|(i,s)| !p.categories[..i].contains(s))
}
fn parse_preferences(raw: Option<String>) -> Preferences {
    raw.and_then(|s| serde_json::from_str::<Preferences>(&s).ok()).filter(valid_preferences).unwrap_or_default()
}
pub async fn preferences(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    let profile = grant.profile;
    let raw = app.store.run(move |db| db.preference(profile,"youtube_sponsorblock")).await.map_err(|_| Error::internal())?;
    let p = parse_preferences(raw);
    Ok(Json(json!(p)))
}
pub async fn set_preferences(State(app): State<Shared>, headers: HeaderMap, Json(p): Json<Preferences>) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    if !valid_preferences(&p) { return Err(Error::invalid()); }
    let profile = grant.profile; let raw = serde_json::to_string(&p).map_err(|_| Error::internal())?;
    let resume = p.include_resume;
    app.store.run(move |db| {
        db.set_preference(profile,"youtube_sponsorblock",&raw)?;
        if !resume { db.set_preference(profile,PROGRESS_KEY,"[]")?; }
        Ok::<_,rusqlite::Error>(())
    }).await.map_err(|_| Error::internal())?;
    Ok(Json(json!(p)))
}
// Watch Next is an explicit local queue, not inferred watch history. IDs expire after
// 30 days; queue metadata is fetched on demand. Resume checkpoints are stored separately.
#[derive(Clone, Serialize, Deserialize)]
struct Queued { id: String, added: u64 }
const QUEUE_KEY: &str = "youtube_watch_next";
const QUEUE_LIMIT: usize = 50;
const QUEUE_TTL: u64 = 30 * 24 * 3600;
fn epoch() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
fn read_queue(raw: Option<String>, now: u64) -> Vec<Queued> {
    let mut rows: Vec<Queued> = raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    rows.retain(|row| valid_video(&row.id) && row.added <= now && now-row.added < QUEUE_TTL);
    rows.truncate(QUEUE_LIMIT); rows
}
fn queue_json(rows: &[Queued]) -> String { serde_json::to_string(rows).expect("serializable queue") }
pub async fn queue(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    let config = app.youtube.owner(&grant.client)?;
    let mut account = app.youtube.account.lock().await;
    let token = app.youtube.access(&mut account,config).await?;
    let profile = grant.profile;
    let rows = app.store.run(move |db| {
        let rows = read_queue(db.preference(profile,QUEUE_KEY)?,epoch());
        db.set_preference(profile,QUEUE_KEY,&queue_json(&rows))?;
        Ok::<_,rusqlite::Error>(rows)
    }).await.map_err(|_| Error::internal())?;
    if rows.is_empty() { return Ok(Json(json!({"items":[]}))); }
    let ids = rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>().join(",");
    let data = fetch_data(&app.youtube.http,&token,"videos",&[("part","snippet"),("id",&ids)]).await?;
    let by_id: HashMap<_,_> = data["items"].as_array().into_iter().flatten().filter_map(|row| {
        let id = row["id"].as_str().filter(|id| valid_video(id))?;
        let snippet = &row["snippet"];
        Some((id.to_owned(),json!({"id":id,"title":text(snippet,"title"),"channel":text(snippet,"channelTitle"),"published":text(snippet,"publishedAt"),"artwork":thumbnail(snippet)})))
    }).collect();
    let mut items = Vec::new();
    let mut retained = Vec::new();
    for row in rows {
        if let Some(item) = by_id.get(&row.id) {
            items.push(item.clone()); retained.push(row);
        }
    }
    app.store.run(move |db| db.set_preference(profile,QUEUE_KEY,&queue_json(&retained))).await.map_err(|_| Error::internal())?;
    Ok(Json(json!({"items":items})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueChange { id: String, add: bool }
pub async fn set_queue(State(app): State<Shared>, headers: HeaderMap, Json(input): Json<QueueChange>) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    let config = app.youtube.owner(&grant.client)?;
    if !valid_video(&input.id) { return Err(Error::invalid()); }
    let mut account = app.youtube.account.lock().await;
    if input.add {
        let token = app.youtube.access(&mut account,config).await?;
        let value = fetch_data(&app.youtube.http,&token,"videos",&[("part","id"),("id",&input.id)]).await?;
        if !value["items"].as_array().is_some_and(|rows| rows.iter().any(|row| row["id"].as_str()==Some(input.id.as_str()))) { return Err(Error::missing()); }
    }
    let profile = grant.profile;
    let full = app.store.run(move |db| {
        let mut rows = read_queue(db.preference(profile,QUEUE_KEY)?,epoch());
        let exists = rows.iter().any(|row| row.id==input.id);
        if input.add && !exists {
            if rows.len()>=QUEUE_LIMIT { return Ok::<_,rusqlite::Error>(true); }
            rows.push(Queued{id:input.id,added:epoch()});
        } else if !input.add { rows.retain(|row| row.id!=input.id); }
        db.set_preference(profile,QUEUE_KEY,&queue_json(&rows))?;
        Ok(false)
    }).await.map_err(|_| Error::internal())?;
    if full { return Err(Error::conflict()); }
    Ok(Json(json!({"updated":true})))
}

// App-local playback state, never written to Google history. Opt-in, profile-scoped,
// bounded to 50 videos, with metadata refreshed on demand and a 30-day expiry.
const PROGRESS_KEY: &str = "youtube_progress";
const MAX_DURATION: u64 = 7 * 24 * 3600;
#[derive(Clone, Serialize, Deserialize)]
struct ResumeRow { id: String, position: u64, duration: u64, finished: bool, updated: u64 }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgressSample { position: u64, duration: u64, finished: bool }
fn valid_sample(position: u64, duration: u64) -> bool {
    duration > 0 && duration <= MAX_DURATION && position <= duration
}
fn read_resume(raw: Option<String>, now: u64) -> Vec<ResumeRow> {
    let mut rows: Vec<ResumeRow> = raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    rows.retain(|r| valid_video(&r.id) && valid_sample(r.position,r.duration) &&
        r.updated <= now && now-r.updated < QUEUE_TTL);
    rows.sort_by(|a,b| b.updated.cmp(&a.updated));
    rows.truncate(QUEUE_LIMIT);
    rows
}
pub async fn progress(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    app.youtube.owner(&grant.client)?;
    if !valid_video(&id) { return Err(Error::invalid()); }
    let account = app.youtube.account.lock().await;
    if account.refresh.is_none() { return Err(Error::forbidden()); }
    let profile = grant.profile;
    let row = app.store.run(move |db| {
        let prefs = parse_preferences(db.preference(profile,"youtube_sponsorblock")?);
        let rows = if prefs.include_resume { read_resume(db.preference(profile,PROGRESS_KEY)?,epoch()) } else { vec![] };
        db.set_preference(profile,PROGRESS_KEY,&serde_json::to_string(&rows).expect("resume JSON"))?;
        Ok::<_,rusqlite::Error>(rows.into_iter().find(|r| r.id==id && !r.finished))
    }).await.map_err(|_| Error::internal())?;
    Ok(Json(row.map(|r| json!({"position":r.position,"duration":r.duration})).unwrap_or_else(|| json!({"position":0,"duration":0}))))
}
pub async fn set_progress(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>, Json(sample): Json<ProgressSample>) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    app.youtube.owner(&grant.client)?;
    if !valid_video(&id) || !valid_sample(sample.position,sample.duration) { return Err(Error::invalid()); }
    let account = app.youtube.account.lock().await;
    if account.refresh.is_none() { return Err(Error::forbidden()); }
    let profile = grant.profile;
    let enabled = app.store.run(move |db| {
        if !parse_preferences(db.preference(profile,"youtube_sponsorblock")?).include_resume {
            return Ok::<_,rusqlite::Error>(false);
        }
        let now = epoch();
        let mut rows = read_resume(db.preference(profile,PROGRESS_KEY)?,now);
        rows.retain(|r| r.id!=id);
        if sample.finished {
            let mut queue = read_queue(db.preference(profile,QUEUE_KEY)?,now);
            queue.retain(|r| r.id!=id);
            db.set_preference(profile,QUEUE_KEY,&queue_json(&queue))?;
        }
        rows.insert(0,ResumeRow{id,position:sample.position,duration:sample.duration,finished:sample.finished,updated:now});
        rows.truncate(QUEUE_LIMIT);
        db.set_preference(profile,PROGRESS_KEY,&serde_json::to_string(&rows).expect("resume JSON"))?;
        Ok(true)
    }).await.map_err(|_| Error::internal())?;
    if !enabled { return Err(Error::forbidden()); }
    Ok(Json(json!({"updated":true})))
}
pub async fn resume_shelf(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    let config = app.youtube.owner(&grant.client)?;
    let mut account = app.youtube.account.lock().await;
    if account.refresh.is_none() { return Err(Error::forbidden()); }
    let profile = grant.profile;
    let rows = app.store.run(move |db| {
        let prefs = parse_preferences(db.preference(profile,"youtube_sponsorblock")?);
        let rows = if prefs.include_resume { read_resume(db.preference(profile,PROGRESS_KEY)?,epoch()) } else { vec![] };
        db.set_preference(profile,PROGRESS_KEY,&serde_json::to_string(&rows).expect("resume JSON"))?;
        Ok::<_,rusqlite::Error>(rows.into_iter().filter(|r| !r.finished && r.position>0 && r.position<r.duration).collect::<Vec<_>>())
    }).await.map_err(|_| Error::internal())?;
    if rows.is_empty() { return Ok(Json(json!({"items":[]}))); }
    let token = app.youtube.access(&mut account,config).await?;
    let ids = rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join(",");
    let data = fetch_data(&app.youtube.http,&token,"videos",&[("part","snippet"),("id",&ids)]).await?;
    let items: Vec<_> = rows.into_iter().filter_map(|r| {
        let video = data["items"].as_array()?.iter().find(|v| v["id"].as_str()==Some(r.id.as_str()))?;
        let s = &video["snippet"];
        Some(json!({"id":r.id,"title":text(s,"title"),"channel":text(s,"channelTitle"),"published":text(s,"publishedAt"),
            "artwork":thumbnail(s),"position":r.position,"duration":r.duration}))
    }).collect();
    Ok(Json(json!({"items":items})))
}

fn extract_segments(value: &Value, id: &str) -> Vec<Segment> {
    let mut out: Vec<_> = value.as_array().into_iter().flatten().filter(|v| v["videoID"].as_str()==Some(id))
        .flat_map(|v| v["segments"].as_array().into_iter().flatten())
        .filter_map(|v| serde_json::from_value::<Segment>(v.clone()).ok())
        .filter(|s| s.action=="skip" && CATEGORIES.contains(&s.category.as_str()) &&
            s.segment[0].is_finite() && s.segment[1].is_finite() && s.segment[0]>=0.0 && s.segment[1]>s.segment[0])
        .take(512).collect();
    out.sort_by(|a,b| a.segment[0].total_cmp(&b.segment[0])); out
}
pub async fn segments(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Result<Json<Value>> {
    api::auth(&app,&headers).await?;
    if !valid_video(&id) { return Err(Error::invalid()); }
    let mut cache = app.youtube.segments.lock().await;
    let now = Instant::now();
    cache.retain(|_,(until,_)| *until > now);
    if let Some((_,segments)) = cache.get(&id) { return Ok(Json(json!({"segments":segments,"automatic_skip":false}))); }
    let hash = format!("{:x}", Sha256::digest(id.as_bytes()));
    let categories = serde_json::to_string(&CATEGORIES).map_err(|_| Error::internal())?;
    let response = app.youtube.http.get(format!("https://sponsor.ajay.app/api/skipSegments/{}", &hash[..4]))
        .query(&[("categories",categories.as_str()),("actionTypes","[\"skip\"]")]).send().await.map_err(|_| Error::portal())?;
    let segments = if response.status()==StatusCode::NOT_FOUND { vec![] } else { extract_segments(&response_json(response).await?,&id) };
    if cache.len() >= 512 {
        if let Some(key) = cache.iter().min_by_key(|(_, (until,_))| *until).map(|(k,_)| k.clone()) { cache.remove(&key); }
    }
    cache.insert(id,(now+Duration::from_secs(900),segments.clone()));
    Ok(Json(json!({"segments":segments,"automatic_skip":false})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_token_roundtrip_and_tamper() {
        let key = key_from_hex(&"ab".repeat(32)).unwrap();
        let mut encrypted = seal(&key,"test refresh token").unwrap();
        assert!(!encrypted.windows(18).any(|s| s==b"test refresh token"));
        assert_eq!(unseal(&key,encrypted.clone()).unwrap(),"test refresh token");
        encrypted[15]^=1; assert!(unseal(&key,encrypted).is_err());
        assert!(key_from_hex(&"x".repeat(64)).is_err());
    }
    #[test]
    fn local_queue_drops_expired_and_invalid_rows() {
        let now = QUEUE_TTL + 100;
        let input = json!([{"id":"abcdefghijk","added":now-1},{"id":"zzzzzzzzzzz","added":1},
            {"id":"invalid","added":now},{"id":"yyyyyyyyyyy","added":now+1}]);
        let rows = read_queue(Some(input.to_string()),now);
        assert_eq!(rows.len(),1);
        assert_eq!(rows[0].id,"abcdefghijk");
    }
    #[test]
    fn embed_requires_distinct_https_origin() {
        let app = Url::parse("https://media.example/api/v1/youtube/callback").unwrap();
        assert_eq!(validate_embed_origin("https://player.example",&app).unwrap(),"https://player.example");
        for origin in ["https://media.example","http://player.example","https://player.example/path","https://user@player.example","https://player.example/?x=1"] {
            assert!(validate_embed_origin(origin,&app).is_err());
        }
    }
    #[test]
    fn progress_is_opt_in_bounded_and_expiring() {
        assert!(!parse_preferences(Some(r#"{"categories":[],"include_next":true}"#.into())).include_resume);
        assert!(valid_sample(12,100));
        assert!(!valid_sample(101,100));
        assert!(!valid_sample(0,0));
        let now = QUEUE_TTL + 100;
        let raw = json!([{"id":"abcdefghijk","position":10,"duration":30,"finished":false,"updated":now-1},
            {"id":"zzzzzzzzzzz","position":1,"duration":30,"finished":false,"updated":1},
            {"id":"yyyyyyyyyyy","position":31,"duration":30,"finished":false,"updated":now}]);
        let rows = read_resume(Some(raw.to_string()),now);
        assert_eq!(rows.len(),1);
        assert_eq!(rows[0].id,"abcdefghijk");
    }
    #[test]
    fn exact_video_match_and_valid_segments() {
        let v = json!([{"videoID":"abcdefghijk","segments":[
            {"segment":[9,12],"category":"intro","actionType":"skip"},
            {"segment":[2,3],"category":"sponsor","actionType":"skip"},
            {"segment":[-1,2],"category":"sponsor","actionType":"skip"},
            {"segment":[4,5],"category":"sponsor","actionType":"mute"}]},
            {"videoID":"zzzzzzzzzzz","segments":[{"segment":[1,2],"category":"sponsor","actionType":"skip"}]}]);
        let result=extract_segments(&v,"abcdefghijk");
        assert_eq!(result.len(),2); assert_eq!(result[0].segment,[2.,3.]);
        assert!(!valid_video("../abcdefgh")); assert!(valid_video("abcdefghijk"));
        assert!(!valid_preferences(&Preferences { categories: vec!["sponsor".into(),"sponsor".into()], include_next: true, include_resume: false }));
    }
}
