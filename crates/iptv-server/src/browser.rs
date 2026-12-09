use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::path::{Path as FsPath, PathBuf};

pub fn routes(directory: &FsPath) -> Result<Router, String> {
    if !directory.join("index.html").is_file() {
        return Err("web_ui must point to a built browser application".into());
    }
    Ok(Router::new()
        .route("/", get(index))
        .route("/assets/{file}", get(asset))
        .with_state(directory.to_owned()))
}

async fn index(State(directory): State<PathBuf>) -> Response {
    serve(directory.join("index.html"), "text/html; charset=utf-8", "no-cache").await
}

async fn asset(State(directory): State<PathBuf>, Path(file): Path<String>) -> Response {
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
    serve(directory.join("assets").join(file), media_type, "public, max-age=31536000, immutable").await
}

async fn serve(path: PathBuf, media_type: &'static str, cache: &'static str) -> Response {
    match tokio::fs::read(path).await {
        Ok(bytes) => ([
            (header::CONTENT_TYPE, media_type),
            (header::CACHE_CONTROL, cache),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' https: blob: data:; media-src 'self' https: blob:; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"),
        ], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
