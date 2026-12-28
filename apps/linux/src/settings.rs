use screenroom_client_core::{
    ClientSettings, default_settings, normalize_saved_settings, validate_settings,
};
use std::{fs, io::Write, path::PathBuf};

pub fn path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("SCREENROOM_SETTINGS_PATH") {
        return Ok(path.into());
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or("No configuration directory")?;
    let namespace = std::env::var("SCREENROOM_E2E_SETTINGS_NAMESPACE")
        .or_else(|_| std::env::var("E2E_PROFILE_PREFIX"))
        .unwrap_or_default();
    if !namespace
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    {
        return Err("Invalid local settings namespace".into());
    }
    Ok(base.join("screenroom").join(if namespace.is_empty() {
        "settings.json".into()
    } else {
        format!("settings-{namespace}.json")
    }))
}

fn server_key(origin: &str) -> Result<gtk::glib::GString, String> {
    use gtk::glib::{ChecksumType, compute_checksum_for_string};
    compute_checksum_for_string(ChecksumType::Sha256, origin)
        .ok_or_else(|| "No settings key".into())
}

fn scoped_path(base: PathBuf, origin: &str) -> Result<PathBuf, String> {
    let key = server_key(origin)?;
    let scoped = base.with_added_extension(key.as_str());
    // Keep unscoped legacy settings intact. The first new profile can use the exact override path.
    let sibling = scoped.try_exists().map_err(|e| e.to_string())?;
    let candidate = if sibling { &scoped } else { &base };
    match fs::read(candidate) {
        Ok(bytes) => {
            let data: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            if data["server_key"].as_str() == Some(key.as_str()) {
                Ok(candidate.clone())
            } else if sibling {
                Err("Unexpected settings origin".into())
            } else {
                Ok(scoped)
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(base),
        Err(e) => Err(e.to_string()),
    }
}

pub fn load(origin: &str) -> (ClientSettings, bool) {
    let result = path()
        .and_then(|base| scoped_path(base, origin))
        .and_then(|path| load_at(path, Some(origin)));
    match result {
        Ok(settings) => (settings, false),
        Err(error) => {
            eprintln!("Local settings unavailable; using defaults: {error}");
            (default_settings(), true)
        }
    }
}
fn load_at(path: PathBuf, origin: Option<&str>) -> Result<ClientSettings, String> {
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(default_settings()),
        Err(e) => return Err(e.to_string()),
    };
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if let Some(origin) = origin
        && value["server_key"].as_str() != Some(server_key(origin)?.as_str())
    {
        return Err("Unexpected settings origin".into());
    }
    if value["version"] != 1 {
        return Err("Unsupported settings version".into());
    }
    let settings = serde_json::from_value(value["settings"].clone()).map_err(|e| e.to_string())?;
    normalize_saved_settings(settings).map_err(|e| e.to_string())
}

pub fn save(origin: &str, settings: ClientSettings) -> Result<(), String> {
    save_at(scoped_path(path()?, origin)?, origin, settings)
}
fn settings_directory(path: &std::path::Path) -> Result<&std::path::Path, String> {
    let parent = path.parent().ok_or("Missing settings directory")?;
    Ok(if parent.as_os_str().is_empty() {
        std::path::Path::new(".")
    } else {
        parent
    })
}

fn save_at(path: PathBuf, origin: &str, settings: ClientSettings) -> Result<(), String> {
    let settings = validate_settings(settings).map_err(|e| e.to_string())?;
    let key = server_key(origin)?;
    write_json(
        &path,
        &serde_json::json!({"version":1,"server_key":key.as_str(),"settings":settings}),
    )
}

pub fn write_json(path: &std::path::Path, value: &serde_json::Value) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let parent = settings_directory(path)?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)
        .map_err(|e| e.to_string())?;
    let temp = path.with_added_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(&serde_json::to_vec(value)?)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        fs::File::open(parent)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|e: std::io::Error| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn per_origin_settings_preserve_the_legacy_file_and_isolate_library_ids() {
        let dir = std::env::temp_dir().join(format!("linux-origin-{}", uuid::Uuid::new_v4()));
        let base = dir.join("settings.json");
        let a = "https://example.org";
        let b = "https://example.org:9443";
        let legacy = serde_json::json!({"version":1,"settings":default_settings()});
        write_json(&base, &legacy).unwrap();
        let mut prefs = default_settings();
        prefs.scope.as_mut().unwrap().library_id = "private".into();
        let path_a = scoped_path(base.clone(), a).unwrap();
        save_at(path_a.clone(), a, prefs.clone()).unwrap();
        let path_b = scoped_path(base.clone(), b).unwrap();
        assert_ne!(path_a, path_b);
        assert_eq!(
            load_at(path_b.clone(), Some(b)).unwrap(),
            default_settings()
        );
        save_at(path_b.clone(), b, default_settings()).unwrap();
        assert_eq!(
            load_at(scoped_path(base.clone(), a).unwrap(), Some(a)).unwrap(),
            prefs
        );
        assert_eq!(
            fs::read(&base).unwrap(),
            serde_json::to_vec(&legacy).unwrap()
        );
        fs::copy(&path_a, &path_b).unwrap();
        assert!(scoped_path(base.clone(), b).is_err());
        assert!(load_at(path_a.clone(), Some(b)).is_err());
        fs::remove_file(path_a).unwrap();
        fs::remove_file(path_b).unwrap();
        fs::remove_file(&base).unwrap();
        assert_eq!(scoped_path(base.clone(), a).unwrap(), base);
        save_at(base.clone(), a, prefs).unwrap();
        assert_ne!(scoped_path(base.clone(), b).unwrap(), base);
        fs::remove_file(base).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn filename_only_override_syncs_the_current_directory_after_rename() {
        use std::path::Path;
        assert_eq!(
            settings_directory(Path::new("settings.json")).unwrap(),
            Path::new(".")
        );
        assert_eq!(
            settings_directory(Path::new("profile/settings.json")).unwrap(),
            Path::new("profile")
        );
        assert!(settings_directory(Path::new("/")).is_err());
    }

    #[test]
    fn versioned_atomic_settings_are_private_validated_and_isolated() {
        use std::os::unix::fs::PermissionsExt;
        let directory =
            std::env::temp_dir().join(format!("screenroom-settings-test-{}", std::process::id()));
        let path = directory.join("settings.json");
        let other = directory.join("isolated.json");
        let mut settings = default_settings();
        settings.source = "jellyfin".into();
        settings.scope.as_mut().unwrap().source_id = "source-id".into();
        settings.scope.as_mut().unwrap().library_id = "movies".into();
        settings.types.as_mut().unwrap().movie = false;
        settings.types.as_mut().unwrap().episode = false;
        settings.methods.as_mut().unwrap().title_only = true;
        settings.methods.as_mut().unwrap().text = false;
        settings.methods.as_mut().unwrap().semantic = false;
        save_at(path.clone(), "https://example.org", settings.clone()).unwrap();
        assert_eq!(load_at(path.clone(), None).unwrap(), settings);
        let mut legacy = serde_json::to_value(&settings).unwrap();
        legacy["source"] = "tmdb".into();
        legacy["subtitle_preference"] = "transcription".into();
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"version":1,"settings":legacy})).unwrap(),
        )
        .unwrap();
        let mut expected = settings.clone();
        expected.source = "all".into();
        assert_eq!(load_at(path.clone(), None).unwrap(), expected);
        legacy
            .as_object_mut()
            .unwrap()
            .remove("subtitle_preference");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"version":1,"settings":legacy})).unwrap(),
        )
        .unwrap();
        assert_eq!(load_at(path.clone(), None).unwrap(), expected);
        assert_eq!(load_at(other, None).unwrap(), default_settings());
        assert_eq!(
            fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::write(&path, r#"{"version":2,"settings":{}}"#).unwrap();
        assert!(load_at(path.clone(), None).is_err());
        settings.source = "invalid".into();
        assert!(save_at(path.clone(), "https://example.org", settings.clone()).is_err());
        settings.source = "tmdb".into();
        assert!(save_at(path.clone(), "https://example.org", settings).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
