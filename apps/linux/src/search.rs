use crate::home::{App, accessible_label, clear, column, empty, flow, label};
use crate::state::{Screen, SearchMode};
use adw::prelude::*;
use std::{rc::Rc, time::Duration};

fn searching(mode: SearchMode) -> gtk::Box {
    let waiting = column(12);
    waiting.append(&crate::dots::Activity::status(
        if mode == SearchMode::People {
            "Searching people…"
        } else {
            "Searching titles…"
        },
    ));
    waiting.append(&crate::dots::Loading::new(if mode == SearchMode::People {
        crate::dots::Shape::People
    } else {
        crate::dots::Shape::Grid
    }));
    waiting
}

impl App {
    pub fn reset_search(self: &Rc<Self>) {
        self.cancel_search();
        self.generation.advance();
        let query = self.state.borrow().query.clone();
        self.state.borrow_mut().edit_query(query);
        self.render();
        self.focus_content();
        self.request_search();
    }

    pub fn search(self: &Rc<Self>) -> gtk::Box {
        let content = column(20);
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let title = label("Search", "heading");
        title.set_hexpand(true);
        heading.append(&title);
        content.append(&heading);
        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        toolbar.add_css_class("search-bar");
        toolbar.append(&crate::dots::Icon::new("search", 25));
        let state = self.state.borrow();
        let ordinary = state.person.is_none() && state.mode != SearchMode::People;
        if let Some(person) = &state.person {
            toolbar.append(&self.person_chip(person));
        }
        let capabilities = self.capabilities.borrow().clone();
        let search_label = if state.library.id().is_empty() {
            "Search all libraries".to_owned()
        } else {
            format!("Search {}", state.library.label())
        };
        let entry = gtk::Entry::builder()
            .placeholder_text(if state.person.is_some() {
                "Filter titles"
            } else {
                match state.mode {
                    SearchMode::All => "Titles or people",
                    SearchMode::Titles => "Titles",
                    SearchMode::People => "People",
                }
            })
            .text(&state.query)
            .max_length(
                self.capabilities
                    .borrow()
                    .maximum_query_length
                    .min(i32::MAX as u32) as i32,
            )
            .hexpand(true)
            .build();
        entry.set_widget_name("title-search");
        accessible_label(&entry, &search_label);
        toolbar.append(&entry);
        let clear_button = gtk::Button::from_icon_name("edit-clear-symbolic");
        clear_button.set_tooltip_text(Some("Clear query"));
        accessible_label(&clear_button, "Clear query");
        clear_button.set_widget_name("clear-query");
        clear_button.set_visible(!state.query.is_empty());
        toolbar.append(&clear_button);
        let settings = gtk::ToggleButton::new();
        settings.set_child(Some(&crate::dots::Icon::new("settings", 24)));
        settings.set_tooltip_text(Some("Search settings"));
        accessible_label(&settings, "Search settings");
        settings.set_visible(ordinary || !crate::catalog::libraries().is_empty());
        settings.set_widget_name("search-options");
        settings.set_active(state.settings);
        toolbar.append(&settings);
        content.append(&toolbar);
        if state.person.is_none() {
            let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            for (mode, name) in [
                (SearchMode::All, "All"),
                (SearchMode::Titles, "Titles"),
                (SearchMode::People, "People"),
            ] {
                let tab = self.button(name, move |app| {
                    if app.state.borrow().mode != mode {
                        app.state.borrow_mut().mode = mode;
                        app.reset_search();
                    }
                });
                let active = state.mode == mode;
                tab.update_state(&[gtk::accessible::State::Pressed(if active {
                    gtk::AccessibleTristate::True
                } else {
                    gtk::AccessibleTristate::False
                })]);
                if active {
                    tab.add_css_class("current-tab");
                }
                tabs.append(&tab);
            }
            content.append(&tabs);
        }
        let results = column(20);
        let types = flow();
        let type_buttons: Vec<_> = ["Movies", "Shows", "Episodes"]
            .into_iter()
            .enumerate()
            .filter(|(i, _)| {
                capabilities
                    .types
                    .iter()
                    .any(|kind| kind.eq_ignore_ascii_case(["movie", "series", "episode"][*i]))
            })
            .map(|(i, title)| {
                let button = gtk::CheckButton::with_label(title);
                button.set_active(state.types[i]);
                types.insert(&button, -1);
                (i, button)
            })
            .collect();
        let panel = column(6);
        panel.add_css_class("search-options");
        panel.set_visible(state.settings);
        let libraries = crate::catalog::libraries();
        if !libraries.is_empty() {
            let names = std::iter::once("All libraries")
                .chain(libraries.iter().map(|library| library.title.as_str()))
                .collect::<Vec<_>>();
            let picker = gtk::DropDown::from_strings(&names);
            picker.set_selected(if state.library.0.is_empty() {
                0
            } else {
                libraries
                    .iter()
                    .position(|library| library.id == state.library.0)
                    .map(|position| position as u32 + 1)
                    .unwrap_or(gtk::INVALID_LIST_POSITION)
            });
            picker.set_widget_name("search-library");
            accessible_label(&picker, "Search library");
            let weak = Rc::downgrade(self);
            picker.connect_selected_notify(move |picker| {
                let Some(app) = weak.upgrade() else { return };
                let id = match picker.selected() {
                    0 => String::new(),
                    gtk::INVALID_LIST_POSITION => return,
                    index => libraries[index as usize - 1].id.clone(),
                };
                app.state.borrow_mut().library = crate::state::Library(id);
                app.save_preferences();
                app.reload();
            });
            panel.append(&label("Library", "row-heading"));
            panel.append(&picker);
        }
        let sources = flow();
        let mut first: Option<gtk::CheckButton> = None;
        let source_buttons: Vec<_> = capabilities
            .sources
            .iter()
            .map(|title| {
                let button = gtk::CheckButton::with_label(&source_label(title));
                if let Some(first) = &first {
                    button.set_group(Some(first));
                } else {
                    first = Some(button.clone());
                }
                button.set_active(state.source == *title);
                sources.insert(&button, -1);
                button
            })
            .collect();
        if ordinary && !source_buttons.is_empty() {
            panel.append(&label("Source", "row-heading"));
            panel.append(&sources);
            panel.append(&label(
                "Some results may not be available to play.",
                "muted",
            ));
        }
        if ordinary && !type_buttons.is_empty() {
            panel.append(&label("Title types", "row-heading"));
            panel.append(&types);
        }
        if ordinary && !capabilities.methods.is_empty() {
            panel.append(&label("How to match", "row-heading"));
            panel.append(&label("Keep at least one match option selected.", "muted"));
        }
        let title_only = gtk::CheckButton::with_label("Title only");
        title_only.set_active(state.title_only);
        if ordinary
            && capabilities.methods.iter().any(|m| m == "title_only")
            && capabilities
                .methods
                .iter()
                .any(|m| m == "text" || m == "fuzzy")
        {
            panel.append(&title_only);
            panel.append(&label(
                "Search titles only. This turns off matching by meaning.",
                "muted",
            ));
        }
        let method_buttons: Vec<_> = [
            (
                if state.title_only {
                    "Match title text"
                } else {
                    "Match text in titles and details"
                },
                "",
            ),
            ("Allow spelling differences in titles", ""),
            (
                "Match by meaning",
                "Find related titles even when they don’t contain your search words.",
            ),
        ]
        .into_iter()
        .enumerate()
        .filter(|(i, _)| {
            ordinary
                && capabilities
                    .methods
                    .iter()
                    .any(|method| method == ["text", "fuzzy", "semantic"][*i])
        })
        .map(|(i, (title, help))| {
            let button = gtk::CheckButton::with_label(title);
            button.set_active(state.methods[i]);
            panel.append(&button);
            if !help.is_empty() {
                panel.append(&label(help, "muted"));
            }
            (i, button)
        })
        .collect();
        drop(state);
        settings.update_relation(&[gtk::accessible::Relation::Controls(&[panel.upcast_ref()])]);
        for (source, button) in capabilities.sources.iter().zip(&source_buttons) {
            let source = source.clone();
            let weak = Rc::downgrade(self);
            button.connect_toggled(move |button| {
                if button.is_active()
                    && let Some(app) = weak.upgrade()
                {
                    app.state.borrow_mut().source = source.clone();
                    app.save_preferences();
                    // Source changes share the query revision and pending path.
                    let query = app.state.borrow().query.clone();
                    app.cancel_search();
                    let revision = app.state.borrow_mut().edit_query(query);
                    app.queue_results(revision);
                }
            });
        }
        content.append(&panel);
        content.append(&results);
        self.search_results.replace(results.downgrade());
        self.update_results(&results);
        sync_options(self, &type_buttons, &method_buttons);
        for (i, button) in &type_buttons {
            let i = *i;
            let weak = Rc::downgrade(self);
            let types = type_buttons
                .iter()
                .map(|(i, b)| (*i, b.downgrade()))
                .collect::<Vec<_>>();
            let methods = method_buttons
                .iter()
                .map(|(i, b)| (*i, b.downgrade()))
                .collect::<Vec<_>>();
            let results = results.downgrade();
            button.connect_toggled(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.state.borrow_mut().toggle_type(i);
                    app.options_changed();
                    sync_options(&app, &upgrade(&types), &upgrade(&methods));
                    if let Some(results) = results.upgrade() {
                        app.update_results(&results);
                    }
                }
            });
        }
        for (i, button) in &method_buttons {
            let i = *i;
            let weak = Rc::downgrade(self);
            let types = type_buttons
                .iter()
                .map(|(i, b)| (*i, b.downgrade()))
                .collect::<Vec<_>>();
            let methods = method_buttons
                .iter()
                .map(|(i, b)| (*i, b.downgrade()))
                .collect::<Vec<_>>();
            let results = results.downgrade();
            button.connect_toggled(move |button| {
                if let Some(app) = weak.upgrade() {
                    // Programmatic changes already applied by Title only need no second toggle.
                    if app.state.borrow().methods[i] != button.is_active() {
                        app.state.borrow_mut().toggle_method(i);
                        app.options_changed();
                    }
                    sync_options(&app, &upgrade(&types), &upgrade(&methods));
                    if let Some(results) = results.upgrade() {
                        app.update_results(&results);
                    }
                }
            });
        }
        let weak = Rc::downgrade(self);
        let types = type_buttons
            .iter()
            .map(|(i, b)| (*i, b.downgrade()))
            .collect::<Vec<_>>();
        let methods = method_buttons
            .iter()
            .map(|(i, b)| (*i, b.downgrade()))
            .collect::<Vec<_>>();
        let output = results.downgrade();
        title_only.connect_toggled(move |_| {
            if let Some(app) = weak.upgrade() {
                app.state.borrow_mut().toggle_title_only();
                app.state
                    .borrow_mut()
                    .apply_capabilities(&app.capabilities.borrow());
                app.options_changed();
                sync_options(&app, &upgrade(&types), &upgrade(&methods));
                if let Some(output) = output.upgrade() {
                    app.update_results(&output);
                }
            }
        });
        let weak = Rc::downgrade(self);
        let panel = panel.downgrade();
        settings.connect_toggled(move |button| {
            if let Some(app) = weak.upgrade() {
                app.state.borrow_mut().settings = button.is_active();
                if let Some(panel) = panel.upgrade() {
                    panel.set_visible(button.is_active());
                }
            }
        });
        let weak_entry = entry.downgrade();
        clear_button.connect_clicked(move |_| {
            if let Some(entry) = weak_entry.upgrade() {
                entry.set_text("");
                entry.grab_focus();
            }
        });
        let weak = Rc::downgrade(self);
        let output = results.downgrade();
        let clear_button = clear_button.downgrade();
        entry.connect_changed(move |entry| {
            if let Some(app) = weak.upgrade() {
                app.cancel_search();
                let revision = app.state.borrow_mut().edit_query(entry.text().into());
                if let Some(button) = clear_button.upgrade() {
                    button.set_visible(!entry.text().is_empty());
                }
                let Some(output) = output.upgrade() else {
                    return;
                };
                clear(&output);
                if !app.state.borrow().has_query() {
                    app.update_results(&output);
                    return;
                }
                app.queue_results(revision);
            }
        });
        content
    }
    fn queue_results(self: &Rc<Self>, revision: u64) {
        if let Some(output) = self.search_results.borrow().upgrade() {
            self.update_results(&output);
        }
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local_once(Duration::from_millis(350), move || {
            if let Some(app) = weak.upgrade() {
                let ready = {
                    let mut state = app.state.borrow_mut();
                    state.settle_query(revision)
                        && state.screen == Screen::Search
                        && state.detail.is_none()
                };
                if ready {
                    app.request_search();
                }
            }
        });
    }
    fn update_results(self: &Rc<Self>, output: &gtk::Box) {
        clear(output);
        let state = self.state.borrow();
        if state.search_pending {
            output.append(&searching(state.mode));
            return;
        }
        if state.wants_people() {
            let people = column(6);
            self.people_results.replace(people.downgrade());
            self.update_people(&people);
            output.append(&people);
        }
        if let Some(error) = &state.search_error {
            output.append(&crate::dots::Icon::new("error", 36));
            output.append(&label(error, "warning"));
            let retry = self.button("Retry search", |app| app.request_search());
            retry.set_halign(gtk::Align::Start);
            output.append(&retry);
            return;
        }
        let results = state.results(&crate::catalog::catalog());
        if !state.has_query() {
            output.append(&empty(
                "system-search-symbolic",
                match state.mode {
                    SearchMode::All => "Enter a title or person’s name.",
                    SearchMode::Titles => "Enter words to find a title.",
                    SearchMode::People => "Enter a person’s name.",
                },
            ));
        } else if results.is_empty()
            && state.people.entries.is_empty()
            && !state.people.paging.failed
        {
            output.append(&empty(
                "system-search-symbolic",
                "No matches. Try another search.",
            ));
        }
        if state.has_query() && state.mode != SearchMode::People {
            let notice = label(&result_summary(&state), "muted");
            notice.set_visible(!notice.text().is_empty());
            self.search_notice.replace(notice.downgrade());
            output.append(&notice);
            let grid = self.grid(&results);
            self.search_grid.replace(grid.downgrade());
            output.append(&grid);
            output.append(&self.page_controls(true));
        }
    }
    fn update_people(self: &Rc<Self>, output: &gtk::Box) {
        clear(output);
        let state = self.state.borrow();
        if let Some(section) = self.people_row("People", state.people.entries.iter()) {
            output.append(&section);
        }
        let paging = &state.people.paging;
        if paging.failed {
            output.append(&crate::dots::Icon::new("error", 36));
            output.append(&label("Couldn’t load people.", "warning"));
        }
        if paging.stopped {
            output.append(&label("Try a narrower name to find more people.", "muted"));
        }
        if paging.failed || !paging.next.is_empty() {
            let more = self.button(
                if paging.failed {
                    "Retry loading people"
                } else {
                    "Load more people"
                },
                |app| app.more_people(),
            );
            more.set_widget_name("more-people");
            more.set_halign(gtk::Align::Start);
            output.append(&more);
            if paging.busy {
                output.append(&crate::dots::Activity::new());
            }
        }
    }
    fn more_people(self: &Rc<Self>) {
        let Ok(client) = self.client.clone() else {
            return;
        };
        let scope = self.scope();
        let (query, revision, page, first_new) = {
            let mut state = self.state.borrow_mut();
            let paging = &mut state.people.paging;
            if paging.busy {
                return;
            }
            let token = if paging.failed && paging.next.is_empty() {
                paging.busy = true;
                paging.failed = false;
                String::new()
            } else {
                let Some(token) = paging.begin() else { return };
                token
            };
            (
                state.query.clone(),
                state.search_revision,
                screenroom_client_core::Page { size: 100, token },
                state.people.entries.len(),
            )
        };
        if let Some(output) = self.people_results.borrow().upgrade() {
            if let Some(more) = output.last_child().and_downcast::<gtk::Button>() {
                more.set_label("Loading people…");
            }
            output.append(&crate::dots::Activity::new());
        }
        let task = crate::backend::runtime().spawn(crate::backend::operation(async move {
            client.search_people(query, page, scope).await
        }));
        self.people_task.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        gtk::glib::MainContext::default().spawn_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else { return };
            {
                let mut state = app.state.borrow_mut();
                if state.search_revision != revision
                    || state.screen != Screen::Search
                    || state.detail.is_some()
                {
                    return;
                }
                match result {
                    Ok(Ok(page)) => state.people.accept(page),
                    _ => state.people.paging.fail(),
                }
            }
            if let Some(output) = app.people_results.borrow().upgrade() {
                let focus = output
                    .root()
                    .and_then(|window| window.focus())
                    .filter(|widget| widget.is_ancestor(&output))
                    .map(|widget| widget.widget_name());
                app.update_people(&output);
                if output.first_child().is_none() {
                    output.append(&label("No people found.", "muted"));
                    if focus.is_some() {
                        app.focus_content();
                    }
                } else if let Some(focus) = focus {
                    crate::home::navigation::restore_people_focus(&output, &focus, first_new);
                }
            }
            app.request_artwork();
        });
    }
    fn options_changed(self: &Rc<Self>) {
        self.save_preferences();
        if !self.state.borrow().query_debouncing {
            self.request_search();
        }
    }
    pub fn request_search(self: &Rc<Self>) {
        self.request_search_page(false);
    }
    pub fn request_search_more(self: &Rc<Self>) {
        self.request_search_page(true);
    }
    fn request_search_page(self: &Rc<Self>, append: bool) {
        if self.loading.get() {
            return;
        }
        let token = if append {
            let Some(token) = self.search_paging.borrow_mut().begin() else {
                return;
            };
            token
        } else {
            self.cancel_search();
            self.search_paging.replace(crate::paging::Paging::default());
            String::new()
        };
        use screenroom_client_core::{Page, SearchMethods, SearchRequest, SearchTypes};
        let Ok(client) = self.client.clone() else {
            return;
        };
        let scope = self.scope();
        let person = self.state.borrow().person.as_ref().map(|p| p.id.clone());
        let people = !append && self.state.borrow().wants_people();
        let titles = self.state.borrow().mode != SearchMode::People;
        let (request, revision) = {
            let mut state = self.state.borrow_mut();
            if !state.has_query() {
                state.result_ids.clear();
                return;
            }
            if !append {
                state.search_revision += 1;
                state.result_ids.clear();
                state.people = Default::default();
                state.search_status.clear();
            }
            state.search_pending = !append;
            state.query_debouncing = false;
            state.search_error = None;
            (
                SearchRequest {
                    query: state.query.clone(),
                    library_id: state.library.id(),
                    types: Some(SearchTypes {
                        movie: state.types[0],
                        series: state.types[1],
                        episode: state.types[2],
                    }),
                    methods: Some(SearchMethods {
                        text: state.methods[0],
                        fuzzy: state.methods[1],
                        semantic: state.methods[2],
                        title_only: state.title_only,
                    }),
                    source: state.source.clone(),
                    source_id: self
                        .preferences
                        .borrow()
                        .scope
                        .as_ref()
                        .map(|s| s.source_id.clone())
                        .unwrap_or_default(),
                    page: Some(Page { size: 100, token }),
                },
                state.search_revision,
            )
        };
        if append {
            self.update_page_controls(true);
        } else if let Some(output) = self.search_results.borrow().upgrade() {
            self.update_results(&output);
        }
        let task = crate::backend::runtime().spawn(async move {
            let names = people.then(|| (client.clone(), request.query.clone(), scope.clone()));
            tokio::join!(
                async {
                    let (client, query, scope) = names?;
                    let page = Page {
                        size: 100,
                        token: String::new(),
                    };
                    Some(crate::backend::operation(client.search_people(query, page, scope)).await)
                },
                crate::backend::operation(async move {
                    if let Some(id) = person {
                        let page = client
                            .list_person_titles(
                                id,
                                request.query,
                                request.page.unwrap_or_default(),
                                scope,
                            )
                            .await?;
                        Ok(screenroom_client_core::SearchPage {
                            items: page.items,
                            next_page_token: page.next_page_token,
                            ..Default::default()
                        })
                    } else if titles {
                        client.search(request).await
                    } else {
                        Ok(screenroom_client_core::SearchPage::default())
                    }
                })
            )
        });
        let weak = Rc::downgrade(self);
        self.search_task.replace(Some(task.abort_handle()));
        gtk::glib::MainContext::default().spawn_local(async move {
            let result = task.await;
            let Some(app) = weak.upgrade() else {
                return;
            };
            let mut added = Vec::new();
            {
                let mut state = app.state.borrow_mut();
                if state.search_revision != revision
                    || state.screen != Screen::Search
                    || state.detail.is_some()
                {
                    return;
                }
                state.search_pending = false;
                let result = result.map(|(people, titles)| {
                    match people {
                        Some(Ok(page)) => state.people.accept(page),
                        Some(Err(_)) => state.people.paging.fail(),
                        None => {}
                    }
                    titles
                });
                match result {
                    Ok(Ok(response)) => {
                        let accepted = app.search_paging.borrow_mut().accept(
                            response.items.iter().map(|i| i.id.clone()),
                            response.next_page_token,
                        );
                        if let Ok(ids) = accepted {
                            added = ids;
                            state.result_ids = app.search_paging.borrow().ids.clone();
                            state.search_status =
                                search_notice(&response.degradation_reason).into();
                            if !append {
                                crate::catalog::install(crate::catalog::Catalog {
                                    libraries: crate::catalog::libraries(),
                                    ..Default::default()
                                });
                            }
                            crate::catalog::merge_items(response.items);
                        } else if !append {
                            eprintln!("Search page exceeded the item limit");
                            state.search_error = Some("Couldn’t load search results.".into());
                        }
                    }
                    failure => {
                        match failure {
                            Ok(Err(error)) => eprintln!("Search failed: {error}"),
                            Err(error) => eprintln!("Search task failed: {error}"),
                            Ok(Ok(_)) => unreachable!(),
                        }
                        if append {
                            app.search_paging.borrow_mut().fail();
                        } else {
                            state.search_error = Some("Couldn’t load search results.".into());
                        }
                    }
                }
            }
            if append {
                app.append_cards(true, &added);
                app.update_page_controls(true);
                if let Some(notice) = app.search_notice.borrow().upgrade() {
                    let state = app.state.borrow();
                    notice.set_text(&result_summary(&state));
                    notice.set_visible(!notice.text().is_empty());
                }
            } else if let Some(output) = app.search_results.borrow().upgrade() {
                app.update_results(&output);
            }
            app.request_artwork();
        });
    }
    pub fn cancel_search(&self) {
        self.state.borrow_mut().search_revision += 1;
        self.cancel_artwork();
        if let Some(task) = self.people_task.borrow_mut().take() {
            task.abort();
        }
        if let Some(task) = self.search_task.borrow_mut().take() {
            task.abort();
        }
    }
}
fn result_summary(state: &crate::state::State) -> String {
    let count = state.result_ids.len();
    let mut details = Vec::new();
    if count != 0 {
        details.push(format!(
            "Titles · {count} loaded in {}",
            state.library.label()
        ));
    }
    if !state.search_status.is_empty() {
        details.push(state.search_status.clone());
    }
    details.join(" · ")
}
fn upgrade(
    buttons: &[(usize, gtk::glib::WeakRef<gtk::CheckButton>)],
) -> Vec<(usize, gtk::CheckButton)> {
    buttons
        .iter()
        .filter_map(|(i, b)| b.upgrade().map(|button| (*i, button)))
        .collect()
}
fn sync_options(
    app: &App,
    types: &[(usize, gtk::CheckButton)],
    methods: &[(usize, gtk::CheckButton)],
) {
    let (type_values, method_values, title_only) = {
        let state = app.state.borrow();
        (state.types, state.methods, state.title_only)
    };
    for (i, button) in types {
        let i = *i;
        button.set_sensitive(!type_values[i] || type_values.iter().filter(|v| **v).count() > 1);
    }
    for (i, button) in methods {
        let i = *i;
        button.set_sensitive(
            !(i == 2 && title_only)
                && (!method_values[i] || method_values.iter().filter(|v| **v).count() > 1),
        );
        button.set_active(method_values[i]);
        if i == 0 {
            button.set_label(Some(if title_only {
                "Match title text"
            } else {
                "Match text in titles and details"
            }));
        }
    }
}
fn source_label(source: &str) -> String {
    match source {
        "all" => "All sources".into(),
        "jellyfin" => "Jellyfin".into(),
        _ => source.to_owned(),
    }
}
fn search_notice(reason: &str) -> &'static str {
    if reason.is_empty() {
        ""
    } else {
        "Matching by meaning is unavailable. Try words from the title."
    }
}

#[cfg(test)]
mod tests {
    use super::search_notice;

    #[test]
    fn search_notice_only_shows_when_matching_by_meaning_is_unavailable() {
        assert_eq!(search_notice(""), "");
        assert_eq!(
            search_notice("embedding_unavailable"),
            "Matching by meaning is unavailable. Try words from the title."
        );
    }
}
