//! Initial transport port. Not yet wire-parity complete.
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::{Client, Url, StatusCode};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid portal configuration")] Configuration,
    #[error("portal transport failed")] Transport,
    #[error("portal returned HTTP {0}")] Http(StatusCode),
    #[error("unexpected portal response: {0}")] Response(&'static str),
}
type Result<T> = std::result::Result<T, Error>;
type Params = Vec<(&'static str, String)>;

#[derive(Clone)]
pub enum Device {
    Generic,
    Mag520 { signature: String, prehash: String, hw_version_2: String, adid: String },
}
#[derive(Clone)]
pub struct Config {
    /// Explicit load.php endpoint, no credentials or query.
    pub endpoint: Url,
    pub mac: String,
    pub serial: String,
    pub device_id: String,
    pub device_id2: String,
    pub timezone: String,
    pub user_agent: String,
    pub device: Device,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind { Live, Movie, Series }
pub struct Page { pub rows: Vec<Value>, pub total_items: usize, pub page_size: usize }
impl Page {
    pub fn total_pages(&self) -> usize { self.total_items.div_ceil(self.page_size.max(1)).max(1) }
}
pub struct Playback { pub url: Url, pub command: String }
pub struct Stalker {
    config: Config,
    client: Client,
    referer: Url,
    token: Option<String>,
    authenticated: Option<Instant>,
}
fn encode(s: &str) -> String { utf8_percent_encode(s, NON_ALPHANUMERIC).to_string() }
fn number(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|x| usize::try_from(x).ok()).or_else(|| v.as_str()?.parse().ok())
}
fn page(v: Value) -> Result<Page> {
    let rows = v["data"].as_array().ok_or(Error::Response("catalog data"))?.clone();
    let total_items = number(&v["total_items"]).unwrap_or(rows.len());
    let page_size = number(&v["max_page_items"]).filter(|x| *x > 0).unwrap_or(rows.len().max(1));
    Ok(Page { rows, total_items, page_size })
}
fn playback(v: Value) -> Result<Playback> {
    if v.get("error").is_some_and(|e| !e.is_null() && e != false && e != "" && e != 0) {
        return Err(Error::Response("create_link rejected"));
    }
    for field in ["cmd", "url"] {
        if let Some(command) = v[field].as_str() {
            let s = command.trim();
            let s = s.strip_prefix("ffmpeg ").or_else(|| s.strip_prefix("ffrt ")).unwrap_or(s);
            if let Ok(url) = Url::parse(s) {
                if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() && url.username().is_empty() && url.password().is_none() {
                    return Ok(Playback { url, command: command.into() });
                }
            }
        }
    }
    Err(Error::Response("playback URL"))
}
impl Stalker {
    pub fn new(config: Config) -> Result<Self> {
        let u = &config.endpoint;
        if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() || !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() || !u.path().ends_with("/server/load.php") {
            return Err(Error::Configuration);
        }
        let mut referer = u.clone();
        let path = u.path().trim_end_matches("/server/load.php").to_owned();
        referer.set_path(&format!("{path}/c/index.html"));
        let client = Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_| Error::Transport)?;
        Ok(Self { config, client, referer, token: None, authenticated: None })
    }
    async fn call(&self, module: &str, action: &str, mut params: Params, auth: bool, token_cookie: bool) -> Result<Value> {
        params.extend([("type", module.into()), ("action", action.into()), ("JsHttpRequest", "1-xml".into())]);
        let c = &self.config;
        let mut cookie = format!("mac={}; stb_lang=en; timezone={}", encode(&c.mac), encode(&c.timezone));
        let model = match &c.device {
            Device::Generic => { if token_cookie { if let Some(t) = &self.token { cookie.push_str(&format!("; token={}", encode(t))); } } "MAG250" },
            Device::Mag520 { adid, .. } => { cookie.push_str(&format!("; adid={}", encode(adid))); "MAG520" }
        };
        let mut r = self.client.get(c.endpoint.clone()).query(&params)
            .header("User-Agent", &c.user_agent).header("Referer", self.referer.as_str())
            .header("Accept", "*/*").header("X-User-Agent", format!("Model: {model}; Link: WiFi"))
            .header("Cookie", cookie);
        if model == "MAG520" { r = r.header("Referrer", self.referer.as_str()).header("Cache-Control", "no-cache"); }
        else { r = r.header("Accept-Language", "en-US,en;q=0.5").header("Pragma", "no-cache").header("Connection", "Close"); }
        if auth { r = r.bearer_auth(self.token.as_ref().ok_or(Error::Response("missing token"))?); }
        let response = r.send().await.map_err(|_| Error::Transport)?;
        if response.status() != StatusCode::OK { return Err(Error::Http(response.status())); }
        let v: Value = response.json().await.map_err(|_| Error::Response("JSON"))?;
        v.get("js").cloned().ok_or(Error::Response("missing js"))
    }
    pub async fn authenticate(&mut self) -> Result<()> {
        self.token = None; self.authenticated = None;
        let mut params = vec![("token", String::new())];
        if let Device::Mag520 { prehash, .. } = &self.config.device { params.push(("prehash", prehash.clone())); }
        let h = self.call("stb", "handshake", params, false, false).await?;
        let token = h["token"].as_str().filter(|s| !s.is_empty()).ok_or(Error::Response("handshake token"))?.to_owned();
        let c = &self.config;
        let (model, image, version, signature, prehash, hw, uid, random) = match &c.device {
            Device::Generic => ("MAG250", "218", "ImageDescription: 0.2.18-r23-250; ImageDate: Thu Sep 13 11:31:16 EEST 2018; PORTAL version: 5.6.2; API Version: JS API version: 343; STB API version: 146; Player Engine version: 0x58c", format!("{:X}", Sha256::digest(format!("{}{}{}{}", c.mac,c.serial,c.device_id,c.device_id2))), String::new(), format!("{:x}",sha1::Sha1::digest(c.mac.as_bytes())), "", h["random"].as_str().unwrap_or("").to_lowercase()),
            Device::Mag520 { signature, prehash, hw_version_2, .. } => ("MAG520", "220", "ImageDescription: 2.20.02-pub-520; ImageDate: Thu Apr 29 15:17:55 EEST 2021; PORTAL version: 5.6.10; API Version: JS API version: 343; STB API version: 146; Player Engine version: 0x588", signature.clone(), prehash.clone(), hw_version_2.clone(), c.device_id.as_str(), h["random"].as_str().filter(|s| !s.is_empty()).ok_or(Error::Response("handshake challenge"))?.into()),
        };
        let metrics = json!({"mac":c.mac,"sn":c.serial,"model":model,"type":"STB","uid":uid,"random":random}).to_string();
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| Error::Configuration)?.as_secs().to_string();
        let params = vec![("hd","1".into()),("ver",version.into()),("num_banks","2".into()),("sn",c.serial.clone()),("stb_type",model.into()),("client_type","STB".into()),("image_version",image.into()),("video_out","hdmi".into()),("device_id",c.device_id.clone()),("device_id2",c.device_id2.clone()),("signature",signature),("auth_second_step","1".into()),("hw_version","1.7-BD-00".into()),("not_valid_token","0".into()),("metrics",metrics),("hw_version_2",hw),("timestamp",timestamp),("api_signature","262".into()),("prehash",prehash)];
        self.token = Some(token);
        let result = self.call("stb","get_profile",params,true,false).await;
        match result {
            Ok(v) if v.as_object().is_some_and(|o| !o.is_empty()) && v["not_valid"] != 1 && v["not_valid"] != "1" => {
                if let Some(t) = v["token"].as_str().filter(|s| !s.is_empty()) { self.token = Some(t.into()); }
                self.authenticated = Some(Instant::now()); Ok(())
            }
            Ok(_) => { self.token = None; Err(Error::Response("profile rejected")) }
            Err(e) => { self.token = None; Err(e) }
        }
    }
    async fn ensure(&mut self) -> Result<()> {
        if self.authenticated.is_none_or(|t| t.elapsed() >= Duration::from_secs(3600)) { self.authenticate().await?; }
        Ok(())
    }
    pub async fn request(&mut self, module: &str, action: &str, params: Params) -> Result<Value> {
        self.ensure().await?;
        // Do not automatically replay potentially state-changing calls.
        self.call(module,action,params,true,true).await
    }
    pub async fn categories(&mut self, kind: Kind) -> Result<Vec<Value>> {
        let v = if kind == Kind::Live { self.request("itv","get_genres",vec![]).await? } else { self.request("vod","get_categories",vec![]).await? };
        let rows = if let Some(a) = v.as_array() { a.clone() } else if let Some(o) = v.as_object() {
            if o.contains_key("id") || o.contains_key("category_id") { vec![v.clone()] }
            else if o.values().all(Value::is_object) { o.values().cloned().collect() }
            else { return Err(Error::Response("categories")); }
        } else { return Err(Error::Response("categories")); };
        Ok(rows.into_iter().filter(|r| {
            if kind == Kind::Live { return true; }
            let name = ["title","name","category_name"].iter().find_map(|k| r[*k].as_str()).unwrap_or("").to_lowercase();
            let series = ["tv","series","show"].iter().any(|k| name.contains(k));
            !name.is_empty() && (series == (kind == Kind::Series))
        }).collect())
    }
    pub async fn catalog_page(&mut self, kind: Kind, category: &str, p: usize) -> Result<Page> {
        if p == 0 { return Err(Error::Configuration); }
        let (module,key) = if kind == Kind::Live { ("itv","genre") } else { ("vod","category") };
        page(self.request(module,"get_ordered_list",vec![(key,category.into()),("p",p.to_string())]).await?)
    }
    pub async fn series_page(&mut self, movie: &str, season: Option<&str>, p: usize) -> Result<Page> {
        if movie.is_empty() || p == 0 { return Err(Error::Configuration); }
        page(self.request("vod","get_ordered_list",vec![("movie_id",movie.into()),("season_id",season.unwrap_or("0").into()),("episode_id","0".into()),("p",p.to_string())]).await?)
    }
    pub async fn file_page(&mut self, movie: &str, season: Option<&str>, episode: Option<&str>) -> Result<Page> {
        let mut args = vec![("movie_id",movie.into()),("p","1".into())];
        if let Some(s) = season { args.push(("season_id",s.into())); }
        if let Some(e) = episode { args.push(("episode_id",e.into())); }
        page(self.request("vod","get_ordered_list",args).await?)
    }
    pub async fn create_link(&mut self, kind: Kind, command: &str, series: &str) -> Result<Playback> {
        let (module,storage) = if kind == Kind::Live { ("itv","0") } else { ("vod","") };
        playback(self.request(module,"create_link",vec![("cmd",command.into()),("series",series.into()),("forced_storage",storage.into()),("disable_ad","0".into()),("download","0".into()),("force_ch_link_check","0".into())]).await?)
    }
    pub async fn live_favorite_ids(&mut self) -> Result<Value> { self.request("itv","get_fav_ids",vec![("force_ch_link_check","".into())]).await }
    pub async fn short_epg(&mut self, id: &str) -> Result<Value> { self.request("itv","get_short_epg",vec![("ch_id",id.into()),("size","10".into())]).await }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn page_counts() {
        let p = page(json!({"data":[{}],"total_items":"15","max_page_items":"7"})).unwrap();
        assert_eq!(p.total_pages(),3);
        assert!(page(json!({"data":null})).is_err());
    }
    #[test] fn links() {
        assert_eq!(playback(json!({"cmd":"ffmpeg https://example.test/video"})).unwrap().url.host_str(),Some("example.test"));
        assert!(playback(json!({"cmd":"file:///etc/passwd"})).is_err());
    }
}
