//! Bounded disk cache for explicitly selected HTTP(S) artwork. No portal credentials are sent.
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::sync::Mutex;

const MAX_IMAGE: usize = 8 * 1024 * 1024;
const DOWNLOAD_LANES: usize = 16;
#[derive(Clone)]
pub struct ArtworkCache {
    root: PathBuf,
    client: reqwest::Client,
    downloads: Arc<[Mutex<()>; DOWNLOAD_LANES]>,
    commit: Arc<Mutex<()>>,
    budget: u64,
}
impl ArtworkCache {
    pub fn new(root: impl AsRef<Path>, budget: u64) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Artwork client unavailable")?;
        Ok(Self::with_client(root, budget, client))
    }

    pub fn with_client(root: impl AsRef<Path>, budget: u64, client: reqwest::Client) -> Self {
        Self {
            root: root.as_ref().to_owned(),
            client,
            downloads: Arc::new(std::array::from_fn(|_| Mutex::new(()))),
            commit: Arc::new(Mutex::new(())),
            budget,
        }
    }
    pub async fn get(&self, url: &str) -> Result<PathBuf, String> {
        let parsed = reqwest::Url::parse(url).map_err(|_| "Invalid artwork URL")?;
        if !matches!(parsed.scheme(), "http" | "https")
            || !parsed.username().is_empty()
            || parsed.password().is_some()
        {
            return Err("Unsupported artwork URL".into());
        }
        let hash = Sha256::digest(url.as_bytes());
        let key = format!("{hash:x}");
        let path = self.root.join(&key);
        let missing = self.root.join(format!("{key}.missing"));
        let fresh = |p: &Path, ttl: Duration| {
            std::fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| age < ttl)
        };
        // A cached poster must not queue behind an unrelated provider download.
        if fresh(&path, Duration::from_secs(7 * 86400)) {
            return Ok(path);
        }
        let _download = self.downloads[hash[0] as usize % DOWNLOAD_LANES]
            .lock()
            .await;
        std::fs::create_dir_all(&self.root).map_err(|_| "Artwork directory unavailable")?;
        // A concurrent request may have filled this entry while we waited.
        if fresh(&path, Duration::from_secs(7 * 86400)) {
            return Ok(path);
        }
        if fresh(&missing, Duration::from_secs(3600)) {
            return Err("Artwork unavailable (cached)".into());
        }
        let mut response = self
            .client
            .get(parsed)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|_| "Artwork request failed")?;
        if !response.status().is_success() {
            if response.status().as_u16() == 404 || response.status().as_u16() == 410 {
                let _ = std::fs::write(&missing, []);
            }
            return Err("Artwork unavailable".into());
        }
        let mime = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if ![
            "image/jpeg",
            "image/png",
            "image/webp",
            "image/gif",
            "image/svg+xml",
            "image/avif",
        ]
        .iter()
        .any(|m| mime.split(';').next() == Some(*m))
        {
            return Err("Unsupported artwork format".into());
        }
        let cap = MAX_IMAGE.min(self.budget.min(usize::MAX as u64) as usize);
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Artwork transfer failed")?
        {
            if bytes.len().saturating_add(chunk.len()) > cap {
                return Err("Artwork exceeds cache limit".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return Err("Empty artwork".into());
        }
        let _commit = self.commit.lock().await;
        let tmp = self.root.join(format!("{key}.{}.tmp", std::process::id()));
        let written = std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &path));
        if written.is_err() {
            let _ = std::fs::remove_file(tmp);
            return Err("Artwork commit failed".into());
        }
        let _ = std::fs::remove_file(missing);
        self.trim(&path);
        Ok(path)
    }
    fn trim(&self, keep: &Path) {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return;
        };
        let mut files: Vec<_> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name();
                let name = name.to_str()?;
                if name.len() != 64 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let m = e.metadata().ok()?;
                if !m.is_file() {
                    return None;
                }
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        let mut total = files.iter().map(|f| f.1).sum::<u64>();
        files.sort_by_key(|f| f.0);
        for (_, size, path) in files {
            if total <= self.budget {
                break;
            }
            if path != keep && std::fs::remove_file(path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }
}
/// Resolve relative artwork against the configured portal endpoint, not the media URL.
pub fn resolve_artwork_url(base: &str, value: &str) -> Option<String> {
    let url = reqwest::Url::parse(value)
        .or_else(|_| reqwest::Url::parse(base).and_then(|base| base.join(value)))
        .ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url.to_string())
}
pub fn artwork_url(raw: &serde_json::Value) -> Option<String> {
    [
        "screenshot_uri",
        "logo",
        "poster",
        "cover",
        "image",
        "screenshot",
        "logo_url",
    ]
    .iter()
    .filter_map(|k| raw[*k].as_str())
    .find(|s| !s.trim().is_empty())
    .map(str::to_owned)
}
#[cfg(test)]
mod tests {
    #[test]
    fn extracts_artwork() {
        assert_eq!(
            super::artwork_url(&serde_json::json!({"logo":"https://example.invalid/logo.png"}))
                .as_deref(),
            Some("https://example.invalid/logo.png")
        );
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn relative_urls_and_invalid_schemes() {
        assert_eq!(
            resolve_artwork_url(
                "https://example.invalid/stalker_portal/server/load.php",
                "/images/logo.png"
            )
            .as_deref(),
            Some("https://example.invalid/images/logo.png")
        );
        assert!(resolve_artwork_url("https://example.invalid/", "file:///tmp/logo.png").is_none());
        assert!(resolve_artwork_url(
            "https://example.invalid/",
            "http://user:secret@example.invalid/logo.png"
        )
        .is_none());
    }
    #[tokio::test]
    async fn cache_hit_does_not_require_network() {
        let root = std::env::temp_dir().join(format!(
            "media-hub-artwork-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let url = "https://example.invalid/logo.png";
        let hash = Sha256::digest(url.as_bytes());
        let expected = root.join(format!("{hash:x}"));
        std::fs::write(&expected, b"cached").unwrap();
        let cache = ArtworkCache::new(&root, 1024).unwrap();
        let _download = cache.downloads[hash[0] as usize % DOWNLOAD_LANES]
            .lock()
            .await;
        let hit = tokio::time::timeout(Duration::from_secs(1), cache.get(url)).await;
        assert_eq!(
            hit.expect("cache hit queued behind a download").unwrap(),
            expected
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
