use crate::settings;
use std::{fs, path::Path};
use url::{Host, Url};

const INVALID: &str = "Enter a hostname or HTTPS address, with an optional port and no path.";
const UNREADABLE: &str = "Couldn’t read saved servers. Check your local settings file.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub origin: String,
    pub pinned: bool,
}

pub fn normalize(input: &str) -> Result<String, &'static str> {
    let input = input.trim();
    if let Ok(ip) = input
        .strip_suffix('/')
        .unwrap_or(input)
        .parse::<std::net::Ipv6Addr>()
    {
        return Ok(format!("https://[{ip}]"));
    }
    let (scheme, authority) = input.split_once("://").unwrap_or(("https", input));
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        || authority.is_empty()
        || authority.contains(['/', '\\', '?', '#', '@', '%'])
        || authority
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
        || authority.ends_with(':')
    {
        return Err(INVALID);
    }
    let url = Url::parse(&format!("{scheme}://{authority}")).map_err(|_| INVALID)?;
    if url.port() == Some(0) {
        return Err(INVALID);
    }
    let loopback = match url.host().ok_or(INVALID)? {
        Host::Domain(name) => {
            if name.len() > 253
                || name.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            {
                return Err(INVALID);
            }
            name == "localhost"
        }
        Host::Ipv4(ip) => {
            if authority.split(':').next() != Some(ip.to_string().as_str()) {
                return Err(INVALID);
            }
            ip.is_loopback()
        }
        Host::Ipv6(ip) => ip.is_loopback(),
    };
    if url.scheme() != "https" && !(cfg!(debug_assertions) && loopback && url.scheme() == "http") {
        return Err(INVALID);
    }
    Ok(url.origin().ascii_serialization())
}

fn override_server(values: [Option<String>; 3]) -> Result<Option<Server>, &'static str> {
    if values.iter().all(Option::is_none) {
        return Ok(None);
    }
    let error = "Check SCREENROOM_API_ENDPOINT and its aliases. Use one valid server address.";
    let origin = normalize(values[0].as_deref().ok_or(error)?).map_err(|_| error)?;
    for alias in values[1..].iter().flatten() {
        if normalize(alias).as_ref().ok() != Some(&origin) {
            return Err(error);
        }
    }
    Ok(Some(Server {
        origin,
        pinned: true,
    }))
}

pub fn launch() -> Result<Option<Server>, &'static str> {
    let pinned = override_server(
        [
            "SCREENROOM_API_ENDPOINT",
            "SCREENROOM_ENDPOINT",
            "SCREENROOM_E2E_API_ENDPOINT",
        ]
        .map(|key| std::env::var_os(key).map(|s| s.into_string().unwrap_or_default())),
    )?;
    if pinned.is_some() {
        return Ok(pinned);
    }
    Ok(Servers::load()?.selected.map(|origin| Server {
        origin,
        pinned: false,
    }))
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Servers {
    pub addresses: Vec<String>,
    pub selected: Option<String>,
}

impl Servers {
    pub fn load() -> Result<Self, &'static str> {
        Self::read(
            &settings::path()
                .map_err(|_| UNREADABLE)?
                .with_added_extension("servers"),
        )
    }

    fn read(path: &Path) -> Result<Self, &'static str> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(UNREADABLE),
        };
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
        if value["version"] != 1 {
            return Err(UNREADABLE);
        }
        let mut servers = Self::default();
        for address in value["addresses"].as_array().ok_or(UNREADABLE)? {
            let origin = normalize(address.as_str().ok_or(UNREADABLE)?).map_err(|_| UNREADABLE)?;
            if !servers.addresses.contains(&origin) {
                servers.addresses.push(origin);
            }
        }
        if !value["selected"].is_null() {
            let origin =
                normalize(value["selected"].as_str().ok_or(UNREADABLE)?).map_err(|_| UNREADABLE)?;
            if !servers.addresses.contains(&origin) {
                return Err(UNREADABLE);
            }
            servers.selected = Some(origin);
        }
        Ok(servers)
    }

    pub fn change(address: &str, remove: bool) -> Result<Option<Server>, &'static str> {
        let path = settings::path()
            .map_err(|_| UNREADABLE)?
            .with_added_extension("servers");
        Self::change_at(&path, address, remove)
    }

    fn change_at(path: &Path, address: &str, remove: bool) -> Result<Option<Server>, &'static str> {
        let origin = normalize(address)?;
        let mut servers = Self::read(path)?;
        if remove {
            servers.addresses.retain(|s| s != &origin);
            if servers.selected.as_ref() == Some(&origin) {
                servers.selected = None;
            }
        } else {
            if !servers.addresses.contains(&origin) {
                servers.addresses.push(origin.clone());
            }
            servers.selected = Some(origin.clone());
        }
        settings::write_json(
            path,
            &serde_json::json!({
                "version": 1, "addresses": servers.addresses, "selected": servers.selected
            }),
        )
        .map_err(|_| "Couldn’t save servers. Check the settings directory and try again.")?;
        Ok((!remove).then_some(Server {
            origin,
            pinned: false,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_origins_without_promoting_insecure_or_ambiguous_input() {
        for (input, origin) in [
            (" Media.Example:443/ ", "https://media.example"),
            ("HTTPS://Media.Example:8443", "https://media.example:8443"),
            ("192.0.2.10:1234", "https://192.0.2.10:1234"),
            ("[::1]:50052/", "https://[::1]:50052"),
            ("2001:db8::1234", "https://[2001:db8::1234]"),
            ("media", "https://media"),
        ] {
            assert_eq!(normalize(input).unwrap(), origin);
        }
        for input in ["http://localhost", "http://127.0.0.1:50052", "http://[::1]"] {
            assert_eq!(normalize(input).is_ok(), cfg!(debug_assertions));
        }
        for input in [
            "",
            "http://media",
            "http://localhost.example",
            "http://127.1",
            "http://2130706433",
            "https://user:pass@media",
            "https://@media",
            "ftp://media",
            "media#",
            "media?",
            "https://media/..",
            "media//",
            "media/path",
            "media\\x",
            "media:",
            "media:0",
            "media:65536",
            "media:-1",
            "media:xyz",
            "my server",
            "media%2eorg",
            "-host",
            "https:///example.org",
            "h\nttps://host",
            "1.2.3.256",
        ] {
            assert!(normalize(input).is_err(), "{input}");
        }
    }

    #[test]
    fn launch_overrides_pin_one_valid_origin_or_block_the_launch() {
        assert_eq!(override_server([None, None, None]).unwrap(), None);
        assert_eq!(
            override_server([Some("MEDIA".into()), Some("https://media/".into()), None]).unwrap(),
            Some(Server {
                origin: "https://media".into(),
                pinned: true
            })
        );
        for inputs in [
            [None, Some("media".into()), None],
            [Some("media".into()), None, Some("other".into())],
            [Some(String::new()), None, None],
        ] {
            assert!(override_server(inputs).is_err());
        }
    }

    #[test]
    fn first_launch_restart_removal_and_invalid_files_never_pick_a_fallback() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("linux-servers-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings-qa.json.servers");
        assert_eq!(Servers::read(&path).unwrap(), Servers::default());
        assert!(Servers::change_at(&path, "http://example.org", false).is_err());
        assert!(!path.exists());
        let unavailable = dir.join("missing").join("servers");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("missing"), "file instead of directory").unwrap();
        assert!(Servers::change_at(&unavailable, "media", false).is_err());
        fs::remove_file(dir.join("missing")).unwrap();
        for address in ["a", "b:8443", "https://A:443/"] {
            Servers::change_at(&path, address, false).unwrap();
        }
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let state = Servers::read(&path).unwrap();
        assert_eq!(state.addresses, ["https://a", "https://b:8443"]);
        assert_eq!(state.selected.as_deref(), Some("https://a"));
        assert_eq!(
            Servers::read(&dir.join("settings.json.servers")).unwrap(),
            Servers::default()
        );
        Servers::change_at(&path, "a", true).unwrap();
        assert_eq!(Servers::read(&path).unwrap().selected, None);
        Servers::change_at(&path, "b:8443", true).unwrap();
        assert_eq!(Servers::read(&path).unwrap(), Servers::default());
        for broken in [
            r#"{"version":1,"addresses":["http://media"],"selected":"http://media"}"#,
            r#"{"version":1,"addresses":["https://a"],"selected":"https://b"}"#,
            r#"{"version":2,"addresses":[]}"#,
            "broken",
        ] {
            fs::write(&path, broken).unwrap();
            assert!(Servers::read(&path).is_err());
            assert!(Servers::change_at(&path, "media", false).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        }
        fs::remove_file(&path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
