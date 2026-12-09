//! Same-origin relay for streams resolved by the configured provider.
use crate::{
    api::{self, Error, Result},
    media, sessions,
    state::Shared,
};
use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::Response,
};
use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{net::IpAddr, path::Path as FsPath, sync::Arc, time::Duration};

pub struct BrowserMedia {
    trusted: reqwest::Client,
    public: reqwest::Client,
    artwork: iptv_core::artwork::ArtworkCache,
}

fn media_client() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
}

impl BrowserMedia {
    pub fn new(database: &FsPath) -> std::result::Result<Self, String> {
        let trusted = media_client()
            .build()
            .map_err(|_| "Browser media client unavailable")?;
        let public = media_client()
            .dns_resolver(Arc::new(PublicMediaDns))
            .build()
            .map_err(|_| "Browser media client unavailable")?;
        let cache = database
            .parent()
            .unwrap_or_else(|| FsPath::new("."))
            .join("browser-artwork");
        let artwork = iptv_core::artwork::ArtworkCache::new(cache, 128 * 1024 * 1024)?;
        Ok(Self {
            trusted,
            public,
            artwork,
        })
    }

    async fn fetch_stream(
        &self,
        mut url: Url,
        root: &Url,
        origins: &[Url],
        user_agent: &str,
        range: Option<&str>,
        mut public_only: bool,
    ) -> Result<(reqwest::Response, bool)> {
        for _ in 0..=4 {
            let client = if !public_only && allowed(&url, origins) {
                &self.trusted
            } else if public_target(&url, root) {
                public_only = true;
                &self.public
            } else {
                return Err(Error::media_origin());
            };
            let mut request = client
                .get(url.clone())
                .header(header::USER_AGENT, user_agent);
            // Playlist byte offsets change when its URLs are rewritten.
            if let Some(range) =
                range.filter(|_| !url.path().to_ascii_lowercase().ends_with(".m3u8"))
            {
                request = request.header(header::RANGE, range);
            }
            let response = request.send().await.map_err(|_| Error::portal())?;
            if !response.status().is_redirection() {
                return Ok((response, public_only));
            }
            let target = response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(Error::portal)?;
            let next = url.join(target).map_err(|_| Error::portal())?;
            if url.scheme() == "https"
                && next.scheme() != "https"
                && (public_only || !allowed(&next, origins))
            {
                return Err(Error::media_origin());
            }
            url = next;
        }
        Err(Error::portal())
    }
}

// The HTTP client connects to the addresses returned by this resolver. A
// separate DNS preflight would leave the real connection free to re-resolve.
struct PublicMediaDns;

impl reqwest::dns::Resolve for PublicMediaDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let addresses: Vec<_> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| public_address(address.ip()))
                .collect();
            if addresses.is_empty() {
                return Err(std::io::Error::other(
                    "Provider media did not resolve to a public address",
                )
                .into());
            }
            Ok(Box::new(addresses.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, _, _)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (192, 0, 0 | 2)
                    | (192, 88, 99)
                    | (192, 168, _)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            matches!(a, 0x2000..=0x3fff)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

pub fn public_target(url: &Url, root: &Url) -> bool {
    let playlist_origin = root.port().is_some_and(|port| port >= 1024)
        && root.path().to_ascii_lowercase().ends_with(".m3u8")
        && root.origin() == url.origin();
    safe_url(url)
        && (url.port().is_none() || playlist_origin)
        && url.host_str().is_some_and(|host| {
            match host.trim_matches(['[', ']']).parse::<IpAddr>() {
                Ok(ip) => public_address(ip),
                Err(_) => {
                    let host = host.trim_end_matches('.');
                    host.contains('.') && !host.ends_with(".localhost")
                }
            }
        })
}

pub fn origins(portal: &Url, configured: &[String]) -> std::result::Result<Vec<Url>, String> {
    let mut allowed = vec![portal.clone()];
    for value in configured {
        let url = Url::parse(value).map_err(|_| "Invalid browser media origin")?;
        if !safe_url(&url) || url.path() != "/" || url.query().is_some() || url.fragment().is_some()
        {
            return Err(
                "Browser media origins must be HTTP(S) origins without paths or credentials".into(),
            );
        }
        allowed.push(url);
    }
    Ok(allowed)
}

fn safe_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
}

pub fn allowed(url: &Url, origins: &[Url]) -> bool {
    safe_url(url) && origins.iter().any(|origin| url.origin() == origin.origin())
}

#[derive(Deserialize)]
pub struct Artwork {
    kind: String,
    id: String,
    #[serde(default)]
    detail: bool,
}

pub async fn artwork(
    State(app): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<Artwork>,
) -> Result<Response> {
    let grant = api::auth(&app, &headers).await?;
    let browser = app.browser_media.as_ref().ok_or_else(Error::missing)?;
    let row = media::visible(
        &app,
        &grant,
        iptv_core::kind_name(api::kind(&q.kind)?),
        &q.id,
    )
    .await?;
    let portal = app.portal(&grant);
    let detail = if q.detail {
        let (account, kind, id) = (portal.key.clone(), row.item.kind, row.item.id);
        app.reads
            .run(move |db| db.cached_metadata(&account, &kind, &id))
            .await
            .map_err(|_| Error::internal())?
    } else {
        None
    };
    let source = detail
        .and_then(|raw| api::entry_artwork(&raw, portal.artwork_base()))
        .or_else(|| api::entry_artwork(&row.item.raw, portal.artwork_base()))
        .ok_or_else(Error::missing)?;
    let url = Url::parse(&source).map_err(|_| Error::missing())?;
    if !allowed(&url, &portal.browser_media_origins) {
        return Err(Error::forbidden());
    }
    let path = browser
        .artwork
        .get(&source)
        .await
        .map_err(|_| Error::missing())?;
    let bytes = tokio::fs::read(path).await.map_err(|_| Error::missing())?;
    let mime = if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return Err(Error::missing());
    };
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "private, max-age=300")
        .header(header::VARY, "Authorization, X-Profile-ID")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from(bytes))
        .expect("static artwork headers"))
}

// Only resources advertised by a provider playlist receive a lease-local ID.
pub type Resources = Arc<std::sync::Mutex<hashlink::LinkedHashMap<String, (Url, bool)>>>;

#[derive(Deserialize)]
pub struct StreamQuery {
    part: Option<String>,
}

fn rewrite_playlist(
    input: &str,
    base: &Url,
    root: &Url,
    public_only: bool,
    origins: &[Url],
    path: &str,
    resources: &Resources,
) -> Result<String> {
    if input.lines().next() != Some("#EXTM3U") {
        return Err(Error::media_format());
    }
    let mut table = resources.lock().map_err(|_| Error::internal())?;
    let mut references = 0;
    let mut local = |value: &str| -> Result<String> {
        let target = base.join(value).map_err(|_| Error::media_format())?;
        let trusted = !public_only && allowed(&target, origins);
        if !trusted
            && (!public_target(&target, root)
                || (base.scheme() == "https" && target.scheme() != "https"))
        {
            return Err(Error::media_origin());
        }
        if value.contains("{$") || value.len() > 4096 {
            return Err(Error::media_format());
        }
        references += 1;
        if references > 16384 {
            return Err(Error::media_format());
        }
        let mut hash = Sha256::new();
        hash.update([u8::from(trusted)]);
        hash.update(target.as_str());
        let id = format!("{:x}", hash.finalize());
        table.insert(id.clone(), (target, !trusted));
        if table.len() > 16384 {
            table.pop_front();
        }
        Ok(format!("{path}?part={id}"))
    };
    let mut output = String::new();
    for line in input.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            let mut rest = line;
            while let Some((prefix, value)) = rest.split_once("URI=\"") {
                let (value, suffix) = value.split_once('"').ok_or_else(Error::media_format)?;
                output.push_str(prefix);
                output.push_str("URI=\"");
                output.push_str(&local(value)?);
                output.push('"');
                rest = suffix;
            }
            output.push_str(rest);
        } else if !line.is_empty() {
            output.push_str(&local(line)?);
        }
        output.push('\n');
    }
    Ok(output)
}

pub async fn stream(
    State(app): State<Shared>,
    Path((client, ticket)): Path<(String, String)>,
    Query(query): Query<StreamQuery>,
    headers: HeaderMap,
) -> Result<Response> {
    let browser = app.browser_media.as_ref().ok_or_else(Error::missing)?;
    let (root, user_agent, portal, mut closed, permit, resources) =
        sessions::browser_stream(&app, &client, &ticket).await?;
    let (url, public_only) = match &query.part {
        None => (root.clone(), false),
        Some(id) => resources
            .lock()
            .map_err(|_| Error::internal())?
            .to_back(id)
            .map(|value| value.clone())
            .ok_or_else(Error::missing)?,
    };
    let range = if let Some(range) = headers.get(header::RANGE) {
        let range = range.to_str().map_err(|_| Error::invalid())?;
        let valid = range
            .strip_prefix("bytes=")
            .and_then(|value| value.split_once('-'))
            .is_some_and(
                |(start, end)| match (start.parse::<u64>(), end.parse::<u64>()) {
                    (Ok(start), Ok(end)) => start <= end,
                    (Ok(_), Err(_)) => end.is_empty(),
                    (Err(_), Ok(end)) => start.is_empty() && end > 0,
                    _ => false,
                },
            );
        if !valid {
            return Err(Error::invalid());
        }
        Some(range)
    } else {
        None
    };
    let (mut upstream, public_only) = tokio::select! {
        response = browser.fetch_stream(url, &root, &portal.browser_media_origins, &user_agent, range, public_only) => response?,
        _ = closed.changed() => return Err(Error::missing()),
    };
    let status = upstream.status();
    if !matches!(
        status,
        StatusCode::OK | StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE
    ) {
        return Err(Error::portal());
    }
    let mime = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or("application/octet-stream");
    let playlist = upstream
        .url()
        .path()
        .to_ascii_lowercase()
        .ends_with(".m3u8")
        || mime.to_ascii_lowercase().contains("mpegurl");
    if playlist && status == StatusCode::OK {
        let mut bytes = Vec::new();
        while let Some(chunk) = tokio::select! {
            result = upstream.chunk() => result.map_err(|_| Error::portal())?,
            _ = closed.changed() => return Err(Error::missing()),
        } {
            if bytes.len() + chunk.len() > 1024 * 1024 {
                return Err(Error::media_format());
            }
            bytes.extend_from_slice(&chunk);
        }
        let input = std::str::from_utf8(&bytes).map_err(|_| Error::media_format())?;
        let path = format!("/api/v1/browser/stream/{client}/{ticket}");
        let playlist = rewrite_playlist(
            input,
            upstream.url(),
            &root,
            public_only,
            &portal.browser_media_origins,
            &path,
            &resources,
        )?;
        return Ok(Response::builder()
            .header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox",
            )
            .body(Body::from(playlist))
            .expect("static playlist headers"));
    }
    if status != StatusCode::RANGE_NOT_SATISFIABLE
        && !mime.starts_with("video/")
        && !mime.starts_with("audio/")
        && !(query.part.is_some() && matches!(mime, "text/vtt" | "application/mp4"))
        && mime != "application/octet-stream"
    {
        return Err(Error::media_format());
    }
    let mut response = Response::builder()
        .status(status)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        )
        .header("cross-origin-resource-policy", "same-origin");
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
    ] {
        if let Some(value) = upstream.headers().get(&name) {
            response = response.header(name, value);
        }
    }
    let body = futures_util::stream::unfold(
        (upstream, closed, permit),
        |(mut upstream, mut closed, permit)| async move {
            let chunk = tokio::select! {
                result = upstream.chunk() => result.transpose().map(|result| result.map_err(|_| std::io::Error::other("Provider stream interrupted"))),
                _ = closed.changed() => None,
            };
            chunk.map(|chunk| (chunk, (upstream, closed, permit)))
        },
    );
    Ok(response
        .body(Body::from_stream(body))
        .map_err(|_| Error::portal())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_children_keep_origin_policy_and_stable_references() {
        let base = Url::parse("http://portal.example:8080/show/index.m3u8").unwrap();
        let origins = vec![base.clone()];
        let resources = Resources::default();
        let input = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key?id=secret\"\nsegment.ts\n";
        let rewrite = || {
            rewrite_playlist(input, &base, &base, false, &origins, "/relay", &resources)
                .ok()
                .expect("valid playlist")
        };
        let result = rewrite();
        assert!(result.contains("URI=\"/relay?part="));
        assert!(!result.contains("secret"));
        assert_eq!(result, rewrite());
        assert_eq!(resources.lock().unwrap().len(), 2);
        let public = Url::parse("http://cdn.example/index.m3u8").unwrap();
        let child = format!("#EXTM3U\n{base}\n");
        assert!(
            rewrite_playlist(&child, &public, &public, true, &origins, "/relay", &resources)
                .is_err()
        );
    }

    #[test]
    fn configured_origins_match_exactly() {
        let portal = Url::parse("http://portal.example.test:8080/stalker").unwrap();
        let origins = origins(&portal, &["https://media.example.test".into()]).unwrap();
        for url in [
            "http://portal.example.test:8080/catalog",
            "https://media.example.test/movie.mp4",
        ] {
            assert!(allowed(&Url::parse(url).unwrap(), &origins));
        }
        for url in [
            "http://portal.example.test/movie.mp4",
            "https://other.example.test/movie.mp4",
            "http://user@portal.example.test:8080/movie.mp4",
            "file:///var/media/movie.mp4",
        ] {
            assert!(!allowed(&Url::parse(url).unwrap(), &origins));
        }
    }
    #[test]
    fn discovered_media_rejects_private_and_special_addresses() {
        let root = Url::parse("http://cdn.example.test:6061/live.m3u8").unwrap();
        for value in [
            "http://cdn.example.test:6061/segment.ts",
            "http://8.8.8.8/movie.mp4",
            "https://cdn.example.test/movie.mp4",
            "http://[2606:4700::1]/movie.mp4",
        ] {
            assert!(public_target(&Url::parse(value).unwrap(), &root), "{value}");
        }
        for value in [
            "http://127.0.0.1/movie.mp4",
            "http://169.254.169.254/media",
            "http://100.64.1.1/movie.mp4",
            "http://[::ffff:192.168.1.1]/media",
            "http://[2002:c0a8:101::]/media",
            "http://cdn.example.test:8080/media",
            "http://example.localhost./media",
            "http://user@cdn.example.test/media",
        ] {
            assert!(
                !public_target(&Url::parse(value).unwrap(), &root),
                "{value}"
            );
        }
    }
}
