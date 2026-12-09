use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::path::{Path as FsPath, PathBuf};

#[derive(Clone)]
struct BrowserFiles { directory: PathBuf, embed: Option<(String,String)> }

pub fn routes(directory: &FsPath, embed: Option<(String,String)>) -> Result<Router, String> {
    if !directory.join("index.html").is_file() {
        return Err("web_ui must point to a built browser application".into());
    }
    Ok(Router::new()
        .route("/", get(index))
        .route("/assets/{file}", get(asset))
        .route("/youtube-embed", get(embed_html))
        .route("/youtube-embed.js", get(embed_script))
        .with_state(BrowserFiles { directory: directory.to_owned(), embed }))
}

fn host_matches(headers: &HeaderMap, origin: &str) -> bool {
    headers.get(header::HOST).and_then(|v|v.to_str().ok()).is_some_and(|host|
        origin.strip_prefix("https://").is_some_and(|authority| host.eq_ignore_ascii_case(authority)))
}
async fn index(State(files): State<BrowserFiles>, headers: HeaderMap) -> Response {
    // The unprivileged player origin never serves the authenticated application.
    if files.embed.as_ref().is_some_and(|(_,player)| host_matches(&headers,player)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut response = serve(files.directory.join("index.html"), "text/html; charset=utf-8", "no-cache").await;
    if let Some((app,player)) = &files.embed {
        if host_matches(&headers,app) {
            let csp = format!("{APP_CSP}; frame-src {player}");
            response.headers_mut().insert(header::CONTENT_SECURITY_POLICY,HeaderValue::from_str(&csp).expect("validated origin"));
        }
    }
    response
}
async fn embed_html(State(files): State<BrowserFiles>, headers: HeaderMap) -> Response {
    let Some((app,player)) = files.embed else { return StatusCode::NOT_FOUND.into_response(); };
    if !host_matches(&headers,&player) { return StatusCode::NOT_FOUND.into_response(); }
    let html = include_str!("youtube_embed.html").replace("APP_ORIGIN_PLACEHOLDER",&app);
    let csp = format!("default-src 'none'; script-src 'self' https://www.youtube.com; frame-src https://www.youtube.com https://www.youtube-nocookie.com; style-src 'unsafe-inline'; connect-src https://www.youtube.com; frame-ancestors {app}; base-uri 'none'; form-action 'none'");
    ([(header::CONTENT_TYPE,"text/html; charset=utf-8"),(header::CACHE_CONTROL,"no-store"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff"),
        (header::REFERRER_POLICY,"strict-origin-when-cross-origin"),(header::CONTENT_SECURITY_POLICY,csp.as_str())],html).into_response()
}
async fn embed_script(State(files): State<BrowserFiles>, headers: HeaderMap) -> Response {
    if !files.embed.as_ref().is_some_and(|(_,player)| host_matches(&headers,player)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8"),(header::CACHE_CONTROL,"no-cache"),
        (header::X_CONTENT_TYPE_OPTIONS,"nosniff")],include_str!("youtube_embed.js")).into_response()
}

async fn asset(State(files): State<BrowserFiles>, Path(file): Path<String>, headers: HeaderMap) -> Response {
    if files.embed.as_ref().is_some_and(|(_,player)| host_matches(&headers,player)) {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Serve only flat filenames emitted by Vite. The build directory is operator-owned.
    if !file.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let media_type = match file.rsplit_once('.').map(|(_, extension)| extension) {
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("ttf") => "font/ttf",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    serve(files.directory.join("assets").join(file), media_type, "public, max-age=31536000, immutable").await
}

const APP_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' https: blob: data:; media-src 'self' https: blob:; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

async fn serve(path: PathBuf, media_type: &'static str, cache: &'static str) -> Response {
    match tokio::fs::read(path).await {
        Ok(bytes) => ([
            (header::CONTENT_TYPE, media_type),
            (header::CACHE_CONTROL, cache),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CONTENT_SECURITY_POLICY, APP_CSP),
        ], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
