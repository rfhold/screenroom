use super::*;
use crate::backend;
use gtk::glib;
use screenroom_client_core::{
    AccountAction, AccountMember, AccountView, Client, ClientError, PlaybackDefaults, SignInAction,
    SignInResult,
};

#[derive(Clone)]
struct Identity {
    id: String,
    token: String,
}

impl Identity {
    fn from_result(result: SignInResult) -> Option<Self> {
        if result.token.is_empty() || result.user_id.is_empty() {
            return None;
        }
        Some(Self {
            id: result.user_id,
            token: result.token,
        })
    }
    fn client(&self, catalog: bool) -> Result<Arc<Client>, ClientError> {
        let base = if catalog {
            backend::catalog_client()
        } else {
            backend::client()
        }?;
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
    sign_in(&Login::app(&host), signin("status"));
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
    fn app(host: &gtk::Box) -> Self {
        Self {
            widget: host.clone(),
            measurement: Default::default(),
        }
    }
    fn weak(&self) -> impl Fn() -> Option<Self> + use<> {
        let weak = self.widget.downgrade();
        let measurement = self.measurement.clone();
        move || {
            Some(Self {
                widget: weak.upgrade()?,
                measurement: measurement.clone(),
            })
        }
    }
}
pub(crate) async fn measurement(window: &adw::ApplicationWindow) -> Result<Arc<Client>, String> {
    let host = Login::app(&column(0));
    let (tx, rx) = tokio::sync::oneshot::channel();
    host.measurement.replace(Some(tx));
    let sender = host.measurement.clone();
    window.connect_close_request(move |_| {
        sender.take();
        glib::Propagation::Proceed
    });
    window.set_content(Some(&host.widget));
    sign_in(&host, signin("status"));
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
            && focus.is::<gtk::Button>()
        {
            focus.activate();
            return Propagation::Stop;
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
    body.append(&label(message, "warning"));
    prompt(host, &body, "Return to sign in", || signin("status"));
}
fn sign_in(host: &Login, request: SignInAction) {
    let op = request.operation.clone();
    let body = screen(host, "Sign in");
    body.append(&dots::Loading::new(dots::Shape::Profile));
    let weak = host.weak();
    let task = backend::runtime().spawn(async move { backend::client()?.sign_in(request).await });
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
                let body = screen(&host, "Approve this device");
                for value in [&answer.url, &answer.code] {
                    let text = label(value, "row-heading");
                    text.set_selectable(true);
                    body.append(&text);
                }
                body.append(&label(
                    "In your browser, sign in and enter this code in Settings.",
                    "muted",
                ));
                prompt(&host, &body, "Cancel", || signin("status"));
                let deadline = std::time::Instant::now()
                    + std::time::Duration::from_secs(answer.expires_in.into());
                let guard = body.downgrade();
                drop(body);
                drop(host);
                while std::time::Instant::now() < deadline {
                    glib::timeout_future_seconds(3).await;
                    if guard.upgrade().is_none() {
                        return;
                    }
                    let transaction = answer.transaction.clone();
                    let task = backend::runtime().spawn(async move {
                        backend::client()?
                            .sign_in(SignInAction {
                                transaction,
                                ..signin("poll")
                            })
                            .await
                    });
                    let result = task.await;
                    let Some(host) = weak().filter(|_| guard.upgrade().is_some()) else {
                        return;
                    };
                    match result {
                        Ok(Ok(reply)) if reply.token.is_empty() => continue,
                        Ok(Ok(reply)) => enter(&host, reply),
                        _ => retry(&host, "The code expired or approval failed."),
                    }
                    return;
                }
                if let Some(host) = weak().filter(|_| guard.upgrade().is_some()) {
                    retry(&host, "The code expired.");
                }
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
    let Some(id) = Identity::from_result(result) else {
        retry(host, "No session received.");
        return;
    };
    screen(host, "Loading profile").append(&dots::Loading::new(dots::Shape::Profile));
    let weak = host.weak();
    let client = id.client(true);
    let task = backend::runtime().spawn(async move { client?.manage(action("view", "")).await });
    glib::spawn_future_local(async move {
        let result = task.await;
        let Some(host) = weak() else { return };
        match result {
            Ok(Ok(view)) if view.me.as_ref().is_some_and(|me| me.id == id.id) => {
                if let Some(sender) = host.measurement.take() {
                    if let Ok(client) = id.client(true) {
                        let _ = sender.send(client);
                    }
                } else {
                    mount(&host, id, view)
                }
            }
            _ => retry(&host, "Couldn’t load this account."),
        }
    });
}
fn mount(host: &gtk::Box, identity: Identity, view: AccountView) {
    clear(host);
    catalog::install(Default::default());
    crate::assets::reset();
    crate::playback::set_quality(screenroom_client_core::PlaybackQuality::Auto);
    host.append(&super::view(Session {
        host: host.downgrade(),
        identity,
        view: RefCell::new(view),
        busy: Default::default(),
        revision: Default::default(),
        tasks: Default::default(),
        pulse: Default::default(),
        foreground: Default::default(),
    }));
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
        Some(Login::app(&host))
    }
    pub(super) fn expired(&self) {
        if let Some(host) = self.reset_account() {
            retry(&host, "Your session ended. Sign in again.");
        }
    }
    fn logout(&self) {
        let client = self.session.client(false);
        let Some(host) = self.reset_account() else {
            return;
        };
        screen(&host, "Signing out").append(&dots::Activity::new());
        let weak = host.weak();
        let task = backend::runtime().spawn(async move { client?.sign_in(signin("logout")).await });
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(host) = weak() else { return };
            if matches!(result, Ok(Ok(_))) {
                sign_in(&host, signin("status"));
            } else {
                retry(
                    &host,
                    "Signed out here. The server couldn’t confirm revocation.",
                );
            }
        });
    }
    pub(super) fn open_settings(self: &Rc<Self>, item: Option<String>) {
        self.remote_item.replace(item);
        if let Some(pages) = self.pages.upgrade() {
            pages.set_visible_child_name("settings");
        }
        let remote = self.remote_item.borrow().is_some();
        self.account_panel.set_visible(!remote);
        {
            self.render_account();
            self.list_devices();
            self.manage(action("view", ""));
        }
        let admin = self
            .session
            .view
            .borrow()
            .me
            .as_ref()
            .is_some_and(|m| m.admin);
        self.profile_panel.set_visible(!remote && admin);
        if !remote && admin {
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
        if view.me.is_none() || view.me.as_ref().map(|m| &m.id) != old.me.as_ref().map(|m| &m.id) {
            drop(old);
            self.expired();
            return false;
        }
        if identity_changed(&old, &view) {
            drop(old);
            if let Some(host) = self.reset_account() {
                mount(&host, self.session.identity.clone(), view);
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
        self.account_panel.set_sensitive(false);
        self.profile_panel.set_sensitive(false);
        let client = self.session.client(true);
        let weak = Rc::downgrade(self);
        let task = backend::runtime().spawn(async move { client?.manage(request).await });
        self.session.track(&task);
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else { return };
            app.session.busy.set(false);
            app.account_panel.set_sensitive(true);
            app.profile_panel.set_sensitive(true);
            match result {
                Ok(Ok(view)) => {
                    if !app.reconcile(view) {
                        return;
                    }
                    app.status.set_text(if read { "" } else { "Saved." });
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
        self.button(text, move |app| app.manage(a.clone()))
    }
    fn rename(self: &Rc<Self>, body: &gtk::Box, text: &str, op: &str, target: &str, name: &str) {
        let entry = field(body, text, name);
        let a = action(op, target);
        body.append(&self.button(text, move |app| {
            app.manage(AccountAction {
                value: entry.text().trim().into(),
                ..a.clone()
            })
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
        let tools = flow();
        tools.insert(&self.button("Sign out", |app| app.logout()), -1);
        tools.insert(&self.command("Refresh account", action("view", "")), -1);
        body.append(&tools);
        let profile = section(body, "Profile and device approval");
        self.rename(&profile, "Save display name", "name", &me.id, &me.name);
        let code = field(&profile, "Device code", "");
        profile.append(&self.button("Approve device", move |app| {
            app.approve(code.text().trim().to_string())
        }));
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
        let settings = section(body, "Playback defaults");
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
        let panel = section(
            parent,
            match scope {
                "device" => "This device",
                "user" => "My account",
                _ => "Household",
            },
        );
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
        panel.append(&self.button("Save defaults", move |app| {
            let value = bitrate.text();
            let Ok(kbps) = (if value.trim().is_empty() {
                Ok(0)
            } else {
                value.trim().parse::<u32>()
            }) else {
                app.status.set_text("Enter a whole number for bitrate.");
                return;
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
        }));
    }
    fn approve(self: &Rc<Self>, code: String) {
        if code.is_empty() || self.session.busy.replace(true) {
            return;
        }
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
            app.status.set_text(if matches!(result, Ok(Ok(_))) {
                "Device approved."
            } else {
                "Approval couldn’t be confirmed."
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_selection_requires_an_issued_session() {
        let mut result = SignInResult {
            mode: "local".into(),
            user_id: "account".into(),
            ..Default::default()
        };
        assert!(Identity::from_result(result.clone()).is_none());
        result.token = "session".into();
        assert!(Identity::from_result(result.clone()).is_some());
        result.user_id.clear();
        assert!(Identity::from_result(result).is_none());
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
