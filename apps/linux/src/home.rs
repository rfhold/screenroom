use crate::dots::{self, Shape};
use crate::{
    catalog::{self, Kind},
    poster,
    state::{Library, Screen, State},
};
use adw::prelude::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

#[path = "navigation.rs"]
pub mod navigation;
#[path = "people.rs"]
mod people;
#[path = "watch.rs"]
mod watch;

mod dialogs;

fn qr_picture(uri: &str, max_side: i32) -> Option<gtk::DrawingArea> {
    if let Ok(code) = qrcodegen::QrCode::encode_text(uri, qrcodegen::QrCodeEcc::Medium) {
        let scale = (max_side / (code.size() + 8)).min(7);
        if scale < 2 {
            return None;
        }
        let side = (code.size() + 8) * scale;
        let picture = gtk::DrawingArea::builder()
            .content_width(side)
            .content_height(side)
            .halign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        picture.set_draw_func(move |_, cr, _, _| {
            cr.set_source_rgb(1., 1., 1.);
            let _ = cr.paint();
            cr.set_source_rgb(0., 0., 0.);
            for y in 0..code.size() {
                for x in 0..code.size() {
                    if code.get_module(x, y) {
                        cr.rectangle(
                            f64::from((x + 4) * scale),
                            f64::from((y + 4) * scale),
                            f64::from(scale),
                            f64::from(scale),
                        );
                    }
                }
            }
            let _ = cr.fill();
        });
        return Some(picture);
    }
    None
}

fn provider_code(window: &gtk::Window, name: &str, uri: &str) {
    let content = column(14);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);
    let title = format!("Open on {name}");
    content.append(&label(&title, "row-heading"));
    if let Some(picture) = qr_picture(uri, 420) {
        content.append(&label("Scan with your phone to open this link.", "muted"));
        content.append(&picture);
    }
    content.append(&label(uri, "muted"));
    let close = gtk::Button::with_label("Close");
    content.append(&close);
    let dialog = gtk::Window::builder()
        .modal(true)
        .transient_for(window)
        .destroy_with_parent(true)
        .title(&title)
        .child(&content)
        .css_classes(["screenroom"])
        .build();
    let weak = dialog.downgrade();
    close.connect_clicked(move |_| {
        if let Some(dialog) = weak.upgrade() {
            dialog.close();
        }
    });
    let keys = gtk::EventControllerKey::new();
    let weak = dialog.downgrade();
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if navigation::back(key, modifiers) || navigation::select(key) {
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    dialog.add_controller(keys);
    dialog.present();
    close.grab_focus();
}

fn provider_links(item: &catalog::Item) -> Option<gtk::FlowBox> {
    let links = flow();
    links.set_min_children_per_line(1);
    for reference in item.metadata["providers"].as_array().into_iter().flatten() {
        let provider = catalog::text(reference, "provider");
        let url = catalog::text(reference, "url");
        if let Some(name) = crate::presentation::provider_link(provider, url) {
            let (bytes, width, height): (&'static [u8], _, _) = if name == "TMDB" {
                (include_bytes!("tmdb.png"), 75, 10)
            } else {
                (include_bytes!("imdb.png"), 47, 24)
            };
            let texture = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_static(bytes))
                .expect("bundled provider logo");
            let logo = gtk::Picture::for_paintable(&texture);
            logo.set_size_request(width, height);
            logo.set_valign(gtk::Align::Center);
            logo.set_content_fit(gtk::ContentFit::Contain);
            let frame = gtk::Overlay::new();
            frame.set_size_request(width, height);
            frame.add_overlay(&logo);
            let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            content.append(&frame);
            content.append(&label("↗", "muted"));
            let link = gtk::LinkButton::new(url);
            link.connect_activate_link(move |link| {
                let Some(window) = link.root().and_downcast::<gtk::Window>() else {
                    return gtk::glib::Propagation::Proceed;
                };
                let uri = link.uri();
                let weak = link.downgrade();
                gtk::glib::MainContext::default().spawn_local(async move {
                    if let Err(error) = gtk::UriLauncher::new(&uri)
                        .launch_future(Some(&window))
                        .await
                        && !error.matches(gtk::DialogError::Dismissed)
                        && !error.matches(gtk::DialogError::Cancelled)
                        && !error.matches(gtk::gio::IOErrorEnum::Cancelled)
                        && weak.upgrade().is_some_and(|link| link.is_mapped())
                    {
                        provider_code(&window, name, &uri);
                    }
                });
                gtk::glib::Propagation::Stop
            });
            link.set_child(Some(&content));
            link.set_widget_name(&format!("provider-{name}"));
            let title = format!("Open on {name}");
            link.set_tooltip_text(Some(&title));
            accessible_label(&link, &title);
            links.insert(&link, -1);
        } else if !provider.is_empty()
            && !provider.eq_ignore_ascii_case("imdb")
            && !provider.eq_ignore_ascii_case("tmdb")
        {
            let status = crate::presentation::reference_status(catalog::text(reference, "status"));
            let description = if status.is_empty() {
                provider.to_owned()
            } else {
                format!("{provider} · {status}")
            };
            if crate::presentation::safe_external_url(url) {
                links.insert(&gtk::LinkButton::with_label(url, &description), -1);
            } else if !status.is_empty() {
                links.insert(&label(&description, "muted"), -1);
            }
        }
    }
    let mut count = 0;
    while links.child_at_index(count).is_some() {
        count += 1;
    }
    if count == 0 {
        return None;
    }
    links.set_max_children_per_line(count as u32);
    links.set_min_children_per_line(count as u32);
    Some(links)
}

const DETAIL_SLOTS: usize = 4;
fn detail_columns(page_width: f64, poster_width: i32) -> u32 {
    let width = page_width as i32
        - 64
        - if page_width >= 600. {
            poster_width + 28
        } else {
            0
        };
    if width >= 4 * 144 + 3 * 12 {
        4
    } else if width >= 2 * 144 + 12 {
        2
    } else {
        1
    }
}
fn action_slot(actions: &gtk::FlowBox, child: Option<&gtk::Widget>) {
    let slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    slot.set_size_request(144, 46);
    if let Some(child) = child {
        slot.append(child);
    } else {
        slot.set_can_target(false);
    }
    actions.insert(&slot, -1);
    if let Some(cell) = slot.parent() {
        cell.set_focusable(false);
    }
}

#[test]
fn season_and_episode_controls_reserve_complete_rows_at_each_breakpoint() {
    for (width, columns) in [
        (350., 1),
        (410., 2),
        (599., 2),
        (600., 2),
        (860., 2),
        (912., 4),
        (1280., 4),
    ] {
        assert_eq!(detail_columns(width, 208), columns);
        assert_eq!(DETAIL_SLOTS % columns as usize, 0);
    }
}

fn should_resume_search(state: &State) -> bool {
    state.screen == Screen::Search && state.detail.is_none() && state.has_query()
}

#[cfg(test)]
#[path = "home_artwork_lifecycle_tests.rs"]
mod artwork_lifecycle_tests;

const SHELF_EDGE: i32 = 8;

#[derive(Default)]
struct PersonalReads(std::collections::HashMap<String, tokio::task::AbortHandle>);

impl PersonalReads {
    fn track(&mut self, id: String, task: tokio::task::AbortHandle) {
        if let Some(previous) = self.0.insert(id, task) {
            previous.abort();
        }
    }

    fn finish(&mut self, id: &str, task: tokio::task::Id) -> bool {
        if self.0.get(id).is_some_and(|current| current.id() == task) {
            self.0.remove(id);
            return true;
        }
        false
    }

    fn cancel(&mut self) {
        for (_, task) in self.0.drain() {
            task.abort();
        }
    }
}

pub mod account;
mod remote;
pub struct App {
    pub(crate) session: account::Session,
    account_panel: gtk::Box,
    devices: gtk::Box,
    status: gtk::Label,
    modal: gtk::glib::WeakRef<gtk::Window>,
    toasts: gtk::glib::WeakRef<adw::ToastOverlay>,
    defaults_panel: gtk::Box,
    device_actions: gtk::Box,
    device_busy: Cell<bool>,
    remote_revision: Cell<u64>,
    pub state: RefCell<State>,
    pub client: Result<Arc<screenroom_client_core::Client>, screenroom_client_core::ClientError>,
    pub generation: crate::paging::Generation,
    pub loading: Cell<bool>,
    pub error: RefCell<Option<String>>,
    settings_warning: RefCell<Option<SettingsWarning>>,
    settings_notice: gtk::Box,
    pub preferences: RefCell<screenroom_client_core::ClientSettings>,
    pub capabilities: RefCell<screenroom_client_core::SearchCapabilities>,
    preference_revision: Cell<u64>,
    pub search_task: RefCell<Option<tokio::task::AbortHandle>>,
    pub people_task: RefCell<Option<tokio::task::AbortHandle>>,
    pub people_results: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    load_task: RefCell<Option<tokio::task::AbortHandle>>,
    watch_task: RefCell<watch::WatchTask>,
    watch_feedback: RefCell<Option<(String, String, bool)>>,
    episode_task: RefCell<Option<tokio::task::AbortHandle>>,
    personal_reads: RefCell<PersonalReads>,
    playable_detail: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    play_button: RefCell<gtk::glib::WeakRef<gtk::Button>>,
    episodes: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    season_panel: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    season_credits: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    pub search_results: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    pub search_notice: RefCell<gtk::glib::WeakRef<gtk::Label>>,
    pub browse_paging: RefCell<crate::paging::Paging>,
    pub search_paging: RefCell<crate::paging::Paging>,
    pub browse_grid: RefCell<gtk::glib::WeakRef<gtk::FlowBox>>,
    pub search_grid: RefCell<gtk::glib::WeakRef<gtk::FlowBox>>,
    pub browse_controls: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    pub search_controls: RefCell<gtk::glib::WeakRef<gtk::Box>>,
    artwork_task: RefCell<Option<tokio::task::AbortHandle>>,
    viewport: RefCell<Option<tokio::sync::watch::Sender<Vec<String>>>>,
    viewport_pending: Cell<bool>,
    artwork_revision: Cell<u64>,
    pub profile: RefCell<crate::jellyfin::ProfileState>,
    pub profile_panel: gtk::Box,
    pub settings_back: gtk::glib::WeakRef<gtk::Button>,
    settings_tab: gtk::glib::WeakRef<gtk::Button>,
    pub home_dirty: Cell<bool>,
    home_retry_task: RefCell<Option<tokio::task::AbortHandle>>,
    sidebar: gtk::ScrolledWindow,
    page: gtk::ScrolledWindow,
    pages: gtk::glib::WeakRef<gtk::Stack>,
    history: RefCell<std::collections::VecDeque<HistoryEntry>>,
    pub player: RefCell<Option<Rc<crate::playback::Player>>>,
    playback_error: RefCell<Option<String>>,
    playback_notice: gtk::Label,
}

enum SettingsWarning {
    Read,
    Invalid,
    Save,
}

struct HistoryEntry {
    dirty: bool,
    scope: screenroom_client_core::SourceLibraryScope,
    state: State,
    catalog: catalog::Catalog,
    browse: crate::paging::Paging,
    search: crate::paging::Paging,
    scroll: f64,
    shelves: Vec<(String, f64)>,
    sidebar_scroll: f64,
    focus: String,
}

fn view(session: account::Session) -> adw::ToastOverlay {
    let toasts = adw::ToastOverlay::new();
    let (preferences, settings_warning) = crate::settings::load(session.origin());
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    root.add_css_class("screenroom");
    // Focus shows from the start; a click hides it until a key is pressed.
    root.add_css_class("remote");
    let sidebar = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(false)
        .build();
    sidebar.add_css_class("sidebar");
    let page = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .vexpand(true)
        .build();
    root.append(&sidebar);
    root.append(&page);
    let pages = gtk::Stack::new();
    pages.add_named(&root, Some("catalog"));
    let app = Rc::new(App {
        sidebar,
        page,
        pages: pages.downgrade(),
        state: RefCell::new(State::default()),
        client: session.client(true),
        session,
        account_panel: column(10),
        devices: column(10),
        status: label("", "muted"),
        modal: Default::default(),
        toasts: toasts.downgrade(),
        defaults_panel: column(12),
        device_actions: column(12),
        device_busy: Default::default(),
        remote_revision: Default::default(),
        generation: crate::paging::Generation::default(),
        loading: Cell::new(true),
        error: RefCell::new(None),
        settings_warning: RefCell::new(settings_warning.then_some(SettingsWarning::Read)),
        settings_notice: column(6),
        preferences: RefCell::new(preferences),
        capabilities: RefCell::default(),
        preference_revision: Cell::new(0),
        search_task: RefCell::default(),
        people_task: RefCell::default(),
        people_results: RefCell::default(),
        load_task: RefCell::default(),
        watch_task: RefCell::default(),
        watch_feedback: RefCell::default(),
        episode_task: RefCell::default(),
        personal_reads: RefCell::default(),
        playable_detail: RefCell::default(),
        play_button: RefCell::default(),
        episodes: RefCell::default(),
        season_panel: RefCell::default(),
        season_credits: RefCell::default(),
        search_results: RefCell::new(gtk::glib::WeakRef::new()),
        search_notice: RefCell::default(),
        browse_paging: RefCell::default(),
        search_paging: RefCell::default(),
        browse_grid: RefCell::default(),
        search_grid: RefCell::default(),
        browse_controls: RefCell::default(),
        search_controls: RefCell::default(),
        artwork_task: RefCell::default(),
        viewport: RefCell::default(),
        viewport_pending: Cell::new(false),
        artwork_revision: Cell::new(0),
        profile: RefCell::default(),
        profile_panel: column(8),
        settings_back: Default::default(),
        settings_tab: Default::default(),
        home_dirty: Cell::new(false),
        home_retry_task: RefCell::default(),
        history: RefCell::default(),
        player: RefCell::default(),
        playback_error: RefCell::default(),
        playback_notice: label("", "muted"),
    });
    {
        let pref = app.preferences.borrow();
        let mut state = app.state.borrow_mut();
        state.library = Library(
            pref.scope
                .as_ref()
                .map(|s| s.library_id.clone())
                .unwrap_or_default(),
        );
        state.source = pref.source.clone();
        if let Some(types) = &pref.types {
            state.types = [types.movie, types.series, types.episode];
        }
        if let Some(methods) = &pref.methods {
            state.methods = [methods.text, methods.fuzzy, methods.semantic];
            state.title_only = methods.title_only;
        }
    }
    accessible_label(&app.profile_panel, "Profile");
    app.install_settings(&pages);
    app.watch_viewport(&app.page.vadjustment());
    app.watch_viewport(&app.page.hadjustment());
    let weak = Rc::downgrade(&app);
    app.page
        .hadjustment()
        .connect_page_size_notify(move |across| {
            if let Some(app) = weak.upgrade() {
                app.fit(across.page_size());
            }
        });
    app.reload();
    app.start_pulses();
    app.bind_navigation(&root);
    // Keep state for the lifetime of the root without retaining it from child callbacks.
    root.connect_destroy(move |_| {
        app.stop_playback("app_disposed");
        app.cancel_load();
        app.cancel_search();
        app.profile.borrow_mut().cancel();
        if let Ok(client) = &app.client {
            client.cancel_all();
        }
        app.generation.advance();
    });
    toasts.set_child(Some(&pages));
    toasts
}

pub fn label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .halign(gtk::Align::Start)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .css_classes([class])
        .build()
}
/// A large dot icon over one plain sentence.
pub fn empty(icon: &str, text: &str) -> gtk::Box {
    let status = column(16);
    status.set_halign(gtk::Align::Center);
    status.set_margin_top(56);
    status.append(&dots::Icon::new(icon, 96));
    let text = label(text, "row-heading");
    text.set_halign(gtk::Align::Center);
    text.set_justify(gtk::Justification::Center);
    status.append(&text);
    status
}
fn shelf_row() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    row.set_margin_start(SHELF_EDGE);
    row.set_margin_end(SHELF_EDGE);
    row.set_margin_top(8);
    row.set_margin_bottom(10);
    row
}
pub fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}
pub fn flow() -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(12)
        .row_spacing(8)
        .min_children_per_line(1)
        .max_children_per_line(8)
        .halign(gtk::Align::Start)
        .build()
}
pub fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn capture_item_description(item_id: &str) -> Option<String> {
    if std::env::var("SCREENROOM_E2E_ACCESSIBILITY_IDS")
        .ok()
        .as_deref()
        != Some("1")
    {
        return None;
    }
    Some(format!("screenroom-item:{item_id}"))
}

pub fn accessible_label(widget: &impl IsA<gtk::Widget>, title: &str) {
    let title = title.to_owned();
    widget
        .as_ref()
        .update_property(&[gtk::accessible::Property::Label(&title)]);
    widget.as_ref().connect_map(move |widget| {
        widget.update_property(&[gtk::accessible::Property::Label(&title)]);
    });
}

pub(crate) fn labelled_by(widget: &impl IsA<gtk::Widget>, label: &gtk::Label) {
    widget
        .as_ref()
        .update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
}

fn brand() -> gtk::Image {
    let bytes = gtk::glib::Bytes::from_static(include_bytes!(
        "../data/icons/hicolor/128x128/apps/tv.screenroom.png"
    ));
    let icon = gtk::gdk::Texture::from_bytes(&bytes).expect("bundled Screenroom icon");
    gtk::Image::builder()
        .paintable(&icon)
        .pixel_size(40)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
}

fn titlebar(row: &gtk::Box) -> gtk::WindowHandle {
    let controls = gtk::WindowControls::new(gtk::PackType::End);
    controls.set_hexpand(row.has_css_class("breadcrumbs"));
    controls.set_halign(gtk::Align::End);
    row.append(&controls);
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(row));
    handle
}

impl App {
    pub fn stop_playback(&self, reason: &str) {
        if let Some(player) = self.player.borrow().as_ref() {
            player.close(reason);
        }
    }
    pub fn clear_profile_views(self: &Rc<Self>) {
        self.cancel_load();
        self.cancel_search();
        self.generation.advance();
        if let Ok(client) = &self.client {
            client.invalidate_reads();
        }
        self.history.borrow_mut().clear();
        self.home_dirty.set(true);
        self.browse_paging.replace(crate::paging::Paging::default());
        self.search_paging.replace(crate::paging::Paging::default());
        self.state.borrow_mut().result_ids.clear();
        self.state.borrow_mut().people = Default::default();
        self.state.borrow_mut().person = None;
        catalog::install(catalog::Catalog {
            libraries: catalog::libraries(),
            ..Default::default()
        });
        self.playback_error.replace(None);
        self.playback_notice.set_text("");
        self.error.replace(None);
        self.loading.set(true);
        self.render_page();
    }
    fn remember(&self) {
        if self.loading.get() || self.error.borrow().is_some() {
            return;
        }
        let data = catalog::snapshot();
        let focus = self.focus_name();
        let mut browse = self.browse_paging.borrow().clone();
        let mut search = self.search_paging.borrow().clone();
        browse.busy = false;
        search.busy = false;
        let mut history = self.history.borrow_mut();
        history.push_back(HistoryEntry {
            dirty: false,
            scope: self.scope(),
            state: self.state.borrow().clone(),
            catalog: data,
            browse,
            search,
            scroll: self.page.vadjustment().value(),
            sidebar_scroll: self.sidebar.vadjustment().value(),
            shelves: self
                .shelves()
                .into_iter()
                .map(|row| (row.widget_name().to_string(), row.hadjustment().value()))
                .collect(),
            focus,
        });
        while history.len() > 8 {
            history.pop_front();
        }
    }
    fn back(self: &Rc<Self>) {
        let selected = self
            .state
            .borrow()
            .season_selection(&catalog::catalog())
            .map(|i| i.id.clone());
        if self
            .season_panel
            .borrow()
            .upgrade()
            .is_some_and(|panel| panel.is_mapped())
            && let Some(selected) = selected
        {
            self.deselect_episode(&selected);
            return;
        }
        self.back_history();
    }
    fn back_history(self: &Rc<Self>) {
        let Some(entry) = self.history.borrow_mut().pop_back() else {
            return;
        };
        self.stop_playback("navigation");
        self.cancel_load();
        self.cancel_search();
        self.suspend_profile();
        self.generation.advance();
        self.loading.set(false);
        self.error.replace(None);
        self.state.borrow_mut().restore(entry.state);
        self.browse_paging.replace(entry.browse);
        self.search_paging.replace(entry.search);
        catalog::install(entry.catalog);
        if entry.dirty || self.home_dirty.get() && self.state.borrow().screen == Screen::Home {
            self.reload();
        } else {
            self.render();
            self.request_artwork();
        }
        let frames = Cell::new(0);
        let generation = self.generation.get();
        let weak = Rc::downgrade(self);
        self.page.add_tick_callback(move |page, _| {
            let Some(app) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            if !app.generation.is_current(generation) {
                return gtk::glib::ControlFlow::Break;
            }
            if app.loading.get() {
                return gtk::glib::ControlFlow::Continue;
            }
            frames.set(frames.get() + 1);
            if frames.get() > 2 {
                app.restore_focus(&entry.focus);
                return gtk::glib::ControlFlow::Break;
            }
            if frames.get() < 2 {
                return gtk::glib::ControlFlow::Continue;
            }
            for row in app.shelves() {
                if let Some((_, offset)) = entry
                    .shelves
                    .iter()
                    .find(|(name, _)| row.widget_name() == name.as_str())
                {
                    row.hadjustment().set_value(*offset);
                }
            }
            app.sidebar.vadjustment().set_value(entry.sidebar_scroll);
            page.vadjustment().set_value(entry.scroll);
            gtk::glib::ControlFlow::Continue
        });
        if should_resume_search(&self.state.borrow()) && self.state.borrow().search_pending {
            self.request_search();
        }
    }
    fn deselect_episode(self: &Rc<Self>, selected: &str) {
        self.state.borrow_mut().detail = None;
        self.select_episode(Some(selected));
    }
    fn select_episode(self: &Rc<Self>, return_to: Option<&str>) {
        // The season, its page cursor and profile are unchanged.
        self.watch_task.borrow_mut().cancel_plan();
        if let Some(task) = self.episode_task.take() {
            task.abort();
        }
        if !self.watch_task.borrow().busy() {
            self.playback_notice.set_text("");
        }
        self.playback_error.take();
        let Some(panel) = self.season_panel.borrow().upgrade() else {
            return;
        };
        let Some(credits) = self.season_credits.borrow().upgrade() else {
            return;
        };
        let Some(list) = self.episodes.borrow().upgrade() else {
            return;
        };
        let items = catalog::catalog();
        let state = self.state.borrow();
        let selected = state.season_selection(&items);
        self.fill_season_panel(&panel, &credits, &items);
        let selected_name = selected.map(|item| format!("title-{}", item.id));
        let mut row = list.first_child();
        while let Some(widget) = row {
            if let Some(card) = widget.first_child().and_downcast::<gtk::Button>() {
                Self::highlight_episode(
                    &card,
                    selected_name.as_deref().unwrap_or("season-overview")
                        == card.widget_name().as_str(),
                );
            }
            row = widget.next_sibling();
        }
        drop(state);
        self.update_page_controls(false);
        if let Some(id) = return_to {
            navigation::focus_episode(&list, id);
        } else {
            self.focus_content();
        }
        self.update_viewport();
    }
    fn episode_credits(self: &Rc<Self>, detail: &gtk::Box, id: String) {
        if let Some(task) = self.episode_task.take() {
            task.abort();
        }
        let waiting = dots::Loading::new(Shape::People);
        detail.append(&waiting);
        let generation = self.generation.get();
        let scope = self.scope();
        let client = self.client.clone();
        let task = crate::backend::runtime()
            .spawn(async move { crate::backend::credits(client?, id, scope).await });
        let task_id = task.id();
        self.episode_task.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        let detail = detail.downgrade();
        gtk::glib::spawn_future_local(async move {
            let result = task.await;
            let Some(app) = weak
                .upgrade()
                .filter(|app| app.generation.is_current(generation))
            else {
                return;
            };
            let Some(detail) = detail.upgrade() else {
                return;
            };
            if app
                .episode_task
                .borrow()
                .as_ref()
                .is_none_or(|task| task.id() != task_id)
            {
                return;
            }
            app.episode_task.take();
            detail.remove(&waiting);
            let Ok(Ok(credits)) = result else {
                detail.append(&app.button("Retry loading credits", |app| app.render_page()));
                return;
            };
            app.append_credits(&detail, &credits);
            app.update_viewport();
        });
    }
    fn refresh_personal(self: &Rc<Self>, id: String) {
        if self.watch_task.borrow().dispatched() {
            return;
        }
        let generation = self.generation.get();
        let scope = self.scope();
        // Later playback notices can invalidate pending catalog reads.
        let request = (self.session.client(true), id.clone(), scope.clone());
        let task = crate::backend::runtime().spawn(async move {
            let (client, id, scope) = request;
            client?.get_item(id, scope).await
        });
        let task_id = task.id();
        self.personal_reads
            .borrow_mut()
            .track(id.clone(), task.abort_handle());
        let weak = Rc::downgrade(self);
        gtk::glib::spawn_future_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else { return };
            if !app.generation.is_current(generation)
                || app.scope() != scope
                || !app.personal_reads.borrow_mut().finish(&id, task_id)
            {
                return;
            }
            let Ok(Ok(fresh)) = result else {
                app.playback_notice
                    .set_text("Couldn’t refresh watched status. Reopen the title to retry.");
                return;
            };
            if fresh.id != id {
                return;
            }
            for entry in app
                .history
                .borrow_mut()
                .iter_mut()
                .filter(|e| e.scope == scope)
            {
                entry.catalog.update_personal(&fresh);
            }
            let Some(item) = catalog::update_personal(&fresh) else {
                return;
            };
            if item.kind == Kind::Episode {
                app.refresh_episode_card(&item.id);
                app.update_viewport();
            }
            if app.state.borrow().detail.as_ref() != Some(&id) {
                return;
            }
            let Some(detail) = app.playable_detail.borrow().upgrade() else {
                return;
            };
            let Some(old) = detail.first_child() else {
                return;
            };
            let scroll = app.page.vadjustment().value();
            let focused = detail
                .root()
                .and_then(|root| root.focus())
                .is_some_and(|focus| focus.is_ancestor(&old));
            let header = app.detail_header(&item);
            detail.prepend(&header);
            if let Some(primary) = app.play_button.borrow().upgrade() {
                if focused {
                    navigation::focus_without_scroll(primary.upcast_ref());
                }
                if let Some(player) = app.player.borrow().as_ref() {
                    player.replace_return_focus(&old, primary.upcast_ref());
                }
            }
            detail.remove(&old);
            app.page.vadjustment().set_value(scroll);
            app.update_viewport();
        });
    }
    fn play_item(self: &Rc<Self>, id: String, title: String, beginning: bool) {
        if self.watch_task.borrow().busy() {
            self.playback_notice
                .set_text("Wait for the update to finish before playing.");
            self.playback_notice.set_visible(true);
            return;
        }
        self.stop_playback("replacement");
        self.player.borrow_mut().take();
        let Ok(client) = self.session.client(false) else {
            return;
        };
        let Some(parent) = self.page.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let Some(pages) = self.pages.upgrade() else {
            return;
        };
        let weak = Rc::downgrade(self);
        let generation = self.generation.get();
        let item = catalog::catalog().into_iter().find(|item| item.id == id);
        let saved = weak.clone();
        let played = id.clone();
        let played_scope = self.scope();
        let mut start = crate::playback::Start {
            beginning,
            progress: item.as_ref().and_then(|i| self.resume_progress(i)),
            runtime_ms: item.as_ref().and_then(|i| i.runtime_ms),
            next: None,
            next_client: self.session.client(true).ok(),
            on_saved: Some(Box::new(move || {
                if let Some(app) = saved.upgrade().filter(|app| {
                    app.generation.is_current(generation) && app.scope() == played_scope
                }) {
                    app.refresh_personal(played.clone());
                }
            })),
        };
        if self.session.autoplay() && item.is_some_and(|i| i.kind == Kind::Episode) {
            let weak = weak.clone();
            start.next = Some(Box::new(move |next| {
                let Some(app) = weak
                    .upgrade()
                    .filter(|app| app.generation.is_current(generation))
                else {
                    return;
                };
                let same_season = next.parent_id.is_some()
                    && app.state.borrow().path.last() == next.parent_id.as_ref();
                let id = next.id.clone();
                let title = next.title.clone();
                catalog::merge_items(vec![next]);
                app.state.borrow_mut().detail = Some(id.clone());
                if same_season && app.browse_paging.borrow().ids.contains(&id) {
                    app.select_episode(None);
                } else {
                    app.reload();
                }
                app.play_item(id, title, false);
            }));
        }
        self.playback_notice.set_text("");
        match crate::playback::Player::open(
            &parent,
            &pages,
            client,
            id,
            &title,
            self.scope(),
            start,
            move |message| {
                if let Some(app) = weak
                    .upgrade()
                    .filter(|app| app.generation.is_current(generation))
                {
                    app.home_dirty.set(true);
                    if let Ok(catalog) = &app.client {
                        catalog.invalidate_reads();
                    }
                    app.playback_notice.set_text(message);
                    app.playback_notice.set_visible(!message.is_empty());
                    if app.pages.upgrade().is_some_and(|pages| {
                        pages.visible_child_name().as_deref() == Some("catalog")
                    }) && app.page.root().is_some_and(|root| root.focus().is_none())
                    {
                        app.focus_content();
                    }
                }
            },
        ) {
            Ok(player) => {
                self.player.replace(Some(player));
                self.playback_error.replace(None);
            }
            Err(message) => {
                self.playback_error.replace(Some(message.into()));
                self.render_page();
            }
        }
    }
    fn cancel_load(&self) {
        self.personal_reads.borrow_mut().cancel();
        if let Some(task) = self.episode_task.take() {
            task.abort();
        }
        self.watch_task.borrow_mut().cancel();
        self.watch_feedback.take();
        if let Some(task) = self.load_task.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.home_retry_task.borrow_mut().take() {
            task.abort();
        }
    }
    pub fn reload(self: &Rc<Self>) {
        self.suspend_profile();
        self.reload_catalog();
    }
    pub fn reload_catalog(self: &Rc<Self>) {
        self.cancel_load();
        self.cancel_search();
        if self.home_dirty.get()
            && let Ok(client) = &self.client
        {
            client.invalidate_reads();
        }
        self.browse_paging.replace(crate::paging::Paging::default());
        self.generation.advance();
        let generation = self.generation.get();
        self.loading.set(true);
        self.error.replace(None);
        self.render();
        let client = self.client.clone();
        let (scope, screen, target, detail, category) = {
            let state = self.state.borrow();
            (
                self.scope(),
                state.screen,
                state.detail.clone().or_else(|| state.path.last().cloned()),
                state.detail.is_some(),
                state.category,
            )
        };
        let task = crate::backend::runtime().spawn(async move {
            crate::backend::load(client?, scope, screen, target, detail, category).await
        });
        self.load_task.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        gtk::glib::MainContext::default().spawn_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else {
                return;
            };
            if !app.generation.is_current(generation) {
                return;
            }
            app.load_task.borrow_mut().take();
            app.loading.set(false);
            match result {
                Ok(Ok(snapshot)) => {
                    app.state
                        .borrow_mut()
                        .resolve_episode(&snapshot.catalog.items);
                    let state = app.state.borrow();
                    let ids = if let Some(parent) = state.path.last() {
                        snapshot.catalog.children.get(parent)
                    } else {
                        snapshot.catalog.members.get(&state.library.id())
                    }
                    .cloned()
                    .unwrap_or_default();
                    let accepted = app.browse_paging.borrow_mut().accept(ids, snapshot.next);
                    drop(state);
                    if accepted.is_err() {
                        eprintln!("Catalog page exceeded the item limit");
                        app.error.replace(Some(app.load_copy().1.into()));
                        app.render();
                        return;
                    }
                    catalog::install(snapshot.catalog);
                    if screen == Screen::Home && !detail {
                        app.home_dirty.set(false);
                    }
                    crate::assets::install(snapshot.art);
                    app.capabilities.replace(snapshot.capabilities);
                    app.state
                        .borrow_mut()
                        .apply_capabilities(&app.capabilities.borrow());
                }
                Ok(Err(error)) => {
                    eprintln!("Catalog read failed: {error}");
                    app.error.replace(Some(app.load_copy().1.into()));
                }
                Err(error) => {
                    eprintln!("Catalog task failed: {error}");
                    app.error.replace(Some(app.load_copy().1.into()));
                }
            }
            app.render();
            app.focus_content();
            app.request_artwork();
            if should_resume_search(&app.state.borrow()) {
                app.request_search();
            }
        });
    }
    pub fn cancel_artwork(&self) {
        self.artwork_revision.set(self.artwork_revision.get() + 1);
        self.viewport.borrow_mut().take();
        if let Some(task) = self.artwork_task.borrow_mut().take() {
            task.abort();
        }
    }
    fn watch_viewport(self: &Rc<Self>, adjustment: &gtk::Adjustment) {
        let weak = Rc::downgrade(self);
        adjustment.connect_value_changed(move |_| {
            if let Some(app) = weak.upgrade() {
                app.update_viewport();
            }
        });
        let weak = Rc::downgrade(self);
        adjustment.connect_page_size_notify(move |_| {
            if let Some(app) = weak.upgrade() {
                app.update_viewport();
            }
        });
    }
    /// Redraws the page when the window has grown or shrunk enough for another size of card.
    fn fit(self: &Rc<Self>, width: f64) {
        if !poster::fit(width) {
            return;
        }
        let weak = Rc::downgrade(self);
        // The page cannot change while it is being laid out.
        gtk::glib::idle_add_local_once(move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            if app.loading.get() || app.error.borrow().is_some() {
                app.render_page();
                return;
            }
            let focus = app.focus_name();
            app.render_page();
            app.request_artwork();
            let frames = Cell::new(0);
            let generation = app.generation.get();
            let weak = Rc::downgrade(&app);
            app.page.add_tick_callback(move |_, _| {
                let Some(app) = weak.upgrade() else {
                    return gtk::glib::ControlFlow::Break;
                };
                if !app.generation.is_current(generation) {
                    return gtk::glib::ControlFlow::Break;
                }
                frames.set(frames.get() + 1);
                if frames.get() < 3 {
                    return gtk::glib::ControlFlow::Continue;
                }
                app.restore_focus(&focus);
                gtk::glib::ControlFlow::Break
            });
        });
    }
    fn update_viewport(self: &Rc<Self>) {
        if self.viewport.borrow().is_none() || self.viewport_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
            if let Some(app) = weak.upgrade() {
                app.viewport_pending.set(false);
                if let Some(viewport) = app.viewport.borrow().as_ref() {
                    let _ = viewport.send(poster::nearby(&app.page));
                }
            }
        });
    }
    pub fn request_artwork(self: &Rc<Self>) {
        self.cancel_artwork();
        let revision = self.artwork_revision.get();
        let Ok(client) = self.client.clone() else {
            return;
        };
        let (viewport, pictures) = tokio::sync::watch::channel(Vec::new());
        self.viewport.replace(Some(viewport));
        self.update_viewport();
        let (sender, mut receiver) = tokio::sync::mpsc::channel(1);
        let task = crate::backend::runtime()
            .spawn(crate::backend::visible_artwork(client, pictures, sender));
        self.artwork_task.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        gtk::glib::MainContext::default().spawn_local(async move {
            while let Some(art) = receiver.recv().await {
                let Some(app) = weak.upgrade() else {
                    break;
                };
                if app.artwork_revision.get() != revision {
                    break;
                }
                crate::assets::merge(art);
            }
        });
    }
    pub fn page_controls(self: &Rc<Self>, search: bool) -> gtk::Box {
        let controls = column(8);
        controls.set_halign(gtk::Align::Center);
        controls.append(&label("", "muted"));
        controls.append(&self.button("Load more", move |app| {
            if search {
                app.request_search_more();
            } else {
                app.load_more();
            }
        }));
        controls.append(&dots::Activity::new());
        controls.append(&dots::Icon::new("error", 30));
        if search {
            self.search_controls.replace(controls.downgrade());
        } else {
            self.browse_controls.replace(controls.downgrade());
        }
        self.update_page_controls(search);
        controls
    }
    pub fn update_page_controls(self: &Rc<Self>, search: bool) {
        let weak = if search {
            &self.search_controls
        } else {
            &self.browse_controls
        };
        let Some(controls) = weak.borrow().upgrade() else {
            return;
        };
        let paging = if search {
            self.search_paging.borrow()
        } else {
            self.browse_paging.borrow()
        };
        let Some(status) = controls.first_child().and_downcast::<gtk::Label>() else {
            return;
        };
        let Some(button) = status.next_sibling().and_downcast::<gtk::Button>() else {
            return;
        };
        let status_copy = match (search, paging.failed, paging.stopped) {
            (true, true, _) => "Couldn’t load more results.",
            (false, true, _) => "Couldn’t load more titles.",
            (true, _, true) => "No more results could be loaded. Try a narrower search.",
            (false, _, true) => "No more titles could be loaded.",
            _ => "",
        };
        status.set_text(status_copy);
        if let Some(activity) = button.next_sibling() {
            activity.set_visible(paging.busy);
        }
        if let Some(error) = controls.last_child() {
            error.set_visible(paging.failed);
        }
        button.add_css_class("load-more");
        status.set_visible(paging.failed || paging.stopped);
        button.set_label(if paging.failed {
            "Retry loading more"
        } else if paging.busy {
            "Loading more…"
        } else {
            "Load more"
        });
        button.set_visible(!paging.next.is_empty());
    }
    fn load_more(self: &Rc<Self>) {
        let Some(token) = self.browse_paging.borrow_mut().begin() else {
            return;
        };
        let generation = self.generation.get();
        let parent = self.state.borrow().path.last().cloned();
        let category = self.state.borrow().category;
        let scope = self.scope();
        let client = self.client.clone();
        self.update_page_controls(false);
        let task = crate::backend::runtime().spawn(async move {
            crate::backend::browse_page(client?, scope, parent, token, category).await
        });
        self.load_task.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        gtk::glib::MainContext::default().spawn_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else {
                return;
            };
            if !app.generation.is_current(generation) {
                return;
            }
            match result {
                Ok(Ok(page)) => {
                    let accepted = app.browse_paging.borrow_mut().accept(
                        page.items.iter().map(|i| i.id.clone()),
                        page.next_page_token,
                    );
                    if let Ok(ids) = accepted {
                        let state = app.state.borrow();
                        catalog::append_page(
                            &state.library.id(),
                            state.path.last().map(String::as_str),
                            ids.clone(),
                            page.items,
                        );
                        drop(state);
                        if app
                            .browse_grid
                            .borrow()
                            .upgrade()
                            .is_some_and(|grid| grid.first_child().is_none())
                        {
                            app.render_page();
                            app.focus_content();
                        } else {
                            app.append_cards(false, &ids);
                        }
                        app.request_artwork();
                    }
                }
                _ => app.browse_paging.borrow_mut().fail(),
            }
            app.update_page_controls(false);
        });
    }
    pub fn append_cards(self: &Rc<Self>, search: bool, ids: &[String]) {
        if !search && let Some(list) = self.episodes.borrow().upgrade() {
            let items = catalog::catalog();
            for id in ids {
                if let Some(index) = items.iter().position(|i| &i.id == id) {
                    if items[index].kind == Kind::Season {
                        list.append(&self.card(&items, index, None));
                    } else {
                        list.append(&self.episode_row(&items, index, false));
                    }
                }
            }
            return;
        }
        let weak = if search {
            &self.search_grid
        } else {
            &self.browse_grid
        };
        if let Some(grid) = weak.borrow().upgrade() {
            let mut follow = self
                .page
                .root()
                .and_then(|root| root.focus())
                .is_some_and(|widget| widget.has_css_class("load-more"));
            let items = catalog::catalog();
            for id in ids {
                if let Some(index) = items.iter().position(|i| &i.id == id) {
                    let card = self.card(&items, index, None);
                    card.set_halign(gtk::Align::Start);
                    grid.insert(&card, -1);
                    if follow {
                        follow = false;
                        navigation::focus_after_layout(card.upcast_ref());
                    }
                }
            }
        }
    }
    pub fn scope(&self) -> screenroom_client_core::SourceLibraryScope {
        screenroom_client_core::SourceLibraryScope {
            source_id: self
                .preferences
                .borrow()
                .scope
                .as_ref()
                .map(|s| s.source_id.clone())
                .unwrap_or_default(),
            library_id: self.state.borrow().library.id(),
        }
    }
    pub fn retry_home(self: &Rc<Self>) {
        if self.home_retry_task.borrow().is_some() {
            return;
        }
        let Ok(client) = self.client.clone() else {
            return;
        };
        let generation = self.generation.get();
        let scope = self.scope();
        let task = crate::backend::runtime().spawn(crate::backend::operation(async move {
            client.invalidate_reads();
            client.get_home(scope).await
        }));
        self.home_retry_task.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        gtk::glib::MainContext::default().spawn_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else {
                return;
            };
            if !app.generation.is_current(generation) {
                return;
            }
            app.home_retry_task.borrow_mut().take();
            match result {
                Ok(Ok(rows)) => {
                    app.home_dirty.set(false);
                    catalog::replace_home(&app.state.borrow().library.id(), rows);
                    let scroll = app.page.vadjustment().value();
                    app.render_page();
                    app.page.vadjustment().set_value(scroll);
                    app.request_artwork();
                }
                Ok(Err(error)) => eprintln!("Home retry failed: {error}"),
                Err(error) => eprintln!("Home retry task failed: {error}"),
            }
        });
    }
    pub fn save_preferences(self: &Rc<Self>) {
        let mut preferences = self.preferences.borrow().clone();
        self.preference_revision
            .set(self.preference_revision.get() + 1);
        {
            let state = self.state.borrow();
            preferences.types = Some(screenroom_client_core::SearchTypes {
                movie: state.types[0],
                series: state.types[1],
                episode: state.types[2],
            });
            preferences.methods = Some(screenroom_client_core::SearchMethods {
                text: state.methods[0],
                fuzzy: state.methods[1],
                semantic: state.methods[2],
                title_only: state.title_only,
            });
            preferences.source = state.source.clone();
            preferences.scope = Some(self.scope());
        }
        match screenroom_client_core::validate_settings(preferences) {
            Ok(preferences) => {
                self.preferences.replace(preferences);
                self.persist_preferences();
            }
            Err(error) => {
                eprintln!("Invalid local settings: {error}");
                self.settings_warning
                    .replace(Some(SettingsWarning::Invalid));
                self.render_settings_notice();
            }
        }
    }
    fn persist_preferences(self: &Rc<Self>) {
        self.settings_warning.replace(
            crate::settings::save(self.session.origin(), self.preferences.borrow().clone())
                .err()
                .map(|error| {
                    eprintln!("Local settings not saved: {error}");
                    SettingsWarning::Save
                }),
        );
        self.render_settings_notice();
    }
    fn render_settings_notice(self: &Rc<Self>) {
        clear(&self.settings_notice);
        self.settings_notice
            .set_visible(self.settings_warning.borrow().is_some());
        if let Some(warning) = self.settings_warning.borrow().as_ref() {
            let (warning, action) = match warning {
                SettingsWarning::Read => (
                    "Couldn’t read saved settings. Screenroom is using its defaults.",
                    Some("Save default settings"),
                ),
                SettingsWarning::Invalid => (
                    "These settings aren’t available. Try a different selection.",
                    None,
                ),
                SettingsWarning::Save => (
                    "Couldn’t save settings. Your choices still apply until you close Screenroom.",
                    Some("Retry saving settings"),
                ),
            };
            let message = label(warning, "muted");
            message.set_accessible_role(gtk::AccessibleRole::Alert);
            self.settings_notice.append(&message);
            if let Some(action) = action {
                let retry = self.button(action, |app| {
                    app.persist_preferences();
                    if app.settings_warning.borrow().is_some() {
                        if let Some(retry) = app.settings_notice.last_child() {
                            retry.grab_focus();
                        }
                    } else if let Some(back) = app.settings_back.upgrade() {
                        back.grab_focus();
                    }
                });
                retry.update_property(&[gtk::accessible::Property::Description(warning)]);
                self.settings_notice.append(&retry);
            }
        }
    }
    pub fn button(
        self: &Rc<Self>,
        title: &str,
        action: impl Fn(&Rc<Self>) + 'static,
    ) -> gtk::Button {
        let button = gtk::Button::with_label(title);
        button.set_widget_name(&format!("action-{title}"));
        if let Some(label) = button.child().and_downcast::<gtk::Label>() {
            label.set_wrap(true);
            label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        }
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |button| {
            if let Some(app) = weak.upgrade() {
                if button.has_css_class("poster-card") || button.has_css_class("person") {
                    button.grab_focus();
                }
                action(&app);
            }
        });
        button
    }
    pub fn render(self: &Rc<Self>) {
        self.render_sidebar();
        self.render_page();
    }
    pub fn navigate(self: &Rc<Self>, screen: Screen, library: Library) {
        self.navigate_category(screen, library, None);
    }
    fn navigate_category(
        self: &Rc<Self>,
        screen: Screen,
        library: Library,
        category: Option<Kind>,
    ) {
        if self.current_destination(screen, &library) && self.state.borrow().category == category {
            self.focus_content();
            self.page.vadjustment().set_value(0.);
            return;
        }
        self.remember();
        self.stop_playback("navigation");
        self.state.borrow_mut().navigate(screen, library);
        self.state.borrow_mut().category = category;
        self.save_preferences();
        self.reload();
    }
    fn current_destination(&self, screen: Screen, library: &Library) -> bool {
        let here = self.state.borrow();
        here.screen == screen
            && here.library == *library
            && here.path.is_empty()
            && here.detail.is_none()
            && !self.loading.get()
            && self.error.borrow().is_none()
    }
    fn render_sidebar(self: &Rc<Self>) {
        let state = self.state.borrow();
        let expanded = state.expanded;
        self.sidebar
            .set_width_request(if expanded { 288 } else { 92 });
        let content = column(8);
        content.add_css_class("rail");
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(8);
        content.set_margin_end(8);
        let toggle = self.button(
            if expanded {
                "Collapse sidebar"
            } else {
                "Expand sidebar"
            },
            move |app| app.set_sidebar(!expanded, "rail-toggle"),
        );
        toggle.set_widget_name("rail-toggle");
        let toggle_content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        toggle_content.set_halign(gtk::Align::Center);
        toggle_content.append(&brand());
        if expanded {
            let name = label("Screenroom", "row-heading");
            name.set_hexpand(true);
            toggle_content.set_halign(gtk::Align::Fill);
            toggle_content.append(&name);
            toggle_content.append(&gtk::Image::from_icon_name("sidebar-show-symbolic"));
        } else {
            toggle_content.set_orientation(gtk::Orientation::Vertical);
            toggle_content.set_spacing(4);
            let caption = label("Menu", "rail-caption");
            caption.set_halign(gtk::Align::Center);
            toggle_content.append(&caption);
        }
        toggle.set_tooltip_text(Some(if expanded {
            "Collapse sidebar"
        } else {
            "Expand sidebar"
        }));
        toggle.set_child(Some(&toggle_content));
        toggle.reset_relation(gtk::AccessibleRelation::LabelledBy);
        accessible_label(
            &toggle,
            if expanded {
                "Collapse sidebar"
            } else {
                "Expand sidebar"
            },
        );
        toggle.add_css_class("rail-toggle");
        content.append(&toggle);
        let navigation = [
            ("Home", "go-home-symbolic", Screen::Home, None),
            ("Search", "system-search-symbolic", Screen::Search, None),
            ("Movies", "movies", Screen::Browse, Some(Kind::Movie)),
            ("Shows", "shows", Screen::Browse, Some(Kind::Series)),
            (
                "Collections",
                "collections",
                Screen::Browse,
                Some(Kind::Collection),
            ),
            ("Libraries", "libraries", Screen::Browse, None),
        ];
        for (index, (title, icon, screen, category)) in navigation.into_iter().enumerate() {
            if index == 2 {
                content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            let library = if screen == Screen::Search {
                state.library.clone()
            } else {
                Library::default()
            };
            let target = library.clone();
            let button = self.button(title, move |app| {
                if screen == Screen::Search {
                    if app.current_destination(screen, &target) {
                        app.focus_content();
                        return;
                    }
                    app.remember();
                    app.state.borrow_mut().fresh_search(target.clone());
                    app.state
                        .borrow_mut()
                        .apply_capabilities(&app.capabilities.borrow());
                    if app.loading.get() || app.error.borrow().is_some() {
                        app.reload();
                    } else {
                        app.suspend_profile();
                        app.cancel_load();
                        app.cancel_search();
                        app.generation.advance();
                        app.browse_paging.replace(crate::paging::Paging::default());
                        app.search_paging.replace(crate::paging::Paging::default());
                        app.render();
                        app.focus_content();
                    }
                } else {
                    app.navigate_category(screen, target.clone(), category);
                }
            });
            button.set_tooltip_text(Some(title));
            button.set_widget_name(&format!("destination-{index}"));
            let line = if expanded {
                gtk::Box::new(gtk::Orientation::Horizontal, 12)
            } else {
                column(4)
            };
            line.append(&dots::Icon::new(icon, 23));
            let nav_label = label(
                title,
                if expanded {
                    "nav-label"
                } else {
                    "rail-caption"
                },
            );
            line.append(&nav_label);
            if !expanded {
                nav_label.set_halign(gtk::Align::Center);
            }
            button.set_child(Some(&line));
            labelled_by(&button, &nav_label);
            accessible_label(&button, title);
            button.add_css_class("nav-button");
            if state.screen == screen && state.category == category {
                button.add_css_class("selected");
                button.update_property(&[gtk::accessible::Property::Description("Current page")]);
            }
            content.append(&button);
        }
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        {
            let profile = self.button("Settings", App::open_settings);
            let line = if expanded {
                gtk::Box::new(gtk::Orientation::Horizontal, 12)
            } else {
                column(4)
            };
            let icon = dots::Icon::new("settings", 26);
            line.append(&icon);
            let caption = label(
                "Settings",
                if expanded {
                    "nav-label"
                } else {
                    "rail-caption"
                },
            );
            caption.set_halign(gtk::Align::Center);
            line.append(&caption);
            profile.set_child(Some(&line));
            labelled_by(&profile, &caption);
            profile.set_widget_name("settings");
            profile.add_css_class("nav-button");
            accessible_label(&profile, "Settings");
            content.append(&profile);
        }
        if expanded {
            let refresh = self.button("Refresh", |app| {
                app.cancel_load();
                app.cancel_search();
                if let Ok(client) = &app.client {
                    client.invalidate_reads();
                }
                app.reload();
            });
            refresh.set_widget_name("refresh");
            content.append(&refresh);
        }
        self.sidebar.set_child(Some(&content));
    }
    fn leave_settings(self: &Rc<Self>) {
        if self.profile.borrow().changing() {
            return;
        }
        self.suspend_profile();
        if let Some(pages) = self.pages.upgrade() {
            pages.set_visible_child_name("catalog");
            self.restore_focus("settings");
        }
    }
    fn install_settings(self: &Rc<Self>, pages: &gtk::Stack) {
        let page = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        page.add_css_class("screenroom");
        page.add_css_class("settings-page");
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 32);
        body.set_margin_top(32);
        body.set_margin_bottom(32);
        body.set_margin_start(24);
        body.set_margin_end(24);
        let rail = column(12);
        rail.set_width_request(220);
        let back = self.button("Back", |app| app.leave_settings());
        self.settings_back.set(Some(&back));
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        head.append(&dots::Icon::new("back", 24));
        let back_label = gtk::Label::new(Some("Back"));
        head.append(&back_label);
        back.set_child(Some(&head));
        labelled_by(&back, &back_label);
        accessible_label(&back, "Back");
        rail.append(&label("Settings", "heading"));
        rail.append(&back);
        body.append(&rail);
        let content = column(16);
        content.set_hexpand(true);
        self.render_settings_notice();
        content.append(&self.settings_notice);
        content.append(&self.status);
        let sections = gtk::Stack::builder()
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();
        content.append(&sections);
        let devices = column(12);
        devices.append(&self.device_actions);
        devices.append(&self.devices);
        let weak = Rc::downgrade(self);
        devices.connect_map(move |_| {
            if let Some(app) = weak.upgrade() {
                app.list_devices();
            }
        });
        let playback = column(12);
        playback.append(&label("Video quality for this session", "row-heading"));
        let choices = flow();
        use screenroom_client_core::PlaybackQuality as Quality;
        let mut group: Option<gtk::CheckButton> = None;
        for quality in [
            Quality::Auto,
            Quality::Original,
            Quality::UltraHd,
            Quality::FullHd,
            Quality::Hd,
        ] {
            let choice = gtk::CheckButton::with_label(crate::playback::quality_name(&quality));
            if let Some(first) = &group {
                choice.set_group(Some(first));
            } else {
                group = Some(choice.clone());
            }
            let selected = quality.clone();
            choice.connect_map(move |button| {
                button.set_active(crate::playback::quality() == selected)
            });
            choice.connect_toggled(move |button| {
                if button.is_active() {
                    crate::playback::set_quality(quality.clone());
                }
            });
            choices.insert(&choice, -1);
        }
        playback.append(&choices);
        playback.append(&self.defaults_panel);
        for (title, icon, panel) in [
            ("Account", "avatar-default-symbolic", &self.account_panel),
            ("Devices", "video-display-symbolic", &devices),
            ("Playback", "media-playback-start-symbolic", &playback),
            ("Jellyfin", "network-server-symbolic", &self.profile_panel),
        ] {
            sections.add_named(panel, Some(title));
            let tab = gtk::Button::new();
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            line.append(&gtk::Image::from_icon_name(icon));
            line.append(&gtk::Label::new(Some(title)));
            tab.set_child(Some(&line));
            accessible_label(&tab, title);
            let button = tab.downgrade();
            let weak = Rc::downgrade(self);
            let highlight = move |stack: &gtk::Stack| {
                if let Some(tab) = button.upgrade() {
                    let selected = stack.visible_child_name().as_deref() == Some(title);
                    if selected {
                        tab.add_css_class("category");
                        if let Some(app) = weak.upgrade() {
                            app.settings_tab.set(Some(&tab));
                        }
                    } else {
                        tab.remove_css_class("category");
                    }
                    tab.update_state(&[gtk::accessible::State::Selected(Some(selected))]);
                }
            };
            highlight(&sections);
            sections.connect_visible_child_name_notify(highlight);
            if title == "Jellyfin" {
                tab.set_visible(
                    self.session
                        .view
                        .borrow()
                        .me
                        .as_ref()
                        .is_some_and(|m| m.admin),
                );
            }
            let stack = sections.clone();
            let weak = Rc::downgrade(self);
            tab.connect_clicked(move |_| {
                if weak
                    .upgrade()
                    .is_some_and(|app| app.profile.borrow().changing())
                {
                    return;
                }
                stack.set_visible_child_name(title);
                stack.child_focus(gtk::DirectionType::TabForward);
            });
            rail.append(&tab);
        }
        body.append(&content);
        let clamp = adw::Clamp::builder().maximum_size(920).child(&body).build();
        page.hadjustment().connect_page_size_notify(move |adj| {
            let wide = adj.page_size() >= 860.;
            body.set_orientation(if wide {
                gtk::Orientation::Horizontal
            } else {
                gtk::Orientation::Vertical
            });
            body.set_spacing(if wide { 48 } else { 16 });
        });
        page.set_child(Some(&clamp));
        pages.add_named(&page, Some("settings"));
        let back_for_right = back.clone().upcast::<gtk::Widget>();
        page.connect_map(move |_| {
            back.grab_focus();
        });
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |controller, key, _, mods| {
            use gtk::{gdk::Key, glib::Propagation};
            let Some(page) = controller.widget() else {
                return Propagation::Proceed;
            };
            let focus = page.root().and_then(|root| root.focus());
            if let Some(window) = page.root().and_downcast::<gtk::Window>() {
                window.set_focus_visible(true);
            }
            if focus
                .as_ref()
                .is_some_and(|w| w.ancestor(gtk::Entry::static_type()).is_some())
                && key != Key::Escape
            {
                return Propagation::Proceed;
            }
            if navigation::back(key, mods) {
                if let Some(app) = weak.upgrade() {
                    app.leave_settings();
                }
            } else if key == Key::Left {
                if let Some(back) = weak.upgrade().and_then(|app| app.settings_back.upgrade()) {
                    back.grab_focus();
                }
            } else if key == Key::Right
                && focus
                    .as_ref()
                    .is_some_and(|w| w.is_ancestor(&rail) && w != &back_for_right)
            {
                if let Some(widget) = focus {
                    widget.activate();
                }
            } else if matches!(key, Key::Up | Key::Down | Key::Right) {
                page.child_focus(if key == Key::Up {
                    gtk::DirectionType::TabBackward
                } else {
                    gtk::DirectionType::TabForward
                });
            } else if navigation::select(key) {
                if let Some(widget) = focus {
                    widget.activate();
                }
            } else {
                return Propagation::Proceed;
            }
            Propagation::Stop
        });
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        page.add_controller(keys);
    }
    fn load_copy(&self) -> (&'static str, &'static str) {
        let state = self.state.borrow();
        if state.detail.is_some() {
            return ("Loading details…", "Couldn’t load title details.");
        }
        match state.screen {
            Screen::Home => ("Loading Home…", "Couldn’t load Home."),
            Screen::Browse => ("Loading titles…", "Couldn’t load titles."),
            Screen::Search => ("Loading Search…", "Couldn’t open Search."),
        }
    }
    pub fn render_page(self: &Rc<Self>) {
        let content = column(20);
        content.add_css_class("page");
        content.set_margin_top(24);
        content.set_margin_bottom(40);
        content.set_margin_start(32);
        content.set_margin_end(32);
        let home =
            self.state.borrow().screen == Screen::Home && self.state.borrow().detail.is_none();
        if !home || self.loading.get() || self.error.borrow().is_some() {
            content.append(&titlebar(&self.breadcrumbs()));
        }
        if let Some(parent) = self.playback_notice.parent().and_downcast::<gtk::Box>() {
            parent.remove(&self.playback_notice);
        }
        if self.state.borrow().detail.is_some() || !self.state.borrow().path.is_empty() {
            self.playback_notice.set_visible(true);
            self.playback_notice.set_height_request(26);
            content.append(&self.playback_notice);
            if let Some(message) = self.playback_error.borrow().as_deref() {
                content.append(&label(message, "warning"));
            }
        } else {
            self.playback_error.replace(None);
            self.playback_notice.set_text("");
        }
        if self.loading.get() || self.error.borrow().is_some() {
            let (loading, _) = self.load_copy();
            if self.loading.get() {
                let state = self.state.borrow();
                let shape = if state.detail.is_some() || !state.path.is_empty() {
                    Shape::Detail
                } else if state.screen == Screen::Home {
                    Shape::Shelves
                } else {
                    Shape::Grid
                };
                let blocks = dots::Loading::new(shape);
                let sweep = dots::Activity::new();
                sweep.set_halign(gtk::Align::Start);
                content.append(&sweep);
                accessible_label(&blocks, loading);
                content.append(&blocks);
            } else {
                let error = self.error.borrow();
                let status = empty(
                    "network-error-symbolic",
                    error.as_deref().unwrap_or(loading),
                );
                let retry = self.button("Retry", |app| app.reload());
                retry.add_css_class("preferred");
                retry.set_halign(gtk::Align::Center);
                status.append(&retry);
                content.append(&status);
            }
            self.page.set_child(Some(&content));
            return;
        }
        let items = catalog::catalog();
        let state = self.state.borrow();
        if let Some(id) = &state.detail {
            if let Some(index) = items.iter().position(|i| &i.id == id) {
                if items[index].kind == Kind::Episode
                    && let Some(parent) = state.path.last()
                    && items[index].parent.as_ref() == Some(parent)
                {
                    self.episode_list(&content, &items, parent, Some(&items[index]));
                } else {
                    content.append(&self.detail(index));
                }
            } else {
                content.append(&label("This title is no longer available.", "muted"));
            }
        } else {
            match state.screen {
                Screen::Search => {
                    drop(state);
                    content.append(&self.search());
                    self.page.set_child(Some(&content));
                    self.page.vadjustment().set_value(0.0);
                    return;
                }
                Screen::Home => {
                    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 16);
                    if !self.history.borrow().is_empty() {
                        heading.append(&self.breadcrumbs());
                    }
                    let title = column(2);
                    title.set_hexpand(true);
                    title.set_margin_start(SHELF_EDGE);
                    title.append(&label("Home", "heading"));
                    if !state.library.0.is_empty() {
                        title.append(&label(&state.library.label(), "muted"));
                    }
                    heading.append(&title);
                    content.append(&titlebar(&heading));
                    let catalog_items = &items;
                    let mut has_rows = false;
                    for shelf in catalog::home_rows(&state.library.id()) {
                        if shelf.items.is_empty() && shelf.error.is_none() {
                            continue;
                        }
                        has_rows = true;
                        let section = column(8);
                        let shelf_title = label(&shelf.title, "row-heading");
                        shelf_title.set_margin_start(SHELF_EDGE);

                        if let Some(error) = shelf.error {
                            section.append(&label(error, "warning"));
                            let retry = self.button("Retry Home", |app| app.retry_home());
                            retry.set_halign(gtk::Align::Start);
                            section.append(&retry);
                        }
                        if shelf.items.is_empty() {
                            section.prepend(&shelf_title);
                            content.append(&section);
                            continue;
                        }
                        let row = gtk::Box::new(gtk::Orientation::Horizontal, 18);
                        row.add_css_class("poster-row");
                        row.set_margin_top(8);
                        row.set_margin_bottom(20);
                        // Room for the focus outline, given back by the shelf title below.
                        row.set_margin_start(SHELF_EDGE);
                        row.set_margin_end(SHELF_EDGE);
                        for (id, progress) in shelf.items {
                            if let Some(index) = catalog_items.iter().position(|i| i.id == id) {
                                let card = self.card(catalog_items, index, progress);
                                card.set_widget_name(&format!("shelf-{}-{id}", shelf.id));
                                row.append(&card);
                            }
                        }
                        let scroll = gtk::ScrolledWindow::builder()
                            .hscrollbar_policy(gtk::PolicyType::Automatic)
                            .vscrollbar_policy(gtk::PolicyType::Never)
                            .propagate_natural_height(true)
                            .child(&row)
                            .build();
                        scroll.set_widget_name(&format!("shelf-{}", shelf.id));
                        self.watch_viewport(&scroll.hadjustment());
                        scroll.add_css_class("shelf");
                        accessible_label(&scroll, &shelf.title);
                        section.prepend(&self.shelf_heading(&shelf.title, &scroll));
                        section.append(&scroll);
                        content.append(&section);
                    }
                    if !has_rows {
                        content.append(&empty("go-home-symbolic", "No titles on Home yet."));
                    }
                }
                Screen::Browse => {
                    if let Some(index) = state
                        .path
                        .last()
                        .and_then(|id| items.iter().position(|i| &i.id == id))
                    {
                        if items[index].kind == Kind::Season {
                            self.episode_list(&content, &items, &items[index].id, None);
                            self.page.set_child(Some(&content));
                            self.page.vadjustment().set_value(0.);
                            return;
                        }
                        content.append(&self.detail_header(&items[index]));
                    } else {
                        let heading = match state.category {
                            Some(Kind::Movie) => "Movies".into(),
                            Some(Kind::Series) => "Shows".into(),
                            Some(Kind::Collection) => "Collections".into(),
                            _ if state.library.0.is_empty() => "Libraries".into(),
                            _ => state.library.label(),
                        };
                        content.append(&label(&heading, "heading"));
                    }
                    if state.path.is_empty()
                        && state.library.id().is_empty()
                        && state.category.is_none()
                    {
                        self.library_status(&content);
                        let choices = flow();
                        for library in catalog::libraries() {
                            let target = Library(library.id.clone());
                            let button = self.button(&library.title, move |app| {
                                app.navigate(Screen::Browse, target.clone())
                            });
                            button.set_widget_name(&format!("library-{}", library.id));
                            choices.insert(&button, -1);
                        }
                        if choices.first_child().is_some() {
                            content.append(&choices);
                        } else {
                            content.append(&label("No libraries available.", "muted"));
                        }
                        content.append(&label("All libraries", "row-heading"));
                    }
                    let ids = if let Some(parent) = state.path.last() {
                        catalog::children(parent)
                    } else {
                        catalog::members(&state.library.id())
                    };
                    let indices = ids
                        .iter()
                        .filter_map(|id| items.iter().position(|item| &item.id == id))
                        .collect::<Vec<_>>();
                    let series = state.path.last().and_then(|id| {
                        items
                            .iter()
                            .find(|item| &item.id == id && item.kind == Kind::Series)
                    });
                    if indices.is_empty() {
                        let remaining = !self.browse_paging.borrow().next.is_empty();
                        let copy = if remaining {
                            "No matches on these pages. Load more to continue."
                        } else if state.category == Some(Kind::Collection) {
                            "No collections in this catalog."
                        } else {
                            "No titles here."
                        };
                        content.append(&empty("view-grid-symbolic", copy));
                    }
                    if let Some(series) = series {
                        let list = shelf_row();
                        self.episodes.replace(list.downgrade());
                        for index in indices {
                            list.append(&self.card(&items, index, None));
                        }
                        self.add_shelf(&content, "Seasons", &list);
                        content.append(&self.page_controls(false));
                        self.episode_credits(&content, series.id.clone());
                    } else {
                        let grid = self.grid(&indices);
                        self.browse_grid.replace(grid.downgrade());
                        content.append(&grid);
                        content.append(&self.page_controls(false));
                    }
                }
            }
        }
        self.page.set_child(Some(&content));
        self.page.vadjustment().set_value(0.0);
    }
    fn breadcrumbs(self: &Rc<Self>) -> gtk::Box {
        let items = catalog::catalog();
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.add_css_class("breadcrumbs");
        accessible_label(&line, "Page navigation");
        let state = self.state.borrow();
        let from_search = self.history.borrow().back().is_some_and(|entry| {
            entry.state.screen == Screen::Search && entry.state.detail.is_none()
        });
        let season_view = state.screen == Screen::Browse
            && items
                .iter()
                .any(|i| i.kind == Kind::Season && state.path.last() == Some(&i.id));
        if !self.history.borrow().is_empty() {
            let title = if from_search && !season_view {
                "Back to search"
            } else {
                "Back"
            };
            let back = self.button(title, |app| app.back());
            let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            content.append(&dots::Icon::new("back", 24));
            content.append(&label(title, "action-label"));
            back.set_child(Some(&content));
            back.set_tooltip_text(Some(title));
            back.reset_relation(gtk::AccessibleRelation::LabelledBy);
            accessible_label(&back, title);
            line.prepend(&back);
        }
        if !state.path.is_empty() || state.detail.is_some() || state.screen == Screen::Search {
            let library = state.library.clone();
            let root = self.button(&library.label(), move |app| {
                app.navigate(Screen::Browse, library.clone())
            });
            line.append(&root);
            let mut path = state.path.clone();
            if season_view {
                path.pop();
            } else if let Some(id) = &state.detail {
                // A title opened from Home or Search may have no prior browse path.
                let mut ancestors = vec![];
                let mut current = items.iter().find(|item| &item.id == id);
                while let Some(parent) = current.and_then(|item| item.parent.as_ref()) {
                    if ancestors.contains(parent) {
                        break;
                    }
                    ancestors.push(parent.clone());
                    current = items.iter().find(|item| &item.id == parent);
                }
                ancestors.reverse();
                if !ancestors.is_empty() {
                    path = ancestors;
                }
            } else if !path.is_empty() {
                path.pop();
            }
            for (depth, id) in path.iter().enumerate() {
                let separator = label("›", "muted");
                if depth == 0 {
                    self.page
                        .hadjustment()
                        .bind_property("page-size", &root, "visible")
                        .transform_to(|_, size: f64| Some(size >= 720.))
                        .sync_create()
                        .build();
                    root.bind_property("visible", &separator, "visible")
                        .sync_create()
                        .build();
                }
                line.append(&separator);
                let title = items
                    .iter()
                    .find(|i| &i.id == id)
                    .map(|i| i.title.as_str())
                    .unwrap_or("Titles");
                let target = path[..=depth].to_vec();
                line.append(&self.button(title, move |app| {
                    app.remember();
                    {
                        let mut state = app.state.borrow_mut();
                        state.search_origin |= state.screen == Screen::Search;
                        state.path.clone_from(&target);
                        state.detail = None;
                        state.screen = Screen::Browse;
                    }
                    app.reload();
                }));
            }
        }
        if (!from_search || season_view)
            && ((state.screen == Screen::Search && state.detail.is_some()) || state.search_origin)
        {
            line.append(&label("›", "muted"));
            line.append(&self.button("Back to search", move |app| {
                let depth = app.history.borrow().iter().rposition(|entry| {
                    entry.state.screen == Screen::Search && entry.state.detail.is_none()
                });
                if let Some(depth) = depth {
                    app.history.borrow_mut().truncate(depth + 1);
                    app.back_history();
                    return;
                }
                app.remember();
                {
                    let mut state = app.state.borrow_mut();
                    state.screen = Screen::Search;
                    state.path.clear();
                    state.detail = None;
                    state.search_origin = false;
                }
                app.reload();
            }));
        }
        let mut child = line.first_child();
        while let Some(widget) = child {
            if let Some(button) = widget.downcast_ref::<gtk::Button>()
                && let Some(label) = button.child().and_downcast::<gtk::Label>()
            {
                label.set_wrap(false);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_max_width_chars(26);
                button.set_tooltip_text(Some(label.text().as_str()));
            }
            child = widget.next_sibling();
        }
        line
    }
    fn add_shelf(self: &Rc<Self>, content: &gtk::Box, heading: &str, list: &gtk::Box) {
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(list)
            .build();
        self.watch_viewport(&scroll.hadjustment());
        scroll.add_css_class("shelf");
        accessible_label(&scroll, heading);
        content.append(&self.shelf_heading(heading, &scroll));
        content.append(&scroll);
    }
    fn episode_list(
        self: &Rc<Self>,
        content: &gtk::Box,
        items: &[catalog::Item],
        parent: &str,
        selected: Option<&catalog::Item>,
    ) {
        let panel = column(12);
        let credits = column(28);
        self.season_panel.replace(panel.downgrade());
        self.season_credits.replace(credits.downgrade());
        self.fill_season_panel(&panel, &credits, items);
        content.append(&panel);

        let list = shelf_row();
        self.episodes.replace(list.downgrade());
        let mut ids = catalog::children(parent);
        let selected = selected.map(|item| &item.id);
        if let Some(id) = selected
            && !ids.contains(id)
        {
            ids.insert(0, id.clone());
        }
        if let Some(season) = items.iter().find(|item| item.id == parent) {
            let row = column(0);
            let overview = self.button("Overview", |app| {
                if app.state.borrow().detail.is_some() {
                    app.state.borrow_mut().detail = None;
                    app.select_episode(None);
                }
            });
            overview.add_css_class("poster-card");
            overview.set_widget_name("season-overview");
            let copy = column(10);
            let width = poster::sized(264);
            copy.set_width_request(width);
            let art = gtk::Overlay::new();
            art.set_child(Some(&poster::view_context(
                season,
                width,
                width * 9 / 16,
                None,
                false,
                None,
            )));
            let caption = column(6);
            caption.set_valign(gtk::Align::Fill);
            caption.add_css_class("overview-tile");
            let symbol = dots::Icon::new("collections", 26);
            symbol.set_vexpand(true);
            symbol.set_valign(gtk::Align::End);
            caption.append(&symbol);
            let text = label("Overview", "card-title");
            text.set_halign(gtk::Align::Center);
            text.set_valign(gtk::Align::Start);
            text.set_vexpand(true);
            caption.append(&text);
            art.add_overlay(&caption);
            copy.append(&art);
            let title = label(&season.title, "card-title");
            title.set_max_width_chars(1);
            title.set_halign(gtk::Align::Fill);
            title.set_lines(2);
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            copy.append(&title);
            overview.set_child(Some(&copy));
            accessible_label(&overview, &format!("{} overview", season.title));
            Self::highlight_episode(&overview, selected.is_none());
            row.append(&overview);
            list.append(&row);
        }
        if ids.is_empty() {
            list.append(&empty("view-grid-symbolic", "No episodes here."));
        }
        for id in ids {
            if let Some(index) = items.iter().position(|i| i.id == id) {
                list.append(&self.episode_row(items, index, selected == Some(&id)));
            }
        }
        self.add_shelf(content, "Episodes", &list);
        content.append(&self.page_controls(false));
        content.append(&credits);
    }
    fn fill_season_panel(
        self: &Rc<Self>,
        panel: &gtk::Box,
        credits: &gtk::Box,
        items: &[catalog::Item],
    ) {
        clear(panel);
        clear(credits);
        let Some(item) = self.state.borrow().season_panel(items) else {
            return;
        };
        let detail = column(12);
        detail.append(&self.detail_header(item));
        panel.append(&detail);
        if item.kind == Kind::Episode {
            self.playable_detail.replace(detail.downgrade());
        }
        if item.credits.is_empty() {
            self.episode_credits(credits, item.id.clone());
        } else {
            self.append_credits(credits, &item.credits);
        }
    }
    fn highlight_episode(card: &gtk::Button, selected: bool) {
        card.set_hexpand(false);
        if selected {
            card.add_css_class("selected-episode");
        } else {
            card.remove_css_class("selected-episode");
        }
        card.update_state(&[gtk::accessible::State::Pressed(if selected {
            gtk::AccessibleTristate::True
        } else {
            gtk::AccessibleTristate::False
        })]);
    }
    fn refresh_episode_card(self: &Rc<Self>, id: &str) {
        let Some(list) = self.episodes.borrow().upgrade() else {
            return;
        };
        let items = catalog::catalog();
        let Some(index) = items.iter().position(|item| item.id == id) else {
            return;
        };
        let name = format!("title-{id}");
        let mut child = list.first_child();
        while let Some(widget) = child {
            if let Some(row) = widget.downcast_ref::<gtk::Box>()
                && let Some(card) = row.first_child().and_downcast::<gtk::Button>()
                && card.widget_name() == name.as_str()
            {
                let updated = self.card(&items, index, None);
                Self::highlight_episode(
                    &updated,
                    self.state.borrow().detail.as_deref() == Some(id),
                );
                row.prepend(&updated);
                if card.has_focus() {
                    navigation::focus_without_scroll(updated.upcast_ref());
                }
                row.remove(&card);
                return;
            }
            child = widget.next_sibling();
        }
    }
    fn episode_row(
        self: &Rc<Self>,
        items: &[catalog::Item],
        index: usize,
        selected: bool,
    ) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 18);
        let card = self.card(items, index, None);
        Self::highlight_episode(&card, selected);
        row.append(&card);
        row
    }
    fn card_button(self: &Rc<Self>, item: &catalog::Item) -> gtk::Button {
        let id = item.id.clone();
        let inline = item.kind == Kind::Episode
            && item.parent.is_some()
            && self.state.borrow().path.last() == item.parent.as_ref();
        let button = self.button(&item.title, move |app| {
            if inline {
                let changed = app
                    .state
                    .borrow_mut()
                    .toggle_episode(&id, &catalog::catalog());
                if changed {
                    let deselected = app.state.borrow().detail.is_none();
                    app.select_episode(deselected.then_some(id.as_str()));
                }
            } else {
                app.remember();
                app.state.borrow_mut().open(&id, &catalog::catalog());
                app.reload();
            }
        });
        button.add_css_class("poster-card");
        button.set_tooltip_text(Some(&item.title));
        button.set_widget_name(&format!("title-{}", item.id));
        if let Some(description) = capture_item_description(&item.id) {
            button.update_property(&[gtk::accessible::Property::Description(&description)]);
        }
        button.reset_relation(gtk::AccessibleRelation::LabelledBy);
        button
    }
    fn card(
        self: &Rc<Self>,
        items: &[catalog::Item],
        index: usize,
        progress: Option<u8>,
    ) -> gtk::Button {
        let item = &items[index];
        let state = self.state.borrow();
        let parent = (state.screen == Screen::Browse)
            .then(|| state.path.last())
            .flatten();
        let season_context = crate::presentation::season_context(
            item.parent.as_deref(),
            parent.map(String::as_str),
            parent.is_some_and(|parent| {
                items
                    .iter()
                    .any(|i| &i.id == parent && i.kind == Kind::Season)
            }),
        );
        drop(state);
        let episode = (item.kind == Kind::Episode)
            .then(|| crate::presentation::episode_labels(&item.meta, season_context));
        let button = self.card_button(item);
        let width = poster::sized(if season_context { 264 } else { 168 });
        let content = column(4);
        content.set_valign(gtk::Align::Start);
        content.set_width_request(width);
        let poster = poster::view_context(
            item,
            width,
            if season_context {
                width * 9 / 16
            } else {
                width * 3 / 2
            },
            progress.or(item.progress),
            false,
            episode.as_ref().map(|labels| labels.heading()),
        );
        poster.set_margin_bottom(6);
        content.append(&poster);
        let copy = column(3);
        copy.add_css_class("card-copy");
        let title = label(
            episode
                .as_ref()
                .map(|l| l.primary.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&item.title),
            "card-title",
        );
        title.set_wrap(true);
        title.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        title.set_lines(2);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_max_width_chars(1);
        title.set_halign(gtk::Align::Fill);
        copy.append(&title);
        let meta = label(
            &if let Some(labels) = &episode {
                if labels.primary.is_empty() {
                    labels.number.clone()
                } else if labels.number.is_empty() {
                    item.title.clone()
                } else {
                    format!("{} · {}", labels.number, item.title)
                }
            } else if item.year != 0 {
                format!("{} · {}", item.year, item.kind.label())
            } else {
                item.kind.label().to_owned()
            },
            "card-meta",
        );
        meta.set_lines(2);
        meta.set_ellipsize(gtk::pango::EllipsizeMode::End);
        meta.set_max_width_chars(1);
        meta.set_halign(gtk::Align::Fill);
        copy.append(&meta);
        content.append(&copy);
        button.set_child(Some(&content));
        let accessibility = if let Some(labels) = episode {
            [
                labels.heading(),
                item.title.clone(),
                item.playback_accessibility(progress.or(item.progress)),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
        } else {
            item.card_accessibility(progress.or(item.progress))
        };
        accessible_label(&button, &accessibility);
        button
    }
    pub fn grid(self: &Rc<Self>, indices: &[usize]) -> gtk::FlowBox {
        let grid = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(18)
            .row_spacing(24)
            .min_children_per_line(1)
            .max_children_per_line(10)
            .homogeneous(true)
            .hexpand(true)
            .valign(gtk::Align::Start)
            .build();
        let items = catalog::catalog();
        for index in indices {
            let card = self.card(&items, *index, None);
            card.set_halign(gtk::Align::Start);
            grid.insert(&card, -1);
        }
        grid
    }
    fn resume_progress(&self, item: &catalog::Item) -> Option<u8> {
        if item.progress.is_some() {
            return item.progress;
        }
        if self.home_dirty.get() {
            return None;
        }
        let scope = self.scope();
        let history = self.history.borrow();
        let rows = history
            .iter()
            .rev()
            .filter(|entry| entry.scope == scope)
            .find_map(|entry| entry.catalog.homes.get(&scope.library_id))?;
        let row = rows.iter().find(|row| row.id == "continue-watching")?;
        row.items.iter().find(|(id, _)| id == &item.id)?.1
    }
    fn play_actions(
        self: &Rc<Self>,
        playback: &gtk::FlowBox,
        item: &catalog::Item,
        progress: Option<u8>,
    ) {
        let id = item.id.clone();
        let title = item.title.clone();
        let play = if progress.is_some_and(|p| (1..100).contains(&p)) {
            "Resume"
        } else {
            "Play"
        };
        let primary = self.button(play, move |app| {
            app.play_item(id.clone(), title.clone(), false)
        });
        let play_content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        play_content.set_halign(gtk::Align::Center);
        play_content.append(&dots::Icon::new("primary-play", 24));
        let play_label = label(play, "action-label");
        play_content.append(&play_label);
        primary.set_child(Some(&play_content));
        labelled_by(&primary, &play_label);
        primary.add_css_class("primary");
        primary.add_css_class("preferred");
        self.play_button.replace(primary.downgrade());
        accessible_label(&primary, play);
        action_slot(playback, Some(primary.upcast_ref()));
        if play == "Resume" || progress.is_none() {
            let id = item.id.clone();
            let title = item.title.clone();
            action_slot(
                playback,
                Some(
                    self.button("Start over", move |app| {
                        app.play_item(id.clone(), title.clone(), true)
                    })
                    .upcast_ref(),
                ),
            );
        } else {
            action_slot(playback, None);
        }
        {
            action_slot(playback, Some(self.play_menu(item).upcast_ref()));
        }
    }
    fn detail(self: &Rc<Self>, index: usize) -> gtk::Box {
        let items = catalog::catalog();
        let item = &items[index];
        let detail = column(28);
        if matches!(item.kind, Kind::Movie | Kind::Episode) {
            self.playable_detail.replace(detail.downgrade());
        }
        detail.append(&self.detail_header(item));
        self.episode_credits(&detail, item.id.clone());
        detail
    }
    fn detail_header(self: &Rc<Self>, item: &catalog::Item) -> gtk::Box {
        let playable = matches!(item.kind, Kind::Movie | Kind::Episode);
        let progress = self.resume_progress(item);
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 28);
        let desktop_poster = poster::view(item, poster::sized(208), progress, true);
        header.append(&desktop_poster);
        let text = column(10);
        text.add_css_class("detail-copy");
        text.set_valign(gtk::Align::Start);
        text.set_hexpand(true);
        let title = label(&item.title, "heading");
        title.set_lines(2);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_tooltip_text(Some(&item.title));
        title.add_css_class("detail-title");
        text.append(&title);
        let mut meta = vec![item.kind.label().to_owned()];
        if item.year != 0 {
            meta.push(item.year.to_string());
        }
        let mut info = meta;
        if !item.meta.is_empty() && item.meta != item.title {
            info.push(item.meta.clone());
        }
        if let Some(runtime) = &item.runtime {
            info.push(runtime.clone());
        }
        let date = catalog::text(&item.metadata, "date");
        if !date.is_empty() {
            info.push(format!("Release date: {date}"));
        }
        let started = progress.filter(|p| (1..100).contains(p));
        if let Some(percent) = started {
            info.push(format!("{percent}% complete"));
        }
        if !item.metadata["rating"].is_null() {
            let (score, rating_info) = catalog::rating_labels(&item.metadata);
            info.push(format!("{score} · {rating_info}"));
        }
        let summary = label(&info.join(" · "), "muted");
        summary.set_lines(2);
        summary.set_ellipsize(gtk::pango::EllipsizeMode::End);
        summary.set_tooltip_text(Some(&info.join(" · ")));
        summary.add_css_class("detail-meta");
        text.append(&summary);
        let overview = label(&item.overview, "overview");
        overview.set_lines(3);
        overview.set_max_width_chars(78);
        overview.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.append(&overview);
        let actions = flow();
        actions.set_homogeneous(true);
        let poster_width = poster::sized(208);
        self.page
            .hadjustment()
            .bind_property("page-size", &actions, "max-children-per-line")
            .transform_to(move |_, width: f64| Some(detail_columns(width, poster_width)))
            .sync_create()
            .build();
        let icons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        if playable || matches!(item.kind, Kind::Series | Kind::Season) {
            icons.append(&self.watch_actions(item));
        }
        if !item.overview.is_empty() {
            let full = item.overview.clone();
            let heading = item.title.clone();
            let read = self.button("Synopsis", move |app| {
                if let Some(window) = app.page.root().and_downcast::<gtk::Window>() {
                    gtk::AlertDialog::builder()
                        .message(&heading)
                        .detail(&full)
                        .build()
                        .show(Some(&window));
                }
            });
            read.set_child(Some(&gtk::Image::from_icon_name("view-more-symbolic")));
            read.set_tooltip_text(Some("Full synopsis"));
            accessible_label(&read, "Full synopsis");
            icons.append(&read);
        }
        if playable {
            self.play_actions(&actions, item, progress);
        }
        action_slot(&actions, Some(icons.upcast_ref()));
        if item.kind == Kind::Season {
            for _ in 1..DETAIL_SLOTS {
                action_slot(&actions, None);
            }
        }
        text.append(&actions);
        if item.kind == Kind::Collection {
            text.append(&label(
                "The catalog doesn’t list the titles in this collection.",
                "muted",
            ));
        }
        let links = column(6);
        links.set_height_request(78);
        if let Some(percent) = started {
            let level = dots::Level::new(f64::from(percent) / 100.);
            level.set_halign(gtk::Align::Start);
            level.set_width_request(210);
            links.append(&level);
        }
        if let Some(providers) = provider_links(item) {
            let scroll = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Automatic)
                .vscrollbar_policy(gtk::PolicyType::Never)
                .height_request(54)
                .child(&providers)
                .build();
            links.append(&scroll);
        }
        text.append(&links);
        header.append(&text);
        self.page
            .hadjustment()
            .bind_property("page-size", &header, "orientation")
            .transform_to(|_, width: f64| {
                Some(if width < 600. {
                    gtk::Orientation::Vertical
                } else {
                    gtk::Orientation::Horizontal
                })
            })
            .sync_create()
            .build();
        header
            .bind_property("orientation", &desktop_poster, "halign")
            .transform_to(|_, orientation: gtk::Orientation| {
                Some(if orientation == gtk::Orientation::Vertical {
                    gtk::Align::Center
                } else {
                    gtk::Align::Start
                })
            })
            .sync_create()
            .build();
        header
    }
    fn append_credits(
        self: &Rc<Self>,
        detail: &gtk::Box,
        credits: &[screenroom_client_core::Credit],
    ) {
        for heading in ["Cast", "Crew"] {
            let credits = credits
                .iter()
                .filter(|p| p.department.eq_ignore_ascii_case(heading));
            if let Some(section) = self.people_row(heading, credits) {
                detail.append(&section);
            }
        }
    }
}
