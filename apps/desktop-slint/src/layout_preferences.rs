//! Local Slint-only layout preferences; no portal or user credentials.
use std::{fs, io, path::Path};

pub(crate) fn load(path: &Path) -> bool {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| value.get("sidebar_collapsed").and_then(|value| value.as_bool()))
        .unwrap_or(false)
}

pub(crate) fn save(path: &Path, collapsed: bool) -> io::Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = (|| {
        let data = serde_json::to_vec(&serde_json::json!({"sidebar_collapsed": collapsed}))
            .map_err(io::Error::other)?;
        fs::write(&temporary, data)?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_default_and_round_trip() {
        let directory = std::env::temp_dir().join(format!("iptv-slint-layout-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("slint-layout.json");
        let _ = fs::remove_file(&path);
        assert!(!load(&path));
        save(&path, true).unwrap();
        assert!(load(&path));
        save(&path, false).unwrap();
        assert!(!load(&path));
        fs::write(&path, b"invalid").unwrap();
        assert!(!load(&path));
        fs::remove_dir_all(directory).unwrap();
    }
}
