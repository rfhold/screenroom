use crate::home::{App, clear, label};
use adw::prelude::*;
use screenroom_client_core::{self as core, JellyfinLink, JellyfinProfile, JellyfinSource};
use std::rc::Rc;

#[derive(Default)]
pub struct ProfileState {
    sources: Vec<JellyfinSource>,
    profiles: Vec<JellyfinProfile>,
    source: String,
    selected: String,
    link: Option<JellyfinLink>,
    known: bool,
    busy: bool,
    error: bool,
    status: String,
    owner: crate::profile_change::Owner,
    task: Option<tokio::task::AbortHandle>,
    reconcile_pending: bool,
    attempted: bool,
}
impl ProfileState {
    fn can_link(&self) -> bool {
        self.known
            && !self.busy
            && self.profiles.iter().any(|p| p.id == self.selected)
            && self
                .link
                .as_ref()
                .is_none_or(|link| link.jellyfin_user_id != self.selected)
    }
    pub fn changing(&self) -> bool {
        self.busy && self.reconcile_pending
    }
    pub fn cancel(&mut self) {
        self.owner.invalidate();
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
    fn begin(&mut self) -> u64 {
        self.cancel();
        self.busy = true;
        self.known = false;
        self.error = false;
        self.status.clear();
        self.owner.stamp()
    }
}
fn row(button: &gtk::Button, title: &str, value: &str, icon: &str) {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    line.append(&gtk::Image::from_icon_name(icon));
    let name = label(title, "name");
    name.set_halign(gtk::Align::Fill);
    name.set_wrap(false);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_hexpand(true);
    line.append(&name);
    if !value.is_empty() {
        let status = gtk::Label::new(Some(value));
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        status.set_max_width_chars(22);
        status.add_css_class("value");
        line.append(&status);
    }
    button.set_child(Some(&line));
    crate::home::labelled_by(button, &name);
    crate::home::accessible_label(button, title);
    button.update_property(&[gtk::accessible::Property::Description(value)]);
}
impl App {
    pub fn ensure_profile(self: &Rc<Self>) {
        self.profile.borrow_mut().owner.enter();
        if !self.profile.borrow().attempted {
            let source = self.profile.borrow().source.clone();
            self.load_profile(source);
        }
    }
    pub fn suspend_profile(&self) {
        let mut state = self.profile.borrow_mut();
        if !state.owner.active() && !state.busy {
            return;
        }
        state.owner.leave();
        state.cancel();
        state.attempted = false;
        if state.busy {
            state.busy = false;
            state.known = false;
            state.error = state.reconcile_pending;
        }
    }
    pub fn render_profile(self: &Rc<Self>) {
        let restore = self
            .profile_panel
            .root()
            .and_then(|r| r.focus())
            .is_some_and(|w| w.is_ancestor(&self.profile_panel));
        if restore && let Some(back) = self.settings_back.upgrade() {
            back.grab_focus();
        }
        clear(&self.profile_panel);
        let state = self.profile.borrow();
        let panel = &self.profile_panel;
        panel.append(&label("Jellyfin profile", "row-heading"));
        panel.append(&label(
            "Link a profile to resume across devices. This doesn’t sign you in.",
            "muted",
        ));
        if state.busy {
            if state.sources.is_empty() {
                panel.append(&crate::dots::Loading::new(crate::dots::Shape::Profile));
            }
            panel.append(&crate::dots::Activity::new());
            panel.append(&label(
                if state.reconcile_pending {
                    "Checking your profile change…"
                } else {
                    "Loading Jellyfin profiles…"
                },
                "muted",
            ));
        }
        if state.error {
            panel.append(&crate::dots::Icon::new("error", 36));
            panel.append(&label(
                if state.reconcile_pending {
                    "Couldn’t confirm your profile change. Check which profile is linked before trying again."
                } else {
                    "Couldn’t load Jellyfin profiles."
                },
                "muted",
            ));
            let retry = self.button(
                if state.reconcile_pending {
                    "Check linked profile"
                } else {
                    "Retry loading profiles"
                },
                |app| {
                    let source = app.profile.borrow().source.clone();
                    app.load_profile(source);
                },
            );
            retry.set_sensitive(!state.busy);
            panel.append(&retry);
        }
        if !state.status.is_empty() {
            panel.append(&label(&state.status, "muted"));
        }
        if state.sources.is_empty() {
            if !state.busy && !state.error {
                panel.append(&label("No Jellyfin servers are available.", "muted"));
            }
            return;
        }
        panel.append(&label("Server", "group-title"));
        for server in &state.sources {
            let current = server.id == state.source;
            let source = server.id.clone();
            let button = self.button(&server.display_name, move |app| {
                app.load_profile(source.clone())
            });
            row(
                &button,
                &server.display_name,
                if current { "Current" } else { "Switch" },
                "network-server-symbolic",
            );
            button.set_sensitive(!state.busy);
            if current {
                button.set_focusable(false);
                button.set_can_target(false);
            }
            panel.append(&button);
        }
        if !state.known {
            return;
        }
        panel.append(&label("Profiles", "group-title"));
        if state.profiles.is_empty() {
            panel.append(&label("No profiles are available on this server.", "muted"));
        }
        let linked = state.link.as_ref().map(|l| &l.jellyfin_user_id);
        if linked.is_some_and(|id| !state.profiles.iter().any(|p| &p.id == id)) {
            panel.append(&label(
                "The linked profile is no longer available.",
                "warning",
            ));
        } else if linked.is_none() {
            panel.append(&label("No profile linked.", "muted"));
        }
        for profile in &state.profiles {
            let id = profile.id.clone();
            let selected = id == state.selected;
            let active = linked == Some(&id);
            let choose = self.button(&profile.display_name, move |app| {
                if app.profile.borrow().selected == id {
                    return;
                }
                app.profile.borrow_mut().selected = id.clone();
                app.render_profile();
            });
            row(
                &choose,
                &profile.display_name,
                if active {
                    "Linked"
                } else if selected {
                    "Selected"
                } else {
                    ""
                },
                "avatar-default-symbolic",
            );
            if selected {
                choose.add_css_class("chosen");
            }
            panel.append(&choose);
            if selected && restore {
                choose.grab_focus();
            }
            if selected && state.can_link() {
                let replace = linked.is_some();
                let name = profile.display_name.clone();
                let save = self.button("Link profile", move |app| {
                    let selected = app.profile.borrow().selected.clone();
                    if replace {
                        app.confirm(
                            "Replace linked profile",
                            &format!(
                                "Switch to {name}? This changes your history and resume positions."
                            ),
                            move |app| app.change_profile(Some(selected.clone())),
                        );
                    } else {
                        app.change_profile(Some(selected));
                    }
                });
                row(
                    &save,
                    "Link profile",
                    &profile.display_name,
                    "insert-link-symbolic",
                );
                panel.append(&save);
            }
        }
        self.assignment(panel, &state.source, &state.selected);
        if linked.is_some() {
            panel.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            let unlink = self.button("Unlink profile", |app| {
                app.confirm(
                    "Unlink profile",
                    "Disconnect this Jellyfin profile from your account?",
                    |app| app.change_profile(None),
                )
            });
            row(&unlink, "Unlink profile", "", "edit-clear-symbolic");
            panel.append(&unlink);
        }
    }
    pub fn load_profile(self: &Rc<Self>, target: String) {
        if !self.profile.borrow().owner.active() {
            return;
        }
        self.profile.borrow_mut().attempted = true;
        let generation = self.profile.borrow_mut().begin();
        self.render_profile();
        let client = self.session.client(false);
        let task = crate::backend::runtime().spawn(crate::backend::operation(async move {
            let client = client?;
            client.invalidate_reads();
            let mut sources = crate::backend::paginate(|page| {
                let client = client.clone();
                async move {
                    let r = client.list_jellyfin_sources(page).await?;
                    Ok((r.sources, r.next_page_token))
                }
            })
            .await?;
            let mut seen = std::collections::HashSet::new();
            sources.retain(|s| seen.insert(s.id.clone()));
            let source = sources
                .iter()
                .find(|s| s.id == target)
                .or(sources.first())
                .map(|s| s.id.clone())
                .unwrap_or_default();
            let mut profiles = if source.is_empty() {
                Vec::new()
            } else {
                crate::backend::paginate(|page| {
                    let client = client.clone();
                    let source = source.clone();
                    async move {
                        let r = client.list_jellyfin_profiles(source, page).await?;
                        Ok((r.profiles, r.next_page_token))
                    }
                })
                .await?
            };
            seen.clear();
            profiles.retain(|p| seen.insert(p.id.clone()));
            let link = if source.is_empty() {
                None
            } else {
                client.get_jellyfin_link(source.clone()).await?
            };
            Ok::<_, core::ClientError>((sources, source, profiles, link))
        }));
        self.profile.borrow_mut().task = Some(task.abort_handle());
        let weak = Rc::downgrade(self);
        gtk::glib::MainContext::default().spawn_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else {
                return;
            };
            let mut state = app.profile.borrow_mut();
            if !state.owner.current(generation) {
                return;
            }
            state.busy = false;
            match result {
                Ok(Ok((sources, source, profiles, link))) => {
                    state.selected = link
                        .as_ref()
                        .map(|l| l.jellyfin_user_id.clone())
                        .or_else(|| profiles.first().map(|p| p.id.clone()))
                        .unwrap_or_default();
                    state.sources = sources;
                    state.source = source;
                    state.profiles = profiles;
                    state.link = link;
                    state.known = true;
                }
                _ => state.error = true,
            }
            let refresh = state.known && state.reconcile_pending;
            if refresh {
                state.reconcile_pending = false;
            }
            drop(state);
            app.render_profile();
            if refresh {
                app.clear_profile_views();
                app.reload_catalog();
            }
        });
    }
    fn change_profile(self: &Rc<Self>, profile: Option<String>) {
        let (source, generation) = {
            let mut state = self.profile.borrow_mut();
            if state.busy
                || !state.owner.active()
                || !state.known
                || profile
                    .as_ref()
                    .is_some_and(|id| !state.profiles.iter().any(|p| &p.id == id))
            {
                return;
            }
            state.reconcile_pending = true;
            (state.source.clone(), state.begin())
        };
        self.stop_playback("profile_change");
        self.clear_profile_views();
        self.render_profile();
        let client = self.session.client(false);
        let task = crate::backend::runtime().spawn(crate::backend::operation(async move {
            let client = client?;
            let write_client = client.clone();
            let write_source = source.clone();
            let write_profile = profile.clone();
            let read_client = client.clone();
            let read_source = source.clone();
            crate::profile_change::reconcile(
                async move {
                    if let Some(profile) = write_profile {
                        let returned = write_client
                            .set_jellyfin_link(write_source.clone(), profile.clone())
                            .await?;
                        Ok(returned.source_id == write_source
                            && returned.jellyfin_user_id == profile)
                    } else {
                        Ok(write_client
                            .clear_jellyfin_link(write_source.clone())
                            .await?
                            == write_source)
                    }
                },
                || client.invalidate_reads(),
                move || Box::pin(read_client.get_jellyfin_link(read_source)),
                |link| match (&profile, link) {
                    (None, None) => true,
                    (Some(profile), Some(link)) => {
                        link.source_id == source && &link.jellyfin_user_id == profile
                    }
                    _ => false,
                },
            )
            .await
        }));
        self.profile.borrow_mut().task = Some(task.abort_handle());
        let weak = Rc::downgrade(self);
        gtk::glib::MainContext::default().spawn_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else { return; };
            let mut state = app.profile.borrow_mut();
            if !state.owner.current(generation) { return; }
            state.busy = false;
            match result {
                Ok(Ok((link, confirmed, _))) => {
                    state.selected = link.as_ref().map(|l| l.jellyfin_user_id.clone()).or_else(|| state.profiles.first().map(|p| p.id.clone())).unwrap_or_default();
                    state.link = link; state.known = true;
                    state.reconcile_pending = false;
                    if confirmed {
                        app.toast(if state.link.is_some() { "Jellyfin profile linked" } else { "Jellyfin profile unlinked" });
                        state.status.clear();
                    } else {
                        state.status = "The profile change didn’t take effect. Check the linked profile before trying again.".into();
                    }
                }
                _ => state.error = true,
            };
            drop(state);
            app.render_profile();
            app.reload_catalog();
        });
    }
}
