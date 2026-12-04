//! Initial transport port. Not yet wire-parity complete.
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::{Client, Url, StatusCode};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid portal configuration")] Configuration,
    #[error("portal URL must be an HTTP or HTTPS URL without embedded credentials, a query, or a fragment")]
    PortalUrl,
    #[error("portal transport failed")] Transport,
    #[error("portal authorization failed")] Unauthorized,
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
    /// Portal base URL, client page, or explicit load.php endpoint.
    pub endpoint: Url,
    pub mac: String,
    pub serial: String,
    pub device_id: String,
    pub device_id2: String,
    pub timezone: String,
    pub user_agent: String,
    pub device: Device,
}
struct PortalUrls {
    endpoint: Url,
    referer: Url,
    entry: Url,
}

impl Config {
    /// Canonical API URL before any same-origin discovery during authentication.
    pub fn portal_endpoint(&self) -> Result<Url> {
        Ok(self.portal_urls()?.endpoint)
    }

    fn portal_urls(&self) -> Result<PortalUrls> {
        let url = &self.endpoint;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none()
            || !url.username().is_empty() || url.password().is_some()
            || url.query().is_some() || url.fragment().is_some()
        {
            return Err(Error::PortalUrl);
        }

        let path = url.path().trim_end_matches('/');
        let (root, entry_path) = if let Some(root) = path.strip_suffix("/server/load.php") {
            (root.to_owned(), format!("{root}/c/index.html"))
        } else if let Some(root) = path.strip_suffix("/c") {
            (root.to_owned(), format!("{root}/c/"))
        } else if let Some((root, _)) = path.rsplit_once("/c/") {
            (root.to_owned(), url.path().to_owned())
        } else if path.is_empty() {
            ("/stalker_portal".into(), "/".into())
        } else {
            let root = if matches!(self.device, Device::Generic) && !path.ends_with("/stalker_portal") {
                format!("{path}/stalker_portal")
            } else {
                path.to_owned()
            };
            let entry_path = format!("{root}/c/");
            (root, entry_path)
        };

        let mut endpoint = url.clone();
        endpoint.set_path(&format!("{root}/server/load.php"));
        let mut referer = url.clone();
        referer.set_path(&format!("{root}/c/index.html"));
        let mut entry = url.clone();
        entry.set_path(&entry_path);
        Ok(PortalUrls { endpoint, referer, entry })
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind { Live, Movie, Series }
pub struct Page { pub rows: Vec<Value>, pub total_items: usize, pub page_size: usize }
impl Page {
    pub fn total_pages(&self) -> usize { self.total_items.div_ceil(self.page_size.max(1)).max(1) }
}
#[derive(Clone)]
pub struct Playback { pub url: Url, pub command: String, pub video_id: Option<String>, pub file_id: Option<String>, pub series: String }
pub struct SeriesEntry {
    pub id: String,
    pub title: String,
    pub number: Option<String>,
}
#[derive(Clone)]
pub struct Stalker {
    config: Config,
    client: Client,
    referer: Url,
    entry: Url,
    token: Option<String>,
    authenticated: Option<Instant>,
    bootstrapped: bool,
}
pub fn field(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        let x=&v[*k];
        x.as_str().filter(|s|!s.is_empty()).map(str::to_owned).or_else(||x.as_u64().map(|n|n.to_string()))
    })
}
fn favorite_ids(v:Value)->Result<std::collections::BTreeSet<String>> {
    v.as_array().ok_or(Error::Response("favorite IDs"))?.iter().map(|v| {
        let id=v.as_str().map(str::to_owned).or_else(||v.as_u64().map(|n|n.to_string())).ok_or(Error::Response("favorite ID"))?;
        if id.is_empty() || !id.bytes().all(|b|b.is_ascii_digit()) { return Err(Error::Response("favorite ID")); }
        Ok(id)
    }).collect()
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
fn media_file_id(command: &str) -> Option<&str> {
    command.strip_prefix("/media/file_")?.strip_suffix(".mpg")
        .filter(|id| !id.is_empty() && !id.contains('/'))
}

fn enabled(value: &Value) -> bool {
    value == true || value == 1 || value.as_str().is_some_and(|s| s == "1" || s.eq_ignore_ascii_case("true"))
}

fn series_entry(row: &Value, episode: bool) -> Option<SeriesEntry> {
    if enabled(&row["is_file"]) || (episode && enabled(&row["is_season"])) {
        return None;
    }
    let (id_key, title_key, number_keys, label) = if episode {
        ("episode_id", "series_name", &["series_number", "episode_number"][..], "Episode")
    } else {
        if enabled(&row["is_episode"]) {
            return None;
        }
        ("season_id", "season_name", &["season_number"][..], "Season")
    };
    let id = [id_key, "id"].into_iter()
        .find_map(|key| field(row, &[key]).filter(|id| id != "0"))?;
    let number = field(row, number_keys).filter(|n| n != "0");
    let title = field(row, &["name", "title", title_key])
        .unwrap_or_else(|| format!("{label} {}", number.as_deref().unwrap_or(&id)));
    Some(SeriesEntry { id, title, number })
}

fn playback(v: Value) -> Result<Playback> {
    if v.get("error").is_some_and(|e| !e.is_null() && e != false && e != "" && e != 0) {
        return Err(Error::Response("create_link rejected"));
    }
    for field in ["cmd", "url"] {
        if let Some(command) = v[field].as_str() {
            let s = command.trim();
            let s = s.split_once(char::is_whitespace)
                .filter(|(prefix, _)| prefix.eq_ignore_ascii_case("ffmpeg") || prefix.eq_ignore_ascii_case("ffrt"))
                .map_or(s, |(_, url)| url.trim_start());
            if let Ok(url) = Url::parse(s) {
                if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() && url.username().is_empty() && url.password().is_none() {
                    return Ok(Playback { url, command: command.into(), video_id: None, file_id: None, series: String::new() });
                }
            }
        }
    }
    Err(Error::Response("playback URL"))
}
impl Stalker {
    pub fn new(mut config: Config) -> Result<Self> {
        let PortalUrls { endpoint, referer, entry } = config.portal_urls()?;
        config.endpoint = endpoint;
        let client = Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_| Error::Transport)?;
        Ok(Self { config, client, referer, entry, token: None, authenticated: None, bootstrapped: false })
    }
    async fn call(&self, module: &str, action: &str, mut params: Params, auth: bool, token_cookie: bool) -> Result<Value> {
        if matches!(&self.config.device, Device::Mag520 { .. }) && module == "vod" && action == "get_ordered_list" {
            for (key, value) in [("movie_id","0"),("season_id","0"),("episode_id","0"),("category","*"),("fav","0"),("sortby","added"),("hd","0"),("not_ended","0"),("p","1")] {
                if !params.iter().any(|(k,_)| *k == key) { params.push((key,value.into())); }
            }
        }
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
        if matches!(response.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) { return Err(Error::Unauthorized); }
        if response.status() != StatusCode::OK { return Err(Error::Http(response.status())); }
        let body = response.text().await.map_err(|_| Error::Transport)?;
        if body.trim().trim_end_matches('.').eq_ignore_ascii_case("authorization failed") { return Err(Error::Unauthorized); }
        let v: Value = serde_json::from_str(&body).map_err(|_| Error::Response("JSON"))?;
        let js = &v["js"];
        if js.as_str().or_else(||js["error"].as_str()).or_else(||js["message"].as_str()).is_some_and(|s|s.trim().trim_end_matches('.').eq_ignore_ascii_case("authorization failed")) { return Err(Error::Unauthorized); }
        v.get("js").cloned().ok_or(Error::Response("missing js"))
    }
    pub async fn authenticate(&mut self) -> Result<()> {
        self.token = None; self.authenticated = None;
        if matches!(&self.config.device, Device::Mag520 { .. }) && !self.bootstrapped {
            self.bootstrap().await?;
            self.bootstrapped = true;
        }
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
        let result = self.call(module,action,params.clone(),true,true).await;
        if matches!(&result, Err(Error::Unauthorized)) {
            self.token = None; self.authenticated = None;
            if action.starts_with("get_") || action == "create_link" {
                self.authenticate().await?;
                let retry = self.call(module,action,params,true,true).await;
                if matches!(&retry, Err(Error::Unauthorized)) { self.token = None; self.authenticated = None; }
                return retry;
            }
        }
        result
    }
    async fn bootstrap(&mut self) -> Result<()> {
        let origin = self.config.endpoint.origin();
        let mut url = self.entry.clone();
        for _ in 0..6 {
            if url.origin() != origin || !url.username().is_empty() || url.password().is_some() {
                return Err(Error::Response("portal page redirected outside the configured origin or to a URL with embedded credentials"));
            }
            let r = self.client.get(url.clone()).header("User-Agent", &self.config.user_agent).header("Accept","text/html,application/xhtml+xml").send().await.map_err(|_|Error::Transport)?;
            if r.status().is_redirection() {
                url = url.join(r.headers().get("Location").and_then(|v|v.to_str().ok()).ok_or(Error::Response("redirect"))?).map_err(|_|Error::Response("invalid portal page redirect URL"))?;
                continue;
            }
            if r.status().is_success() {
                if let Some((root,_)) = url.path().rsplit_once("/c/") {
                    let root = root.to_owned();
                    self.config.endpoint.set_path(&format!("{root}/server/load.php"));
                    self.referer.set_path(&format!("{root}/c/index.html"));
                }
                let mut script = self.config.endpoint.clone();
                let path = script.path().replace("/server/load.php","/server/api/load_js.php");
                script.set_path(&path);
                let _ = self.client.get(script).header("User-Agent",&self.config.user_agent).header("Referer",self.referer.as_str()).send().await;
            } else if !matches!(r.status(),StatusCode::NOT_FOUND|StatusCode::METHOD_NOT_ALLOWED) { return Err(Error::Http(r.status())); }
            let _ = self.call("stb","get_types_list",vec![],false,false).await;
            return Ok(());
        }
        Err(Error::Response("too many redirects"))
    }
    pub async fn initialize(&mut self) -> Result<()> {
        self.ensure().await?;
        for (module,action,args) in [
            ("stb","get_localization",vec![]),
            ("stb","get_preload_images",vec![("gmode","720".into())]),
            ("itv","get_epg_info",vec![("period","5".into())]),
            ("stb","get_modules",vec![]),
            ("itv","get_all_channels",vec![("force_ch_link_check","".into())]),
            ("watchdog","get_events",vec![("cur_play_type","0".into()),("event_active_id","0".into()),("init","1".into())]),
            ("itv","get_fav_ids",vec![("force_ch_link_check","".into())]),
            ("remote_pvr","get_active_recordings",vec![]),
            ("itv","get_all_fav_channels",vec![("fav","1".into()),("force_ch_link_check","".into())]),
        ] { let _ = self.request(module,action,args).await; }
        Ok(())
    }
    pub async fn poll_events(&mut self) -> Result<Value> {
        self.request("watchdog","get_events",vec![("cur_play_type","0".into()),("event_active_id","0".into()),("init","0".into())]).await
    }
    pub async fn movie_details(&mut self, id: &str) -> Result<Value> {
        self.request("vod","get_movie_details",vec![("movie_id",id.into())]).await
    }
    pub async fn all_channels(&mut self) -> Result<Page> {
        page(self.request("itv","get_all_channels",vec![("force_ch_link_check","".into())]).await?)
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
    pub async fn series_entries(&mut self, movie: &str, season: Option<&str>) -> Result<Vec<SeriesEntry>> {
        let mut entries = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut pages = 1;
        let mut p = 1;
        while p <= pages {
            let data = self.series_page(movie, season, p).await?;
            if p == 1 {
                pages = data.total_pages();
            }
            if pages > 10_000 || (data.rows.is_empty() && p < pages) {
                return Err(Error::Response("incomplete series listing"));
            }
            entries.extend(data.rows.iter().filter_map(|row| series_entry(row, season.is_some()))
                .filter(|entry| seen.insert(entry.id.clone())));
            p += 1;
        }
        Ok(entries)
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
    pub async fn resolve_channel(&mut self, id: &str, cmd: &str) -> Result<Playback> {
        let link = self.create_link(Kind::Live,cmd,"").await?;
        if matches!(&self.config.device,Device::Mag520{..}) { let _ = self.request("itv","set_last_id",vec![("id",id.into())]).await; }
        Ok(link)
    }
    pub async fn resolve_video(&mut self, movie: &str, season: Option<&str>, episode: Option<&str>, number: Option<&str>) -> Result<Playback> {
        self.resolve_video_with_command(movie, season, episode, number, None).await
    }
    pub async fn resolve_video_with_command(&mut self, movie: &str, season: Option<&str>, episode: Option<&str>, number: Option<&str>, catalog_cmd: Option<&str>) -> Result<Playback> {
        let mut rows = self.file_page(movie,season,episode).await?.rows;
        if rows.is_empty() {
            if let Some(cmd) = catalog_cmd.filter(|cmd| media_file_id(cmd).is_some()) {
                rows.push(json!({"cmd": cmd}));
            }
        }
        let series = if episode.is_some() { number.unwrap_or("1") } else { "" };
        let mut attempted = std::collections::HashSet::new();
        for row in rows {
            let cmd = row["cmd"].as_str().filter(|s| !s.is_empty());
            let id = cmd.and_then(media_file_id).map(str::to_owned).or_else(|| field(&row,&["file_id","id"]));
            let mut commands = Vec::new();
            if let Some(cmd) = cmd { commands.push(cmd.to_owned()); }
            if let Some(id) = &id { commands.push(format!("/media/file_{id}.mpg")); }
            for cmd in commands {
                if !attempted.insert(cmd.clone()) { continue; }
                match self.create_link(Kind::Movie,&cmd,series).await {
                    Ok(mut link) => { link.video_id=Some(movie.into()); link.file_id=id.clone(); link.series=series.into(); return Ok(link); }
                    Err(Error::Response(_)) => continue,
                    Err(e) => return Err(e),
                }
            }
        }
        Err(Error::Response("no playable file"))
    }
    pub async fn finish_playback(&mut self, link: &Playback, position: Option<u64>) -> Result<()> {
        if !matches!(&self.config.device,Device::Mag520{..}) || link.video_id.is_none() { return Ok(()); }
        if let Some((base,query)) = link.command.split_once('?') {
            let mut expires = None;
            let keep: Vec<_> = query.split('&').filter(|part| {
                if let Some(value)=part.strip_prefix("e=") { expires=Some(value); false } else { true }
            }).collect();
            if let Some(e)=expires {
                let item=if keep.is_empty(){base.into()}else{format!("{base}?{}",keep.join("&"))};
                self.request("vod","del_link",vec![("item",item),("e",e.into())]).await?;
            }
        }
        if let (Some(video),Some(file),Some(pos))=(&link.video_id,&link.file_id,position) {
            if pos>0 && !link.series.is_empty() { self.request("vod","set_not_ended",vec![("video_id",video.clone()),("file_id",file.clone()),("series",link.series.clone()),("end_time",pos.to_string())]).await?; }
        }
        Ok(())
    }
    pub async fn toggle_live_favorite(&mut self, id: &str) -> Result<bool> {
        if id.is_empty() || !id.bytes().all(|b|b.is_ascii_digit()) { return Err(Error::Configuration); }
        let mut ids = favorite_ids(self.live_favorite_ids().await?)?;
        let adding = !ids.remove(id);
        if adding { ids.insert(id.into()); }
        self.request("itv","set_fav",vec![("fav_ch",ids.iter().cloned().collect::<Vec<_>>().join(","))]).await?;
        if favorite_ids(self.live_favorite_ids().await?)? != ids { return Err(Error::Response("favorite write unconfirmed")); }
        Ok(adding)
    }
    pub async fn live_favorite_ids(&mut self) -> Result<Value> { self.request("itv","get_fav_ids",vec![("force_ch_link_check","".into())]).await }
    pub async fn short_epg(&mut self, id: &str) -> Result<Value> { self.request("itv","get_short_epg",vec![("ch_id",id.into()),("size","10".into())]).await }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn config(url: &str, device: Device) -> Config {
        Config {
            endpoint: Url::parse(url).unwrap(),
            mac: String::new(),
            serial: String::new(),
            device_id: String::new(),
            device_id2: String::new(),
            timezone: String::new(),
            user_agent: String::new(),
            device,
        }
    }

    #[test]
    fn accepts_python_portal_urls_and_explicit_api_urls() {
        let mag520 = Device::Mag520 {
            signature: String::new(),
            prehash: String::new(),
            hw_version_2: String::new(),
            adid: String::new(),
        };
        for (device, input, endpoint, entry) in [
            (Device::Generic, "/", "/stalker_portal/server/load.php", "/"),
            (Device::Generic, "/prefix/", "/prefix/stalker_portal/server/load.php", "/prefix/stalker_portal/c/"),
            (Device::Generic, "/stalker_portal/", "/stalker_portal/server/load.php", "/stalker_portal/c/"),
            (mag520.clone(), "/", "/stalker_portal/server/load.php", "/"),
            (mag520.clone(), "/custom/", "/custom/server/load.php", "/custom/c/"),
            (mag520.clone(), "/custom/c/", "/custom/server/load.php", "/custom/c/"),
            (mag520.clone(), "/c/index.html", "/server/load.php", "/c/index.html"),
            (mag520.clone(), "/custom/c/shell.html", "/custom/server/load.php", "/custom/c/shell.html"),
            (mag520, "/custom/server/load.php", "/custom/server/load.php", "/custom/c/index.html"),
        ] {
            let config = config(&format!("https://example.test:8080{input}"), device);
            let canonical = config.portal_endpoint().unwrap();
            let portal = Stalker::new(config).unwrap();
            let root = endpoint.strip_suffix("/server/load.php").unwrap();
            assert_eq!(canonical.as_str(), format!("https://example.test:8080{endpoint}"));
            assert_eq!(portal.config.endpoint, canonical);
            assert_eq!(portal.referer.path(), format!("{root}/c/index.html"));
            assert_eq!(portal.entry.path(), entry);
        }
    }

    #[test]
    fn rejects_unsupported_portal_urls_before_connecting() {
        for url in [
            "ftp://example.test/stalker_portal",
            "https://user:pass@example.test/stalker_portal",
            "https://example.test/stalker_portal?token=value",
            "https://example.test/stalker_portal#fragment",
        ] {
            assert!(matches!(config(url, Device::Generic).portal_endpoint(), Err(Error::PortalUrl)));
        }
    }

    #[test] fn page_counts() {
        let p = page(json!({"data":[{}],"total_items":"15","max_page_items":"7"})).unwrap();
        assert_eq!(p.total_pages(),3);
        assert!(page(json!({"data":null})).is_err());
    }
    #[test] fn links() {
        assert_eq!(playback(json!({"cmd":"ffmpeg https://example.test/video"})).unwrap().url.host_str(),Some("example.test"));
        assert!(playback(json!({"cmd":"file:///etc/passwd"})).is_err());
        let link = playback(json!({"cmd": "FFRT\thttps://example.test/live.m3u8?token=one%2Ftwo"})).unwrap();
        assert_eq!(link.url.query(), Some("token=one%2Ftwo"));
    }

    #[test]
    fn series_rows_keep_portal_ids_separate_from_episode_numbers() {
        let season = series_entry(&json!({"id": "999", "season_id": 42, "season_number": 2}), false).unwrap();
        assert_eq!(season.id, "42");
        assert_eq!(season.title, "Season 2");
        let episode = series_entry(&json!({"id": "51", "episode_id": "0", "series_number": 3}), true).unwrap();
        assert_eq!(episode.id, "51");
        assert_eq!(episode.number.as_deref(), Some("3"));
        assert!(series_entry(&json!({"id": "90", "is_file": "1"}), true).is_none());
    }
}
