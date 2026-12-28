use super::*;
use crate::{
    backend,
    servers::{self, Server, Servers},
};
mod chooser;
mod remember;
use gtk::glib;
use screenroom_client_core::{
    AccountAction, AccountMember, AccountView, Client, ClientError, PlaybackDefaults, SignInAction,
    SignInResult,
};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Identity {
    server: Server,
    id: String,
    token: String,
}

impl Identity {
    fn from_result(result: SignInResult, server: Server) -> Option<Self> {
        if result.token.is_empty() || result.user_id.is_empty() {
            return None;
        }
        Some(Self {
            server,
            id: result.user_id,
            token: result.token,
        })
    }
    fn client(&self, catalog: bool) -> Result<Arc<Client>, ClientError> {
        let base = backend::client(&self.server, catalog)?;
        base.with_session(self.id.clone(), self.token.clone())
    }
}

pub(crate) struct Session {
    host: glib::WeakRef<gtk::Box>,
    identity: Identity,
    pub(super) view: RefCell<AccountView>,
    pub(super) busy: Cell<bool>,
    pub(super) revision: Cell<u64>,
    pub(super) tasks: RefCell<Vec<tokio::task::AbortHandle>>,
    pub(super) pulse: RefCell<Option<tokio::task::AbortHandle>>,
    pub(super) foreground: Cell<u64>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(task) = self.pulse.take() {
            task.abort();
        }
        for task in self.tasks.take() {
            task.abort();
        }
    }
}
impl Session {
    pub(super) fn origin(&self) -> &str {
        &self.identity.server.origin
    }
    pub(super) fn track<T>(&self, task: &tokio::task::JoinHandle<T>) {
        let mut tasks = self.tasks.borrow_mut();
        tasks.retain(|task| !task.is_finished());
        tasks.push(task.abort_handle());
    }
    pub(crate) fn client(&self, catalog: bool) -> Result<Arc<Client>, ClientError> {
        self.identity.client(catalog)
    }
    pub(super) fn autoplay(&self) -> bool {
        self.view
            .borrow()
            .effective
            .as_ref()
            .is_none_or(|p| p.autoplay != "off")
    }
}

pub fn start() -> gtk::Box {
    let host = column(0);
    host.set_hexpand(true);
    host.set_vexpand(true);
    Login::app(&host, None).start();
    host
}

fn signin(op: &str) -> SignInAction {
    SignInAction {
        operation: op.into(),
        name: "Screenroom Linux".into(),
        ..Default::default()
    }
}
fn action(op: &str, target: &str) -> AccountAction {
    AccountAction {
        operation: op.into(),
        target: target.into(),
        ..Default::default()
    }
}
fn assignment(target: &str, source: &str, profile: &str) -> AccountAction {
    AccountAction {
        value: source.into(),
        profile_id: profile.into(),
        ..action("profile", target)
    }
}
fn identity_changed(old: &AccountView, view: &AccountView) -> bool {
    view.profile_revision != old.profile_revision
        || view.shared_history != old.shared_history
        || view.shared_user_id != old.shared_user_id
        || view
            .me
            .as_ref()
            .map(|m| (&m.household_id, m.admin, m.manager))
            != old
                .me
                .as_ref()
                .map(|m| (&m.household_id, m.admin, m.manager))
}
type Measurement = tokio::sync::oneshot::Sender<Arc<Client>>;
#[derive(Clone)]
struct Login {
    server: Option<Server>,
    generation: Rc<Cell<u64>>,
    widget: gtk::Box,
    measurement: Rc<RefCell<Option<Measurement>>>,
}
impl std::ops::Deref for Login {
    type Target = gtk::Box;
    fn deref(&self) -> &Self::Target {
        &self.widget
    }
}
impl Login {
    fn app(host: &gtk::Box, server: Option<Server>) -> Self {
        Self {
            server,
            generation: Default::default(),
            widget: host.clone(),
            measurement: Default::default(),
        }
    }
    fn weak(&self) -> impl Fn() -> Option<Self> + use<> {
        let weak = self.widget.downgrade();
        let measurement = self.measurement.clone();
        let server = self.server.clone();
        let generation = self.generation.clone();
        let current = generation.get();
        move || {
            if generation.get() != current {
                return None;
            }
            Some(Self {
                server: server.clone(),
                generation: generation.clone(),
                widget: weak.upgrade()?,
                measurement: measurement.clone(),
            })
        }
    }
}
pub(crate) async fn measurement(window: &adw::ApplicationWindow) -> Result<Arc<Client>, String> {
    let host = Login::app(&column(0), None);
    let (tx, rx) = tokio::sync::oneshot::channel();
    host.measurement.replace(Some(tx));
    let sender = host.measurement.clone();
    let generation = host.generation.clone();
    window.connect_close_request(move |_| {
        generation.set(generation.get().wrapping_add(1));
        sender.take();
        glib::Propagation::Proceed
    });
    window.set_content(Some(&host.widget));
    host.start();
    rx.await.map_err(|_| "Sign-in cancelled.".into())
}
fn screen(host: &gtk::Box, title: &str) -> gtk::Box {
    clear(host);
    let body = column(14);
    body.set_margin_top(32);
    body.set_margin_bottom(32);
    body.set_margin_start(24);
    body.set_margin_end(24);
    body.append(&brand());
    body.append(&label(title, "heading"));
    let clamp = adw::Clamp::builder().maximum_size(520).child(&body).build();
    clamp.set_valign(gtk::Align::Center);
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&clamp)
        .build();
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|controller, key, _, _| {
        use gtk::{gdk::Key, glib::Propagation};
        let Some(page) = controller.widget() else {
            return Propagation::Proceed;
        };
        if matches!(key, Key::Up | Key::Down) {
            page.child_focus(if key == Key::Up {
                gtk::DirectionType::TabBackward
            } else {
                gtk::DirectionType::TabForward
            });
            return Propagation::Stop;
        }
        if navigation::select(key)
            && let Some(focus) = page.root().and_then(|r| r.focus())
        {
            if let Some(menu) = focus.downcast_ref::<gtk::MenuButton>() {
                menu.popup();
                return Propagation::Stop;
            }
            if focus.is::<gtk::Button>() {
                focus.activate();
                return Propagation::Stop;
            }
        }
        Propagation::Proceed
    });
    scroll.add_controller(keys);
    scroll.add_css_class("screenroom");
    host.append(&scroll);
    body
}
fn prompt(host: &Login, body: &gtk::Box, title: &str, build: impl Fn() -> SignInAction + 'static) {
    let button = gtk::Button::with_label(title);
    let weak = host.weak();
    button.connect_clicked(move |_| {
        if let Some(host) = weak() {
            sign_in(&host, build());
        }
    });
    body.append(&button);
}
fn retry(host: &Login, message: &str) {
    let body = screen(host, "Sign in");
    host.server_action(&body);
    body.append(&label(message, "warning"));
    prompt(host, &body, "Return to sign in", || signin("status"));
}
fn pairing_url(address: &str, code: &str) -> Option<String> {
    let mut url = url::Url::parse(address).ok()?;
    let loopback = match url.host()? {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    };
    if !(url.scheme() == "https" || url.scheme() == "http" && loopback)
        || address != format!("{}/signin", url.origin().ascii_serialization())
        || code.len() != 9
        || !code.bytes().enumerate().all(|(i, c)| {
            if i == 4 {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
    {
        return None;
    }
    url.set_fragment(Some(&format!("pair={code}")));
    Some(url.into())
}

#[test]
fn pairing_includes_only_the_human_code_in_the_fragment() {
    for address in [
        "https://screenroom.example/signin",
        "http://localhost:8000/signin",
        "http://127.0.0.1/signin",
        "http://[::1]/signin",
    ] {
        let payload = pairing_url(address, "1AB2-C3D4").unwrap();
        assert_eq!(payload, format!("{address}#pair=1AB2-C3D4"));
        assert!(qrcodegen::QrCode::encode_text(&payload, qrcodegen::QrCodeEcc::Medium).is_ok());
    }
}

#[test]
fn pairing_rejects_insecure_or_ambiguous_links_and_non_codes() {
    for address in [
        "http://screenroom.example/signin",
        "http://localhost.example/signin",
        "https://user:pass@example.org/signin",
        "https://example.org/signin?token=secret",
        "https://example.org/signin#other",
        "https://example.org/other/../signin",
        "https://example.org/signin/",
        "https://example.org/",
        "/signin",
    ] {
        assert!(pairing_url(address, "ABCD-1234").is_none());
    }
    for code in ["", "ABCD1234", "AAAA-FFFF&x=1", "0000-000Z", "1234-123\n"] {
        assert!(pairing_url("https://example.org/signin", code).is_none());
    }
}

fn pairing_deadline(start: Instant, expires_in: u32) -> Instant {
    start + Duration::from_secs(expires_in.min(300).into())
}

async fn poll_before<T>(deadline: Instant, work: impl Future<Output = T>) -> Option<T> {
    if Instant::now() >= deadline {
        return None;
    }
    let result = tokio::time::timeout_at(deadline.into(), work).await.ok()?;
    (Instant::now() < deadline).then_some(result)
}

#[tokio::test]
async fn pairing_honors_shorter_expiry_and_caps_the_poll_window_at_five_minutes() {
    let start = Instant::now();
    assert_eq!(
        pairing_deadline(start, u32::MAX),
        start + Duration::from_secs(300)
    );
    assert_eq!(pairing_deadline(start, 2), start + Duration::from_secs(2));
    assert_eq!(
        poll_before(pairing_deadline(start, 0), async {
            panic!("expired poll dispatched")
        })
        .await,
        None::<()>
    );
    assert_eq!(
        poll_before(pairing_deadline(start, 300), async { "token" }).await,
        Some("token")
    );
}

#[tokio::test]
async fn pairing_drops_in_flight_work_and_rejects_a_late_ready_reply() {
    let deadline = Instant::now() + Duration::from_millis(5);
    assert_eq!(
        poll_before(deadline, std::future::pending::<()>()).await,
        None
    );
    // Tokio may return a ready result even if the deadline passes inside a poll.
    let deadline = Instant::now() + Duration::from_millis(5);
    let reply = poll_before(deadline, async {
        std::thread::sleep(Duration::from_millis(10));
        "late token"
    })
    .await;
    assert_eq!(reply, None);
}

fn sign_in(host: &Login, request: SignInAction) {
    let Some(server) = host.server.clone() else {
        return;
    };
    host.generation.set(host.generation.get().wrapping_add(1));
    let op = request.operation.clone();
    let selected = (op == "select").then(|| request.code.clone());
    let body = screen(host, "Sign in");
    body.append(&dots::Loading::new(dots::Shape::Profile));
    let weak = host.weak();
    let started = Instant::now();
    let task = backend::runtime()
        .spawn(async move { backend::client(&server, false)?.sign_in(request).await });
    glib::spawn_future_local(async move {
        let result = task.await.unwrap_or(Err(ClientError::Cancelled));
        let Some(host) = weak() else { return };
        let Ok(answer) = result else {
            retry(&host, "Sign-in failed. Check your connection or code.");
            return;
        };
        match op.as_str() {
            "status" if answer.mode == "local" => {
                let body = screen(&host, "Who’s watching?");
                host.server_action(&body);
                for user in answer.users {
                    prompt(&host, &body, &user.display_name, move || SignInAction {
                        code: user.id.clone(),
                        ..signin("select")
                    });
                }
                prompt(&host, &body, "Get device code", || signin("pair"));
                body.append(&label(
                    if answer.needs_admin {
                        "Create the first administrator"
                    } else {
                        "Join with an invitation"
                    },
                    "row-heading",
                ));
                let name = field(&body, "Display name", "");
                let code = field(
                    &body,
                    if answer.needs_admin {
                        "Administrator claim code"
                    } else {
                        "Invitation code"
                    },
                    "",
                );
                code.set_visibility(false);
                prompt(&host, &body, "Create account", move || SignInAction {
                    name: name.text().trim().into(),
                    code: code.text().trim().into(),
                    ..signin("register")
                });
            }
            "status" if matches!(answer.mode.as_str(), "passkey" | "oidc") => {
                let body = screen(&host, "Sign in with a browser");
                host.server_action(&body);
                if answer.needs_admin {
                    body.append(&label("Set up the first administrator in your browser before approving this device.","muted"));
                }
                prompt(&host, &body, "Get device code", || signin("pair"));
            }
            "pair"
                if !answer.transaction.is_empty()
                    && !answer.code.is_empty()
                    && !answer.url.is_empty() =>
            {
                let deadline = pairing_deadline(started, answer.expires_in);
                if Instant::now() >= deadline {
                    retry(&host, "The code expired.");
                    return;
                }
                let body = screen(&host, "Approve this device");
                if let Some(qr) =
                    pairing_url(&answer.url, &answer.code).and_then(|url| qr_picture(&url, 240))
                {
                    body.append(&qr);
                    body.append(&label(
                        "Scan to review this code, or use the address below.",
                        "muted",
                    ));
                }
                for value in [&answer.url, &answer.code] {
                    let text = label(value, "row-heading");
                    text.set_selectable(true);
                    body.append(&text);
                }
                body.append(&label(
                    "Sign in and confirm the code. For manual entry, open Settings in your browser.",
                    "muted",
                ));
                prompt(&host, &body, "Cancel", || signin("status"));
                let guard = body.downgrade();
                let Some(server) = host.server.clone() else {
                    return;
                };
                drop(body);
                drop(host);
                while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
                    let interval = Duration::from_secs(3);
                    glib::timeout_future(remaining.min(interval)).await;
                    if remaining <= interval || Instant::now() >= deadline {
                        break;
                    }
                    if guard.upgrade().is_none() || weak().is_none() {
                        return;
                    }
                    let transaction = answer.transaction.clone();
                    let server = server.clone();
                    let task = backend::runtime().spawn(poll_before(deadline, async move {
                        backend::client(&server, false)?
                            .sign_in(SignInAction {
                                transaction,
                                ..signin("poll")
                            })
                            .await
                    }));
                    let result = task.await;
                    let Some(host) = weak().filter(|_| guard.upgrade().is_some()) else {
                        return;
                    };
                    if Instant::now() >= deadline {
                        break;
                    }
                    match result {
                        Ok(None) => break,
                        Ok(Some(Ok(reply))) if reply.token.is_empty() => continue,
                        Ok(Some(Ok(reply))) => enter(&host, reply),
                        _ => retry(&host, "The code expired or approval failed."),
                    }
                    return;
                }
                if let Some(host) = weak().filter(|_| guard.upgrade().is_some()) {
                    retry(&host, "The code expired.");
                }
            }
            "select" if selected.as_ref() != Some(&answer.user_id) => {
                retry(
                    &host,
                    "The server returned a different account. Sign in again.",
                );
            }
            "register" | "select" => enter(&host, answer),
            _ => retry(
                &host,
                "This server returned an unsupported sign-in response.",
            ),
        }
    });
}
fn enter(host: &Login, result: SignInResult) {
    let Some(server) = host.server.clone() else {
        return;
    };
    let Some(id) = Identity::from_result(result, server) else {
        retry(host, "No session received.");
        return;
    };
    validate(host, id, false);
}

fn valid_account(id: &str, view: &AccountView) -> bool {
    view.me.as_ref().is_some_and(|me| me.id == id && me.enabled)
}

fn invalid_session(error: &ClientError) -> bool {
    matches!(
        error,
        ClientError::Rpc { code: 16, .. } | ClientError::InvalidArgument { .. }
    )
}

#[test]
fn restore_requires_the_same_enabled_user_and_retains_transient_failures() {
    let mut view = AccountView::default();
    assert!(!valid_account("a", &view));
    view.me = Some(AccountMember {
        id: "a".into(),
        ..Default::default()
    });
    assert!(!valid_account("a", &view));
    view.me.as_mut().unwrap().enabled = true;
    assert!(!valid_account("b", &view));
    assert!(valid_account("a", &view));
    assert!(invalid_session(&ClientError::Rpc {
        code: 16,
        reason: String::new()
    }));
    assert!(!invalid_session(&ClientError::DeadlineExceeded));
    assert!(!invalid_session(&ClientError::Unavailable {
        reason: String::new()
    }));
}

fn validate(host: &Login, id: Identity, restored: bool) {
    host.generation.set(host.generation.get().wrapping_add(1));
    screen(host, "Loading profile").append(&dots::Loading::new(dots::Shape::Profile));
    let weak = host.weak();
    let client = id.client(true);
    let task = backend::runtime().spawn(async move { client?.manage(action("view", "")).await });
    glib::spawn_future_local(async move {
        let result = task.await;
        let Some(host) = weak() else { return };
        match result {
            Ok(Ok(view)) if valid_account(&id.id, &view) => {
                if let Some(sender) = host.measurement.take() {
                    if let Ok(client) = id.client(true) {
                        let _ = sender.send(client);
                    }
                } else if restored {
                    mount(&host, id, view, None)
                } else {
                    remember::save(&host, id, view);
                }
            }
            Ok(result) if restored && result.as_ref().err().is_none_or(invalid_session) => {
                remember::forget(&host, None, false)
            }
            _ if restored => remember::trouble(&host, Some(id)),
            _ => retry(&host, "Couldn’t load this account."),
        }
    });
}
fn mount(host: &Login, identity: Identity, view: AccountView, notice: Option<&str>) {
    host.generation.set(host.generation.get().wrapping_add(1));
    clear(host);
    catalog::install(Default::default());
    crate::assets::reset();
    crate::playback::set_quality(screenroom_client_core::PlaybackQuality::Auto);
    let overlay = super::view(Session {
        host: host.downgrade(),
        identity,
        view: RefCell::new(view),
        busy: Default::default(),
        revision: Default::default(),
        tasks: Default::default(),
        pulse: Default::default(),
        foreground: Default::default(),
    });
    host.append(&overlay);
    if let Some(notice) = notice {
        overlay.add_toast(adw::Toast::builder().title(notice).timeout(8).build());
    }
}
pub(super) fn field(parent: &gtk::Box, name: &str, value: &str) -> gtk::Entry {
    parent.append(&label(name, "muted"));
    let entry = gtk::Entry::builder()
        .text(value)
        .placeholder_text(name)
        .hexpand(true)
        .build();
    accessible_label(&entry, name);
    parent.append(&entry);
    entry
}
fn section(parent: &gtk::Box, name: &str) -> gtk::Box {
    let body = column(10);
    body.add_css_class("profile");
    let expander = gtk::Expander::builder().label(name).child(&body).build();
    parent.append(&expander);
    body
}

impl App {
    fn reset_account(&self) -> Option<Login> {
        let host = self.session.host.upgrade()?;
        self.session.host.set(None);
        if let Some(dialog) = self.modal.upgrade() {
            dialog.close();
        }
        self.remote_revision
            .set(self.remote_revision.get().wrapping_add(1));
        for task in self.session.tasks.take() {
            task.abort();
        }
        self.generation.advance();
        self.stop_playback("player_exit");
        self.cancel_load();
        self.cancel_artwork();
        self.cancel_search();
        self.profile.borrow_mut().cancel();
        if let Ok(client) = &self.client {
            client.cancel_all();
        }
        clear(&host);
        catalog::install(Default::default());
        crate::assets::reset();
        Some(Login::app(
            &host,
            Some(self.session.identity.server.clone()),
        ))
    }
    pub(super) fn expired(&self) {
        if let Some(host) = self.reset_account() {
            remember::forget(&host, None, false);
        }
    }
    fn logout(&self, switch: bool) {
        let Some(host) = self.reset_account() else {
            return;
        };
        remember::forget(&host, Some(self.session.identity.clone()), switch);
    }
    pub(super) fn open_settings(self: &Rc<Self>) {
        if let Some(pages) = self.pages.upgrade() {
            pages.set_visible_child_name("settings");
        }
        self.render_account();
        self.manage(action("view", ""));
        let admin = self
            .session
            .view
            .borrow()
            .me
            .as_ref()
            .is_some_and(|m| m.admin);
        if admin {
            self.ensure_profile();
        }
    }
    pub(super) fn library_status(&self, parent: &gtk::Box) {
        for l in &self.session.view.borrow().libraries {
            parent.append(&label(
                &format!("{} · {}  {}", l.name, l.status, l.last_sync),
                "muted",
            ));
        }
    }
    pub(super) fn reconcile(self: &Rc<Self>, view: AccountView) -> bool {
        let old = self.session.view.borrow();
        if !valid_account(&self.session.identity.id, &view) {
            drop(old);
            self.expired();
            return false;
        }
        if identity_changed(&old, &view) {
            drop(old);
            if let Some(host) = self.reset_account() {
                mount(&host, self.session.identity.clone(), view, None);
            }
            return false;
        }
        drop(old);
        self.session.view.replace(view);
        true
    }
    pub(super) fn refresh_identity(self: &Rc<Self>, foreground: u64) {
        if self.session.busy.get() {
            return;
        }
        let revision = self.session.revision.get();
        let Ok(client) = self.client.clone() else {
            return;
        };
        let task = backend::runtime().spawn(client.manage(action("view", "")));
        self.session.track(&task);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade().filter(|app| {
                app.session.foreground.get() == foreground && app.session.revision.get() == revision
            }) else {
                return;
            };
            match result {
                Ok(Ok(view)) => {
                    app.reconcile(view);
                }
                Ok(Err(ClientError::Rpc { code: 16, .. })) => app.expired(),
                _ => {}
            }
        });
    }
    fn manage(self: &Rc<Self>, request: AccountAction) {
        if self.profile.borrow().changing() {
            return;
        }
        if self.session.busy.replace(true) {
            return;
        }
        self.session
            .revision
            .set(self.session.revision.get().wrapping_add(1));
        let read = request.operation == "view";
        let changing_history = request.operation == "history";
        if changing_history {
            self.suspend_profile();
            self.clear_profile_views();
        }
        self.status.set_text(if read {
            "Checking account…"
        } else {
            "Saving…"
        });
        self.set_account_sensitive(false);
        let client = self.session.client(true);
        let weak = Rc::downgrade(self);
        let task = backend::runtime().spawn(async move { client?.manage(request).await });
        self.session.track(&task);
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else { return };
            app.session.busy.set(false);
            app.set_account_sensitive(true);
            match result {
                Ok(Ok(view)) => {
                    if !app.reconcile(view) {
                        return;
                    }
                    app.status.set_text("");
                    if !read {
                        app.toast("Changes saved");
                    }
                    app.render_account();
                }
                Ok(Err(ClientError::Rpc { code: 16, .. })) => app.expired(),
                _ if changing_history => {
                    if let Some(host) = app.reset_account() {
                        retry(
                            &host,
                            "Couldn’t confirm which history is active. Sign in to refresh your profile.",
                        );
                    }
                }
                _ => app.status.set_text(
                    "Couldn’t confirm this request. Refresh your account before trying again.",
                ),
            }
        });
    }
    fn command(self: &Rc<Self>, text: &str, a: AccountAction) -> gtk::Button {
        let title = text.to_owned();
        self.button(text, move |app| {
            if matches!(
                a.operation.as_str(),
                "manager" | "admin" | "move" | "enabled" | "history" | "profile"
            ) {
                let view = app.session.view.borrow();
                let target = view
                    .users
                    .iter()
                    .chain(&view.members)
                    .find(|m| m.id == a.target);
                let message = match a.operation.as_str() {
                    "history" => {
                        "This changes which history and resume positions you see.".to_owned()
                    }
                    "profile" => "This changes the Jellyfin profile for this account.".to_owned(),
                    "move"
                        if a.value.is_empty()
                            && view.me.as_ref().is_some_and(|me| me.id == a.target) =>
                    {
                        format!("Leave {}?", view.household)
                    }
                    _ => format!(
                        "{} · {title}?",
                        target.map_or("this account", |m| m.name.as_str()),
                    ),
                };
                let request = a.clone();
                app.confirm(&title, &message, move |app| app.manage(request.clone()));
            } else {
                app.manage(a.clone());
            }
        })
    }
    fn rename(
        self: &Rc<Self>,
        body: &gtk::Box,
        text: &'static str,
        op: &str,
        target: &str,
        name: &str,
    ) {
        let a = action(op, target);
        let name = name.to_owned();
        body.append(&self.button(text, move |app| {
            let form = column(8);
            let entry = field(&form, "Name", &name);
            let request = a.clone();
            app.dialog(text, "Save", &form, move |app| {
                let value = entry.text().trim().to_owned();
                if value.is_empty() {
                    return Err("Enter a name.");
                }
                app.manage(AccountAction {
                    value,
                    ..request.clone()
                });
                Ok(())
            });
        }));
    }
    fn render_account(self: &Rc<Self>) {
        let view = self.session.view.borrow();
        let Some(me) = &view.me else { return };
        let body = &self.account_panel;
        clear(body);
        body.append(&label(&me.name, "row-heading"));
        body.append(&label(
            if me.admin {
                "Server administrator"
            } else if me.manager {
                "Household administrator"
            } else {
                "Member"
            },
            "muted",
        ));
        body.append(&label(self.session.origin(), "muted"));
        let tools = flow();
        if !self.session.identity.server.pinned {
            tools.insert(
                &self.button("Servers", |app| {
                    app.confirm(
                        "Sign out to manage servers",
                        &format!("Sign out of {} and stop playback?", app.session.origin()),
                        |app| app.logout(true),
                    );
                }),
                -1,
            );
        }
        tools.insert(
            &self.button("Sign out", |app| {
                app.confirm("Sign out", "End your session on this device?", |app| {
                    app.logout(false)
                })
            }),
            -1,
        );
        tools.insert(&self.command("Refresh account", action("view", "")), -1);
        body.append(&tools);
        self.rename(body, "Edit display name", "name", &me.id, &me.name);
        if self.device_actions.first_child().is_none() {
            self.device_actions
                .append(&self.button("Approve device", |app| {
                    let form = column(8);
                    form.append(&label("Only approve a device you recognize.", "muted"));
                    let code = field(&form, "Device code", "");
                    app.dialog("Approve device", "Approve", &form, move |app| {
                        let value = code.text().trim().to_owned();
                        if value.is_empty() {
                            return Err("Enter the code from the other device.");
                        }
                        app.approve(value);
                        Ok(())
                    });
                }));
        }
        let home = section(body, "Household");
        if me.household_id.is_empty() {
            self.rename(&home, "Create household", "create", "", "");
        } else {
            home.append(&label(&view.household, "row-heading"));
            if me.admin || me.manager {
                self.rename(&home, "Rename household", "rename", "", &view.household);
            }
            home.append(&label(
                if view.shared_history {
                    "Using the household Jellyfin profile and history."
                } else {
                    "Using personal history."
                },
                "muted",
            ));
            home.append(&self.command(
                if view.shared_history {
                    "Use personal history"
                } else {
                    "Use household profile and history"
                },
                AccountAction {
                    enabled: !view.shared_history,
                    ..action("history", "")
                },
            ));
            for member in &view.members {
                self.member(&home, member, me, false);
            }
            if !view.shared_history {
                home.append(&self.command("Leave household", action("move", &me.id)));
            }
        }
        if me.admin || me.manager {
            home.append(&self.command("Create invitation", action("invite", "")));
            if !view.invitation.is_empty() {
                let invitation = label(
                    &format!("Single-use invitation · {}", view.invitation),
                    "row-heading",
                );
                invitation.set_selectable(true);
                body.append(&invitation);
            }
        }
        if me.admin {
            let admin = section(body, "Manage users");
            for user in &view.users {
                self.member(&admin, user, me, true);
            }
        }
        clear(&self.defaults_panel);
        let settings = self.defaults_panel.clone();
        settings.append(&label("Playback defaults", "row-heading"));
        settings.append(&label("Device settings override your settings, then household settings. Leave a field blank to inherit.","muted"));
        if let Some(p) = &view.effective {
            settings.append(&label(
                &format!(
                    "Audio: {} · Subtitles: {} · Autoplay: {} · {} kbps",
                    p.audio, p.subtitles, p.autoplay, p.bitrate_kbps
                ),
                "muted",
            ));
        }
        for (scope, prefs) in [
            ("device", &view.device_defaults),
            ("user", &view.user_defaults),
            ("household", &view.household_defaults),
        ] {
            if scope == "household" && (me.household_id.is_empty() || !(me.manager || me.admin)) {
                continue;
            }
            self.defaults(&settings, scope, prefs.clone().unwrap_or_default());
        }
    }
    fn member(
        self: &Rc<Self>,
        parent: &gtk::Box,
        m: &AccountMember,
        me: &AccountMember,
        admin: bool,
    ) {
        let body = section(
            parent,
            &format!(
                "{} · {}",
                m.name,
                if !m.enabled {
                    "Disabled"
                } else if m.admin {
                    "Server admin"
                } else if m.manager {
                    "Household admin"
                } else {
                    "Member"
                }
            ),
        );
        let toggle = |op: &str, enabled: bool, text: &str| {
            body.append(&self.command(
                text,
                AccountAction {
                    enabled,
                    ..action(op, &m.id)
                },
            ))
        };
        if !m.household_id.is_empty() && (admin || (!me.admin && me.manager && !m.admin)) {
            toggle(
                "manager",
                !m.manager,
                if m.manager {
                    "Remove household admin role"
                } else {
                    "Make household admin"
                },
            );
            if me.id != m.id && (admin || !m.manager) {
                body.append(&self.command("Remove from household", action("move", &m.id)));
            }
        }
        if !admin {
            return;
        }
        self.rename(&body, "Rename user", "name", &m.id, &m.name);
        toggle(
            "admin",
            !m.admin,
            if m.admin {
                "Remove server admin role"
            } else {
                "Make server admin"
            },
        );
        if m.id != me.id {
            toggle(
                "enabled",
                !m.enabled,
                if m.enabled {
                    "Disable account"
                } else {
                    "Enable account"
                },
            );
        }
        for home in &self.session.view.borrow().households {
            if home.id == m.household_id {
                body.append(&label(
                    &format!("Household: {}", home.display_name),
                    "muted",
                ));
            } else {
                body.append(&self.command(
                    &format!("Move to {}", home.display_name),
                    AccountAction {
                        value: home.id.clone(),
                        ..action("move", &m.id)
                    },
                ));
            }
        }
    }
    pub(crate) fn assignment(self: &Rc<Self>, parent: &gtk::Box, source: &str, profile: &str) {
        let view = self.session.view.borrow();
        if !view.me.as_ref().is_some_and(|me| me.admin) || source.is_empty() {
            return;
        }
        let links = section(parent, "Assign the selected profile to a user");
        for user in view
            .users
            .iter()
            .filter(|m| m.enabled && Some(&m.id) != view.me.as_ref().map(|m| &m.id))
        {
            if !profile.is_empty() {
                links.append(&self.command(
                    &format!("Link to {}", user.name),
                    assignment(&user.id, source, profile),
                ));
            }
            links.append(&self.command(
                &format!("Unlink {}", user.name),
                assignment(&user.id, source, ""),
            ));
        }
    }
    fn defaults(self: &Rc<Self>, parent: &gtk::Box, scope: &'static str, prefs: PlaybackDefaults) {
        let title = match scope {
            "device" => "This device",
            "user" => "My account",
            _ => "Household",
        };
        parent.append(&self.button(title, move |app| {
            let panel = column(8);
            panel.append(&label("Leave a field blank to inherit its value.", "muted"));
            let audio = field(&panel, "Audio language (e.g. en) or auto", &prefs.audio);
            let subs = field(&panel, "Subtitle language, auto or off", &prefs.subtitles);
            let autoplay =
                gtk::DropDown::from_strings(&["Inherit autoplay", "Autoplay on", "Autoplay off"]);
            autoplay.set_selected(match prefs.autoplay.as_str() {
                "on" => 1,
                "off" => 2,
                _ => 0,
            });
            accessible_label(&autoplay, "Autoplay next episode");
            panel.append(&autoplay);
            let bitrate = field(
                &panel,
                "Maximum bitrate in kbps",
                &if prefs.bitrate_kbps == 0 {
                    String::new()
                } else {
                    prefs.bitrate_kbps.to_string()
                },
            );
            app.dialog(title, "Save", &panel, move |app| {
                let value = bitrate.text();
                let Ok(kbps) = (if value.trim().is_empty() {
                    Ok(0)
                } else {
                    value.trim().parse::<u32>()
                }) else {
                    return Err("Enter a whole number for bitrate.");
                };
                app.manage(AccountAction {
                    settings: Some(PlaybackDefaults {
                        audio: audio.text().trim().into(),
                        subtitles: subs.text().trim().into(),
                        autoplay: match autoplay.selected() {
                            1 => "on",
                            2 => "off",
                            _ => "",
                        }
                        .into(),
                        bitrate_kbps: kbps,
                    }),
                    ..action("defaults", scope)
                });
                Ok(())
            });
        }));
    }
    fn set_account_sensitive(&self, sensitive: bool) {
        for panel in [
            &self.device_actions,
            &self.account_panel,
            &self.defaults_panel,
            &self.profile_panel,
        ] {
            if !sensitive
                && panel
                    .root()
                    .and_then(|r| r.focus())
                    .is_some_and(|w| w.is_ancestor(panel))
                && let Some(tab) = self.settings_tab.upgrade()
            {
                tab.grab_focus();
            }
            panel.set_sensitive(sensitive);
        }
    }
    fn approve(self: &Rc<Self>, code: String) {
        if code.is_empty() || self.session.busy.replace(true) {
            return;
        }
        self.set_account_sensitive(false);
        self.status.set_text("Approving device…");
        let client = self.session.client(false);
        let task = backend::runtime().spawn(async move {
            client?
                .sign_in(SignInAction {
                    code,
                    ..signin("approve")
                })
                .await
        });
        self.session.track(&task);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else { return };
            app.session.busy.set(false);
            app.set_account_sensitive(true);
            match result {
                Ok(Ok(_)) => {
                    app.toast("Device approved");
                    app.status.set_text("");
                    app.list_devices();
                }
                Ok(Err(ClientError::Rpc { code: 16, .. })) => app.expired(),
                _ => app
                    .status
                    .set_text("Couldn’t confirm approval. Check the code and your connection."),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_selection_requires_an_issued_session() {
        let server = Server {
            origin: "https://example.org".into(),
            pinned: false,
        };
        let mut result = SignInResult {
            mode: "local".into(),
            user_id: "account".into(),
            ..Default::default()
        };
        assert!(Identity::from_result(result.clone(), server.clone()).is_none());
        result.token = "session".into();
        assert!(Identity::from_result(result.clone(), server.clone()).is_some());
        result.user_id.clear();
        assert!(Identity::from_result(result, server).is_none());
    }
    #[test]
    fn profile_assignment_uses_its_own_field() {
        let link = assignment("user", "source", "profile");
        assert_eq!(link.target, "user");
        assert_eq!(link.value, "source");
        assert_eq!(link.profile_id, "profile");
        assert_eq!(link.settings, None);
        assert!(assignment("user", "source", "").profile_id.is_empty());
        assert_eq!(action("history", "").profile_id, "");
    }
    #[test]
    fn history_and_role_changes_replace_private_views() {
        let old = AccountView {
            me: Some(AccountMember {
                admin: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut new = old.clone();
        new.household = "Updated name".into();
        assert!(!identity_changed(&old, &new));
        new.profile_revision = "updated".into();
        assert!(identity_changed(&old, &new));
        new.profile_revision.clear();
        new.shared_history = true;
        assert!(identity_changed(&old, &new));
        new.shared_history = false;
        new.me.as_mut().unwrap().admin = false;
        assert!(identity_changed(&old, &new));
    }
}
