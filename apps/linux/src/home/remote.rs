use super::*;
use crate::{backend, playback_state::clock};
use gtk::glib;
use screenroom_client_core::{ClientError, DeviceAction, DeviceInfo, DeviceView};

fn device(op: &str, d: &DeviceInfo) -> DeviceAction {
    DeviceAction {
        operation: op.into(),
        target: d.id.clone(),
        session_id: d.session_id.clone(),
        ..Default::default()
    }
}
fn seek(d: &DeviceInfo, seconds: i32) -> DeviceAction {
    let mut target = d.position_ms.saturating_add_signed(seconds * 1000);
    if d.duration_ms > 0 {
        target = target.min(d.duration_ms);
    }
    DeviceAction {
        position_ms: target,
        ..device("seek", d)
    }
}
fn pulse(mut activity: DeviceAction) -> DeviceAction {
    activity.operation = "pulse".into();
    activity.name = "Screenroom Linux".into();
    if activity.state.is_empty() {
        activity.state = "idle".into();
    }
    if activity.duration_ms > 0 {
        activity.position_ms = activity.position_ms.min(activity.duration_ms);
    }
    activity
}
impl App {
    pub(super) fn start_pulses(self: &Rc<Self>) {
        let Some(pages) = self.pages.upgrade() else {
            return;
        };
        let weak = Rc::downgrade(self);
        pages.connect_map(move |pages| {
            let Some(window) = pages.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let listener = weak.clone();
            let id = window.connect_is_active_notify(move |window| {
                if let Some(app) = listener.upgrade() {
                    app.foreground(window.is_active());
                }
            });
            let weak_window = window.downgrade();
            let id = Cell::new(Some(id));
            pages.connect_unmap(move |_| {
                if let (Some(window), Some(id)) = (weak_window.upgrade(), id.take()) {
                    window.disconnect(id);
                }
            });
            if let Some(app) = weak.upgrade() {
                app.foreground(window.is_active());
            }
        });
        let weak = Rc::downgrade(self);
        pages.connect_unmap(move |_| {
            if let Some(app) = weak.upgrade() {
                app.foreground(false);
            }
        });
    }
    fn foreground(self: &Rc<Self>, active: bool) {
        let revision = self.session.foreground.get().wrapping_add(1);
        self.session.foreground.set(revision);
        if let Some(task) = self.session.pulse.take() {
            task.abort();
        }
        if !active {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let mut pulses = if revision == 1 { 0 } else { 6 };
            loop {
                let Some(app) = weak
                    .upgrade()
                    .filter(|app| app.session.foreground.get() == revision)
                else {
                    return;
                };
                if pulses == 6 {
                    app.refresh_identity(revision);
                    pulses = 0;
                }
                pulses += 1;
                let activity = app
                    .player
                    .borrow()
                    .as_ref()
                    .and_then(|p| p.activity())
                    .unwrap_or_default();
                let Ok(client) = app.client.clone() else {
                    return;
                };
                let task = backend::runtime().spawn(client.connect(pulse(activity)));
                app.session.pulse.replace(Some(task.abort_handle()));
                drop(app);
                let result = task.await;
                let Some(app) = weak
                    .upgrade()
                    .filter(|app| app.session.foreground.get() == revision)
                else {
                    return;
                };
                app.session.pulse.take();
                match result {
                    Ok(Ok(view)) => {
                        if let Some(command) = view.command {
                            app.receive(command, revision);
                        }
                    }
                    Ok(Err(ClientError::Rpc { code: 16, .. })) => {
                        app.expired();
                        return;
                    }
                    _ => {}
                }
                drop(app);
                glib::timeout_future_seconds(5).await;
            }
        });
    }
    fn receive(self: &Rc<Self>, command: DeviceAction, revision: u64) {
        let order = self.remote_revision.get().wrapping_add(1);
        self.remote_revision.set(order);
        let weak = Rc::downgrade(self);
        let previous = self.player.borrow().as_ref().map(Rc::downgrade);
        let session_id = self
            .player
            .borrow()
            .as_ref()
            .and_then(|player| player.activity())
            .map(|a| a.session_id);
        let profile = self.session.view.borrow().profile_revision.clone();
        let deadline = std::time::Instant::now() + COMMAND_WINDOW;
        glib::spawn_future_local(async move {
            let mut item = None;
            loop {
                let Some(app) = weak.upgrade() else { return };
                if !pending_valid(
                    deadline,
                    revision,
                    app.session.foreground.get(),
                    order,
                    app.remote_revision.get(),
                ) || app.session.view.borrow().profile_revision != profile
                {
                    return;
                }
                let player = app.player.borrow().clone();
                if command.operation == "play"
                    && session_id
                        .as_deref()
                        .is_some_and(|id| player.as_ref().is_none_or(|p| !p.session_matches(id)))
                {
                    return;
                }
                if !match (&previous, &player) {
                    (None, None) => true,
                    (Some(old), Some(player)) => old.ptr_eq(&Rc::downgrade(player)),
                    _ => false,
                } {
                    return;
                }
                if command.operation != "play" {
                    let Some(player) = player else { return };
                    if !player.session_matches(&command.session_id) {
                        return;
                    }
                    if player.remote(&command) {
                        if command.operation == "stop" {
                            app.stop_message(&command.message);
                        }
                        return;
                    }
                } else if command.item_id.is_empty() {
                    return;
                } else if !app.session.busy.get()
                    && !app.watch_task.borrow().busy()
                    && !app.profile.borrow().changing()
                {
                    if let Some(item) = item.take() {
                        app.play_remote(item);
                        return;
                    }
                    let Ok(client) = app.client.clone() else {
                        return;
                    };
                    let mut scope = app.scope();
                    scope.library_id.clear();
                    let id = command.item_id.clone();
                    let generation = app.generation.get();
                    let account_revision = app.session.revision.get();
                    let task = backend::runtime().spawn(async move {
                        let item = client.clone().get_item(id, scope).await?;
                        let view = client
                            .manage(screenroom_client_core::AccountAction {
                                operation: "view".into(),
                                ..Default::default()
                            })
                            .await?;
                        Ok::<_, ClientError>((view, item))
                    });
                    app.session.track(&task);
                    drop(app);
                    let result = task.await;
                    let Some(app) = weak.upgrade().filter(|app| {
                        pending_valid(
                            deadline,
                            revision,
                            app.session.foreground.get(),
                            order,
                            app.remote_revision.get(),
                        )
                    }) else {
                        return;
                    };
                    let (view, fetched) = match result {
                        Ok(Ok(value)) => value,
                        Ok(Err(ClientError::Rpc { code: 16, .. })) => {
                            app.expired();
                            return;
                        }
                        _ => return,
                    };
                    if fetched.id != command.item_id {
                        return;
                    }
                    if app.generation.is_current(generation)
                        && app.session.revision.get() == account_revision
                        && !app.session.busy.get()
                        && !app.profile.borrow().changing()
                        && !app.watch_task.borrow().busy()
                    {
                        if !app.reconcile(view) {
                            return;
                        }
                        item = Some(fetched);
                        continue;
                    }
                }
                glib::timeout_future(std::time::Duration::from_millis(150)).await;
            }
        });
    }
    fn play_remote(self: &Rc<Self>, item: screenroom_client_core::Item) {
        let id = item.id.clone();
        let title = item.title.clone();
        self.stop_playback("replacement");
        self.suspend_profile();
        if let Some(pages) = self.pages.upgrade() {
            pages.set_visible_child_name("catalog");
        }
        self.remember();
        catalog::merge_items(vec![item]);
        self.state
            .borrow_mut()
            .navigate(Screen::Browse, Library::default());
        self.state.borrow_mut().detail = Some(id.clone());
        self.reload();
        self.play_item(id, title, false);
    }
    fn stop_message(&self, message: &str) {
        if let Some(window) = self.page.root().and_downcast::<gtk::Window>() {
            let message = if message.is_empty() {
                "Playback was stopped from another device."
            } else {
                message
            };
            gtk::AlertDialog::builder()
                .message("Playback stopped")
                .detail(message)
                .build()
                .show(Some(&window));
        }
    }
    pub(super) fn list_devices(self: &Rc<Self>) {
        self.send_device(DeviceAction {
            operation: "list".into(),
            ..Default::default()
        });
    }
    fn send_device(self: &Rc<Self>, request: DeviceAction) {
        if self.device_busy.replace(true) {
            return;
        }
        let read = request.operation == "list";
        let Ok(client) = self.client.clone() else {
            self.device_busy.set(false);
            return;
        };
        if read && self.devices.first_child().is_none() {
            self.devices.append(&dots::Loading::new(Shape::Profile));
        }
        self.devices.set_sensitive(false);
        let task = backend::runtime().spawn(client.connect(request));
        self.session.track(&task);
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else { return };
            app.devices.set_sensitive(true);
            app.device_busy.set(false);
            match result {
                Ok(Ok(view)) if read => app.render_devices(view),
                Ok(Ok(_)) => {
                    app.status.set_text("Request sent.");
                    app.list_devices();
                }
                Ok(Err(ClientError::Rpc { code: 16, .. })) => app.expired(),
                _ => {
                    clear(&app.devices);
                    app.devices.append(&label(
                        "Couldn’t confirm the request. Check for changes before trying again.",
                        "warning",
                    ));
                    app.devices
                        .append(&app.button("Refresh devices", |app| app.list_devices()));
                }
            }
        });
    }
    fn device_button(self: &Rc<Self>, name: &str, request: DeviceAction) -> gtk::Button {
        self.button(name, move |app| app.send_device(request.clone()))
    }
    fn render_devices(self: &Rc<Self>, view: DeviceView) {
        let parent = &self.devices;
        clear(parent);
        let item = self.remote_item.borrow();
        let account = self.session.view.borrow();
        let Some(me) = &account.me else { return };
        parent.append(&label(
            if item.is_some() {
                "Play on another device"
            } else {
                "Devices and activity"
            },
            "row-heading",
        ));
        parent.append(&self.button("Refresh devices", |app| app.list_devices()));
        let mut count = 0;
        for d in view.devices {
            let here = d.id == account.device_id;
            if item.is_some() && (here || !d.can_control) {
                continue;
            }
            count += 1;
            let row = column(8);
            row.add_css_class("profile");
            let name = format!(
                "{} · {} · {}{}",
                d.name,
                d.user_name,
                d.id.chars().take(6).collect::<String>(),
                if here {
                    " · This device"
                } else if d.shared {
                    " · Shared"
                } else {
                    ""
                }
            );
            row.append(&label(&name, "row-heading"));
            row.append(&label(
                &format!("{}  {}  {}", d.state, d.title, clock(d.position_ms.into())),
                "muted",
            ));
            if let Some(id) = item.as_ref() {
                row.append(&self.device_button(
                    &format!("Play on {name}"),
                    DeviceAction {
                        item_id: id.clone(),
                        ..device("play", &d)
                    },
                ));
            } else {
                let actions = flow();
                if d.user_id == me.id {
                    if !me.household_id.is_empty() {
                        for (op, flag, yes, no) in [
                            ("share", d.shared, "Make personal", "Share device"),
                            (
                                "allow",
                                d.allow_control,
                                "Withdraw control",
                                "Allow household control",
                            ),
                        ] {
                            actions.insert(
                                &self.device_button(
                                    if flag { yes } else { no },
                                    DeviceAction {
                                        state: if flag { "off" } else { "on" }.into(),
                                        ..device(op, &d)
                                    },
                                ),
                                -1,
                            );
                        }
                    }
                    if !here {
                        actions.insert(
                            &self.device_button("Sign out device", device("revoke", &d)),
                            -1,
                        );
                    }
                }
                if !here && !d.session_id.is_empty() {
                    if d.can_control {
                        let (title, op) = if d.state == "paused" {
                            ("Resume", "resume")
                        } else {
                            ("Pause", "pause")
                        };
                        actions.insert(&self.device_button(title, device(op, &d)), -1);
                        actions.insert(&self.device_button("Back 10 s", seek(&d, -10)), -1);
                        actions.insert(&self.device_button("Forward 10 s", seek(&d, 10)), -1);
                    }
                    if d.can_stop {
                        let message = account::field(&row, "Stop message", "");
                        message.set_max_length(300);
                        let stop = device("stop", &d);
                        actions.insert(
                            &self.button("Stop playback", move |app| {
                                app.send_device(DeviceAction {
                                    message: message.text().into(),
                                    ..stop.clone()
                                })
                            }),
                            -1,
                        );
                    }
                }
                row.append(&actions);
            }
            parent.append(&row);
        }
        if count == 0 {
            parent.append(&label(
                "No available devices. Open Screenroom on the other device and refresh.",
                "muted",
            ));
        }
        if item.is_some() {
            return;
        }
        parent.append(&label("Recent playback", "row-heading"));
        if view.history.is_empty() {
            parent.append(&label("No recent playback.", "muted"));
        }
        for entry in view.history {
            parent.append(&label(
                &format!(
                    "{} · {} · {} · {} · {}",
                    entry.title,
                    entry.user_name,
                    entry.name,
                    clock(entry.position_ms.into()),
                    entry.updated
                ),
                "muted",
            ));
        }
    }
}

#[test]
fn commands_are_bound_to_the_session_and_timeline() {
    let d = DeviceInfo {
        id: "screen".into(),
        session_id: "playing".into(),
        position_ms: 3000,
        duration_ms: 8000,
        ..Default::default()
    };
    let command = seek(&d, 10);
    assert_eq!(
        (
            command.target.as_str(),
            command.session_id.as_str(),
            command.position_ms
        ),
        ("screen", "playing", 8000)
    );
    assert_eq!(seek(&d, -10).position_ms, 0);
    assert_eq!(pulse(Default::default()).state, "idle");
    let activity = pulse(DeviceAction {
        state: "paused".into(),
        position_ms: 10001,
        duration_ms: 10000,
        ..Default::default()
    });
    assert_eq!(
        (activity.state.as_str(), activity.position_ms),
        ("paused", 10000)
    );
}

const COMMAND_WINDOW: std::time::Duration = std::time::Duration::from_secs(12);
fn pending_valid(
    deadline: std::time::Instant,
    foreground: u64,
    current: u64,
    order: u64,
    latest: u64,
) -> bool {
    std::time::Instant::now() < deadline && foreground == current && order == latest
}
#[test]
fn commands_expire_on_timeout_background_or_replacement() {
    let now = std::time::Instant::now();
    assert!(pending_valid(now + COMMAND_WINDOW, 1, 1, 2, 2));
    assert!(!pending_valid(now, 1, 1, 2, 2));
    assert!(!pending_valid(now + COMMAND_WINDOW, 1, 3, 2, 2));
    assert!(!pending_valid(now + COMMAND_WINDOW, 1, 1, 2, 3));
}
