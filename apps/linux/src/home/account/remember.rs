use super::*;
use crate::settings;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use uuid::Uuid;

const UNAVAILABLE: &str =
    "This login won’t be remembered. Check your desktop keyring and local settings.";
const UNCLEARED: &str = "Couldn’t remove the saved login. Unlock your keyring and check local settings before sharing this device.";

struct Slot {
    origin: String,
    key: Uuid,
    encrypted: Option<String>,
}

impl Slot {
    fn helper(&self, operation: &str, input: Option<&[u8]>) -> Result<Vec<u8>, ()> {
        let mut command = Command::new("/usr/bin/secret-tool");
        command.arg(operation);
        if input.is_some() {
            command.arg("--label=Screenroom login");
        }
        command.args([
            "application",
            "tv.screenroom",
            "origin",
            &self.origin,
            "slot",
            &self.key.to_string(),
        ]);
        run(command, input.unwrap_or_default())
    }

    fn credential_name(&self) -> String {
        let digest =
            gtk::glib::compute_checksum_for_string(gtk::glib::ChecksumType::Sha256, &self.origin)
                .unwrap();
        format!("screenroom-{digest}-{}", self.key)
    }

    fn systemd_command(&self, operation: &str) -> Command {
        let mut command = Command::new("/usr/bin/systemd-creds");
        command.arg("--user");
        if operation == "encrypt" {
            command.arg("--with-key=host");
        }
        command.args([
            "--no-ask-password",
            &format!("--name={}", self.credential_name()),
            operation,
            "-",
            "-",
        ]);
        command
    }

    fn store(
        &mut self,
        input: &[u8],
        encrypt: impl FnOnce(&Slot, &[u8]) -> Result<Vec<u8>, ()>,
        keyring: impl FnOnce(&Slot, &[u8]) -> Result<(), ()>,
    ) -> Result<(), ()> {
        if input.len() > 2048 {
            return Err(());
        }
        if let Ok(output) = encrypt(self, input)
            && !output.is_empty()
            && output.len() <= 4096
        {
            self.encrypted = Some(String::from_utf8(output).map_err(|_| ())?);
            return Ok(());
        }
        keyring(self, input)
    }

    fn lookup(&self) -> Result<Vec<u8>, ()> {
        match &self.encrypted {
            Some(data) => run(self.systemd_command("decrypt"), data.as_bytes()),
            None => self.helper("lookup", None),
        }
    }

    fn clear(&self) -> bool {
        self.encrypted.is_some() || self.helper("clear", None).is_ok()
    }

    fn record(&self) -> Value {
        json!({"origin":self.origin,"slot":self.key.to_string(),"encrypted":self.encrypted})
    }

    fn decode(&self, server: Server, bytes: &[u8]) -> Option<Identity> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        if server.pinned || server.origin != self.origin || value["origin"] != server.origin {
            return None;
        }
        Some(Identity {
            server,
            id: value["id"].as_str()?.into(),
            token: value["token"].as_str()?.into(),
        })
    }
}

fn run(mut command: Command, input: &[u8]) -> Result<Vec<u8>, ()> {
    if input.len() > 4096 {
        return Err(());
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ())?;
    let start = Instant::now();
    let mut pipe = child.stdin.take().unwrap();
    let written = pipe.write_all(input).is_ok();
    drop(pipe);
    while written && start.elapsed() < Duration::from_secs(10) {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Ok(Some(status)) if status.success() => {
                return child
                    .wait_with_output()
                    .map(|out| out.stdout)
                    .map_err(|_| ());
            }
            _ => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(())
}

fn path() -> Result<PathBuf, ()> {
    let root = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .ok_or(())?;
    Ok(root.join("screenroom/login.json"))
}

fn write_slot(path: &std::path::Path, slot: &Slot) -> Result<(), &'static str> {
    publish(path, slot, settings::write_json, |path| {
        fs::remove_file(path)
    })
}

fn publish(
    path: &std::path::Path,
    slot: &Slot,
    write: impl FnOnce(&std::path::Path, &Value) -> Result<(), String>,
    remove: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
) -> Result<(), &'static str> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = path.parent().ok_or(UNAVAILABLE)?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|_| UNAVAILABLE)?;
    let meta = fs::symlink_metadata(dir).map_err(|_| UNAVAILABLE)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err(UNAVAILABLE);
    }
    let directory = fs::File::open(dir).map_err(|_| UNAVAILABLE)?;
    directory.try_lock().map_err(|_| UNAVAILABLE)?;
    if write(path, &slot.record()).is_ok() {
        return Ok(());
    }
    // Directory sync can fail after the rename. Roll back only this publication.
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(UNAVAILABLE),
        Err(_) => return Err(UNCLEARED),
    };
    let current = parse(&data).map_err(|_| UNCLEARED)?;
    if current.key == slot.key && current.origin == slot.origin {
        remove(path)
            .and_then(|_| directory.sync_all())
            .map_err(|_| UNCLEARED)?;
    }
    Err(UNAVAILABLE)
}

fn slot() -> Result<Option<Slot>, ()> {
    let data = match fs::read(path()?) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    parse(&data).map(Some)
}

fn parse(data: &[u8]) -> Result<Slot, ()> {
    let value: Value = serde_json::from_slice(data).map_err(|_| ())?;
    let origin = value["origin"].as_str().ok_or(())?;
    if servers::normalize(origin).as_deref() != Ok(origin) {
        return Err(());
    }
    let encrypted = match value.get("encrypted") {
        Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        _ => return Err(()),
    };
    Ok(Slot {
        origin: origin.into(),
        key: value["slot"].as_str().ok_or(())?.parse().map_err(|_| ())?,
        encrypted,
    })
}

fn enabled(host: &Login) -> bool {
    host.server.as_ref().is_some_and(|s| !s.pinned)
        && host.measurement.borrow().is_none()
        && [
            "SCREENROOM_SETTINGS_PATH",
            "SCREENROOM_E2E_SETTINGS_NAMESPACE",
            "E2E_PROFILE_PREFIX",
        ]
        .iter()
        .all(|k| std::env::var_os(k).is_none())
}

pub(super) fn restore(host: &Login, launch: bool) {
    if !enabled(host) {
        return sign_in(host, signin("status"));
    }
    host.generation.set(host.generation.get().wrapping_add(1));
    let slot = match slot() {
        Ok(None) => return sign_in(host, signin("status")),
        Ok(Some(slot)) => slot,
        Err(()) if !launch => return forget(host, None, false),
        Err(()) => return trouble(host, None),
    };
    let server = host.server.clone().unwrap();
    if !launch || slot.origin != server.origin {
        return forget(host, None, false);
    }
    screen(host, "Checking saved login").append(&dots::Activity::new());
    let weak = host.weak();
    let task = backend::runtime().spawn_blocking(move || {
        let bytes = slot.lookup()?;
        Ok::<_, ()>(slot.decode(server, &bytes))
    });
    glib::spawn_future_local(async move {
        let result = task.await;
        let Some(host) = weak() else { return };
        match result {
            Ok(Ok(Some(id))) => validate(&host, id, true),
            Ok(Ok(None)) => forget(&host, None, false),
            _ => trouble(&host, None),
        }
    });
}

pub(super) fn trouble(host: &Login, id: Option<Identity>) {
    let body = screen(host, "Couldn’t check the saved login");
    body.append(&label(&host.server.as_ref().unwrap().origin, "muted"));
    body.append(&label(
        "Check your connection and unlock your desktop keyring, then retry.",
        "warning",
    ));
    let retry = gtk::Button::with_label("Retry");
    let weak = host.weak();
    retry.connect_clicked(move |_| {
        if let Some(host) = weak() {
            restore(&host, true)
        }
    });
    body.append(&retry);
    let logout = gtk::Button::with_label("Sign out and choose server");
    let weak = host.weak();
    logout.connect_clicked(move |_| {
        if let Some(host) = weak() {
            forget(&host, id.clone(), true)
        }
    });
    body.append(&logout);
}

pub(super) fn save(host: &Login, id: Identity, view: AccountView) {
    if !enabled(host) {
        return mount(host, id, view, None);
    }
    let mut slot = Slot {
        origin: id.server.origin.clone(),
        key: Uuid::new_v4(),
        encrypted: None,
    };
    let bytes = json!({"origin":slot.origin,"id":id.id,"token":id.token}).to_string();
    let task = backend::runtime().spawn_blocking(move || {
        slot.store(
            bytes.as_bytes(),
            |slot, input| run(slot.systemd_command("encrypt"), input),
            |slot, input| slot.helper("store", Some(input)).map(|_| ()),
        )
        .map(|_| slot)
    });
    let weak = host.weak();
    glib::spawn_future_local(async move {
        let stored = task.await.ok().and_then(Result::ok);
        let mut notice = match &stored {
            Some(slot) if weak().is_some() => path()
                .map_err(|_| UNAVAILABLE)
                .and_then(|path| write_slot(&path, slot))
                .err(),
            _ => Some(UNAVAILABLE),
        };
        if let Some(slot) = stored
            && notice.is_some()
            && !backend::runtime()
                .spawn_blocking(move || slot.clear())
                .await
                .unwrap_or(false)
        {
            notice = Some(UNCLEARED);
        }
        if let Some(host) = weak() {
            mount(&host, id, view, notice)
        }
    });
}

pub(super) fn forget(host: &Login, logout: Option<Identity>, switch: bool) {
    host.generation.set(host.generation.get().wrapping_add(1));
    screen(host, "Signing out").append(&dots::Activity::new());
    let weak = host.weak();
    // Remove the pointer before any asynchronous work, even if the keyring is locked.
    let saved = if enabled(host) { slot() } else { Ok(None) };
    let removed = matches!(saved, Ok(None)) || path().is_ok_and(|p| fs::remove_file(p).is_ok());
    let clear = backend::runtime().spawn_blocking(move || match saved {
        Ok(Some(slot)) => slot.clear(),
        Err(_) => false,
        _ => true,
    });
    let expired = logout.is_none() && !switch;
    let revoke = backend::runtime().spawn(async move {
        let Some(id) = logout else { return false };
        let Ok(client) = id.client(false) else {
            return false;
        };
        client.sign_in(signin("logout")).await.is_ok()
    });
    glib::spawn_future_local(async move {
        let cleared = clear.await.unwrap_or(false);
        let revoked = revoke.await.unwrap_or(false);
        let Some(host) = weak() else { return };
        if !removed {
            let body = screen(&host, "Sign-out incomplete");
            body.append(&label(UNCLEARED, "warning"));
            let retry = gtk::Button::with_label("Retry removal");
            let weak = host.weak();
            retry.connect_clicked(move |_| {
                if let Some(host) = weak() {
                    forget(&host, None, switch)
                }
            });
            body.append(&retry);
            return;
        }
        let notice = if !cleared {
            Some(UNCLEARED)
        } else if expired {
            Some("Your session ended. Sign in again.")
        } else if !revoked {
            Some("Signed out here. The server couldn’t confirm revocation.")
        } else {
            None
        };
        if switch {
            host.server_page(notice)
        } else if let Some(message) = notice {
            retry(&host, message)
        } else {
            sign_in(&host, signin("status"))
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn fixture() -> Slot {
        Slot {
            origin: "https://media.example".into(),
            key: Uuid::new_v4(),
            encrypted: None,
        }
    }

    #[test]
    fn failed_directory_sync_removes_only_the_new_slot_and_warns_if_cleanup_fails() {
        let mut slot = fixture();
        slot.encrypted = Some("ciphertext".into());
        let dir = std::env::temp_dir().join(slot.key.to_string());
        let path = dir.join("login.json");
        let fail_after_rename = |path: &std::path::Path, record: &Value| {
            settings::write_json(path, record)?;
            Err("directory sync".into())
        };
        assert_eq!(
            publish(&path, &slot, fail_after_rename, |p| fs::remove_file(p)),
            Err(UNAVAILABLE)
        );
        assert!(!path.exists());
        assert_eq!(
            publish(&path, &slot, fail_after_rename, |_| Err(
                std::io::ErrorKind::PermissionDenied.into()
            )),
            Err(UNCLEARED)
        );
        assert_eq!(parse(&fs::read(&path).unwrap()).unwrap().key, slot.key);
        let replacement = fixture();
        assert_eq!(
            publish(
                &path,
                &slot,
                |p, _| fail_after_rename(p, &replacement.record()),
                |_| panic!("replacement removed")
            ),
            Err(UNAVAILABLE)
        );
        assert_eq!(
            parse(&fs::read(&path).unwrap()).unwrap().key,
            replacement.key
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn systemd_selects_the_host_key_only_for_encryption() {
        let slot = fixture();
        for operation in ["encrypt", "decrypt"] {
            let command = slot.systemd_command(operation);
            let name = format!("--name={}", slot.credential_name());
            let mut expected = vec!["--user"];
            if operation == "encrypt" {
                expected.push("--with-key=host");
            }
            expected.extend(["--no-ask-password", &name, operation, "-", "-"]);
            assert!(command.get_args().eq(expected));
        }
    }

    #[test]
    fn encrypted_record_is_private_and_bound_to_one_server() {
        let mut slot = fixture();
        let bytes = br#"{"origin":"https://media.example","id":"user","token":"fake-token"}"#;
        slot.store(
            bytes,
            |_, _| Ok(b"ciphertext".to_vec()),
            |_, _| panic!("unexpected keyring access"),
        )
        .unwrap();
        let dir = std::env::temp_dir().join(slot.key.to_string());
        let path = dir.join("login.json");
        write_slot(&path, &slot).unwrap();
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("fake-token") && !text.contains("user"));
        let saved = parse(text.as_bytes()).unwrap();
        assert_eq!(saved.encrypted.as_deref(), Some("ciphertext"));
        let mut server = Server {
            origin: slot.origin.clone(),
            pinned: false,
        };
        assert!(
            saved
                .decode(server.clone(), bytes)
                .is_some_and(|id| id.token == "fake-token")
        );
        server.pinned = true;
        assert!(saved.decode(server.clone(), bytes).is_none());
        server.pinned = false;
        server.origin = "https://other.example".into();
        assert!(saved.decode(server.clone(), bytes).is_none());
        slot.origin = server.origin.clone();
        assert_ne!(saved.credential_name(), slot.credential_name());
        assert!(slot.decode(server, bytes).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_encryption_uses_one_keyring_entry_or_fails_closed() {
        let mut slot = fixture();
        let mut fake = None;
        slot.store(
            b"secret",
            |_, _| Err(()),
            |s, input| {
                fake = Some((s.key, input.to_vec()));
                Ok(())
            },
        )
        .unwrap();
        let record = slot.record().to_string();
        assert!(!record.contains("secret"));
        let saved = parse(record.as_bytes()).unwrap();
        assert!(saved.encrypted.is_none());
        assert!(fake.is_some_and(|(key, input)| key == saved.key && input == b"secret"));
        assert!(
            fixture()
                .store(b"secret", |_, _| Err(()), |_, _| Err(()))
                .is_err()
        );
        assert!(parse(b"{}").is_err());
    }
}
