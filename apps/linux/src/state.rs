use crate::catalog::{Item, Kind};
use screenroom_client_core::{Credit, CreditPage};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchMode {
    #[default]
    All,
    Titles,
    People,
}

#[derive(Clone, Default)]
pub struct People {
    pub entries: Vec<Credit>,
    pub paging: crate::paging::Paging,
}
impl People {
    pub fn accept(&mut self, page: CreditPage) {
        if let Ok(added) = self.paging.accept(
            page.credits.iter().map(|p| p.id.clone()),
            page.next_page_token,
        ) {
            let mut ids = added.into_iter().collect::<std::collections::HashSet<_>>();
            self.entries
                .extend(page.credits.into_iter().filter(|p| ids.remove(&p.id)));
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Library(pub String);
impl Library {
    pub fn id(&self) -> String {
        self.0.clone()
    }
    pub fn label(&self) -> String {
        crate::catalog::libraries()
            .iter()
            .find(|l| l.id == self.0)
            .map(|l| l.title.clone())
            .unwrap_or_else(|| {
                if self.0.is_empty() {
                    "All libraries".into()
                } else {
                    self.0.clone()
                }
            })
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Browse,
    Search,
}
#[derive(Clone)]
pub struct State {
    pub category: Option<Kind>,
    pub screen: Screen,
    pub library: Library,
    pub path: Vec<String>,
    pub detail: Option<String>,
    pub expanded: bool,
    pub query: String,
    pub mode: SearchMode,
    pub person: Option<Credit>,
    pub people: People,
    pub search_pending: bool,
    pub query_debouncing: bool,
    pub search_revision: u64,
    pub types: [bool; 3],
    pub methods: [bool; 3],
    pub title_only: bool,
    pub settings: bool,
    pub source: String,
    pub search_origin: bool,
    pub result_ids: Vec<String>,
    pub search_error: Option<String>,
    pub search_status: String,
}
impl Default for State {
    fn default() -> Self {
        Self {
            screen: Screen::Home,
            category: None,
            library: Library::default(),
            path: vec![],
            detail: None,
            expanded: false,
            query: String::new(),
            mode: SearchMode::All,
            person: None,
            people: People::default(),
            search_pending: false,
            query_debouncing: false,
            search_revision: 0,
            types: [true, true, false],
            methods: [true; 3],
            title_only: false,
            settings: false,
            source: String::new(),
            search_origin: false,
            result_ids: vec![],
            search_error: None,
            search_status: String::new(),
        }
    }
}
impl State {
    pub fn restore(&mut self, mut saved: Self) {
        saved.search_revision = self
            .search_revision
            .max(saved.search_revision)
            .wrapping_add(1);
        saved.query_debouncing = false;
        if saved.people.paging.busy && saved.people.paging.next.is_empty() {
            saved.people.paging.fail();
        }
        saved.people.paging.busy = false;
        *self = saved;
    }
    pub fn apply_capabilities(
        &mut self,
        capabilities: &screenroom_client_core::SearchCapabilities,
    ) {
        for (index, kind) in ["movie", "series", "episode"].iter().enumerate() {
            self.types[index] &= capabilities
                .types
                .iter()
                .any(|value| value.eq_ignore_ascii_case(kind));
        }
        if !self.types.iter().any(|value| *value)
            && let Some(index) = ["movie", "series", "episode"].iter().position(|kind| {
                capabilities
                    .types
                    .iter()
                    .any(|value| value.eq_ignore_ascii_case(kind))
            })
        {
            self.types[index] = true;
        }
        for (index, method) in ["text", "fuzzy", "semantic"].iter().enumerate() {
            self.methods[index] &= capabilities.methods.iter().any(|value| value == method);
        }
        if !self.methods.iter().any(|value| *value)
            && let Some(index) = ["text", "fuzzy", "semantic"]
                .iter()
                .position(|method| capabilities.methods.iter().any(|value| value == method))
        {
            self.methods[index] = true;
        }
        self.title_only &= capabilities
            .methods
            .iter()
            .any(|value| value == "title_only");
        if !capabilities.sources.contains(&self.source) {
            self.source = capabilities.sources.first().cloned().unwrap_or_default();
        }
    }
    pub fn fresh_search(&mut self, library: Library) {
        self.navigate(Screen::Search, library);
        self.person = None;
        self.mode = SearchMode::All;
        self.people = People::default();
        self.search_error = None;
        self.search_status.clear();
        self.query.clear();
        self.settings = false;
        self.result_ids.clear();
    }
    pub fn has_query(&self) -> bool {
        self.person.is_some() || !self.query.trim().is_empty()
    }
    pub fn wants_people(&self) -> bool {
        self.person.is_none() && self.mode != SearchMode::Titles && self.has_query()
    }
    pub fn edit_query(&mut self, query: String) -> u64 {
        self.search_revision += 1;
        self.search_pending = self.person.is_some() || !query.trim().is_empty();
        self.people = People::default();
        self.search_status.clear();
        self.query_debouncing = self.search_pending;
        self.query = query;
        self.result_ids.clear();
        self.search_error = None;
        self.search_revision
    }
    pub fn settle_query(&mut self, revision: u64) -> bool {
        if revision != self.search_revision || !self.query_debouncing {
            return false;
        }
        self.query_debouncing = false;
        true
    }
    pub fn navigate(&mut self, screen: Screen, library: Library) {
        self.search_revision += 1;
        self.search_pending = false;
        self.query_debouncing = false;
        self.screen = screen;
        self.category = None;
        self.library = library;
        self.path.clear();
        self.detail = None;
        self.search_origin = false;
    }
    pub fn open(&mut self, id: &str, items: &[Item]) {
        let Some(item) = items.iter().find(|i| i.id == id) else {
            return;
        };
        match item.kind {
            Kind::Movie | Kind::Episode | Kind::Collection | Kind::Other => {
                self.detail = Some(id.into())
            }
            Kind::Series | Kind::Season => {
                self.search_origin |= self.screen == Screen::Search;
                self.screen = Screen::Browse;
                self.path = item
                    .parent
                    .iter()
                    .cloned()
                    .chain(std::iter::once(id.into()))
                    .collect();
                self.detail = None;
            }
        }
    }
    pub fn resolve_episode(&mut self, items: &[Item]) {
        let Some(episode) = items
            .iter()
            .find(|i| Some(&i.id) == self.detail.as_ref() && i.kind == Kind::Episode)
        else {
            return;
        };
        if let Some(season) = items
            .iter()
            .find(|i| Some(&i.id) == episode.parent.as_ref() && i.kind == Kind::Season)
        {
            self.search_origin |= self.screen == Screen::Search;
            self.screen = Screen::Browse;
            self.path = season
                .parent
                .iter()
                .cloned()
                .chain([season.id.clone()])
                .collect();
        }
    }
    pub fn season_selection<'a>(&self, items: &'a [Item]) -> Option<&'a Item> {
        let season = self.path.last()?;
        let selected = self.detail.as_ref()?;
        items.iter().find(|item| {
            item.kind == Kind::Episode
                && &item.id == selected
                && item.parent.as_ref() == Some(season)
        })
    }
    pub fn season_panel<'a>(&self, items: &'a [Item]) -> Option<&'a Item> {
        self.season_selection(items).or_else(|| {
            items
                .iter()
                .find(|item| item.kind == Kind::Season && Some(&item.id) == self.path.last())
        })
    }

    pub fn toggle_episode(&mut self, id: &str, items: &[Item]) -> bool {
        let Some(season) = self.path.last() else {
            return false;
        };
        if self.screen != Screen::Browse
            || !items.iter().any(|item| {
                item.kind == Kind::Episode && item.id == id && item.parent.as_ref() == Some(season)
            })
        {
            return false;
        }
        self.detail = (self.detail.as_deref() != Some(id)).then(|| id.to_owned());
        true
    }
    pub fn toggle_type(&mut self, index: usize) {
        toggle_required(&mut self.types, index);
    }
    pub fn toggle_method(&mut self, index: usize) {
        if index != 2 || !self.title_only {
            toggle_required(&mut self.methods, index);
        }
    }
    pub fn toggle_title_only(&mut self) {
        self.title_only = !self.title_only;
        if self.title_only {
            self.methods[2] = false;
            if !self.methods[0] && !self.methods[1] {
                self.methods[0] = true;
            }
        }
    }
    pub fn results(&self, items: &[Item]) -> Vec<usize> {
        if self.search_pending {
            return vec![];
        }
        self.result_ids
            .iter()
            .filter_map(|id| items.iter().position(|i| &i.id == id))
            .collect()
    }
}
fn toggle_required(values: &mut [bool; 3], index: usize) {
    if !values[index] || values.iter().filter(|v| **v).count() > 1 {
        values[index] = !values[index];
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn person_filter_allows_blank_terms_and_restores_the_people_search() {
        let mut state = State::default();
        state.fresh_search(Library("library".into()));
        assert!(!state.wants_people());
        let revision = state.edit_query("Alex".into());
        assert!(state.wants_people());
        assert!(state.settle_query(revision));
        state.mode = SearchMode::Titles;
        assert!(!state.wants_people());
        state.mode = SearchMode::People;
        let person = Credit {
            id: "person".into(),
            name: "Alex".into(),
            ..Default::default()
        };
        state.people.entries.push(person.clone());
        let history = state.clone();
        state.fresh_search(state.library.clone());
        state.person = Some(person);
        let filtered = state.edit_query(String::new());
        assert!(state.has_query() && !state.wants_people() && state.search_pending);
        let narrowed = state.edit_query("Movie".into());
        assert!(!state.settle_query(filtered));
        assert!(state.settle_query(narrowed));
        assert_eq!(state.person.as_ref().unwrap().id, "person");
        state.restore(history);
        assert!(state.search_revision > narrowed);
        assert!(state.mode == SearchMode::People && state.wants_people());
        assert_eq!(state.query, "Alex");
        assert_eq!(state.library.id(), "library");
        assert_eq!(state.people.entries[0].id, "person");
        assert!(state.person.is_none());
    }
    #[test]
    fn people_pages_keep_namesakes_and_ignore_duplicate_ids() {
        let mut people = People::default();
        let page = |ids: &[&str]| CreditPage {
            next_page_token: "next".into(),
            credits: ids
                .iter()
                .map(|id| Credit {
                    id: id.to_string(),
                    name: "Alex".into(),
                    ..Default::default()
                })
                .collect(),
        };
        people.accept(page(&["a", "a", "b"]));
        assert_eq!(people.paging.begin().as_deref(), Some("next"));
        people.paging.fail();
        assert_eq!(people.paging.begin().as_deref(), Some("next"));
        people.accept(page(&["b", "c"]));
        assert!(people.paging.stopped);
        assert_eq!(
            people
                .entries
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
    }
    #[test]
    fn history_restores_scope_search_options_results_and_invalidates_old_reads() {
        let mut state = State::default();
        state.navigate(Screen::Search, Library("library-a".into()));
        state.source = "jellyfin".into();
        state.query = "a query".into();
        state.types = [false, false, true];
        state.methods = [false, true, false];
        state.result_ids = vec!["episode-a".into()];
        let saved_revision = state.search_revision;
        let saved = state.clone();
        state.navigate(Screen::Browse, Library("library-b".into()));
        let departed_revision = state.search_revision;
        state.restore(saved);
        assert!(state.search_revision > saved_revision);
        assert!(state.search_revision > departed_revision);
        assert!(state.screen == Screen::Search);
        assert_eq!(state.library.id(), "library-a");
        assert_eq!(state.source, "jellyfin");
        assert_eq!(state.query, "a query");
        assert_eq!(state.types, [false, false, true]);
        assert_eq!(state.methods, [false, true, false]);
        assert_eq!(state.result_ids, ["episode-a"]);
    }
    #[test]
    fn library_identity_and_order_are_server_owned() {
        use crate::catalog::{self, Catalog};
        use screenroom_client_core::MediaLibrary;
        let library = Library("strange-id".into());
        let libraries = vec![
            MediaLibrary {
                id: "other".into(),
                title: "First".into(),
            },
            MediaLibrary {
                id: "strange-id".into(),
                title: "Documentaries".into(),
            },
        ];
        let members = std::collections::HashMap::from([(
            "strange-id".into(),
            vec!["series-as-returned".into(), "movie-as-returned".into()],
        )]);
        catalog::install(Catalog {
            libraries: libraries.clone(),
            members: members.clone(),
            ..Default::default()
        });
        assert_eq!(library.label(), "Documentaries");
        assert_eq!(catalog::members(&library.id()), members["strange-id"]);
        let mut reordered = libraries;
        reordered.reverse();
        catalog::install(Catalog {
            libraries: reordered,
            ..Default::default()
        });
        assert_eq!(library.id(), "strange-id");
        assert_eq!(library.label(), "Documentaries");
        assert_eq!(catalog::libraries()[0].id, "strange-id");
    }
    #[test]
    fn capability_subsets_and_source_reordering_preserve_supported_choices() {
        use screenroom_client_core::SearchCapabilities;
        let mut state = State::default();
        let mut caps = SearchCapabilities {
            types: vec!["Episode".into()],
            methods: vec!["fuzzy".into()],
            sources: vec!["archive".into(), "regional".into()],
            maximum_query_length: 23,
            semantic_description: "Server explanation".into(),
        };
        state.apply_capabilities(&caps);
        assert_eq!(state.types, [false, false, true]);
        assert_eq!(state.methods, [false, true, false]);
        assert_eq!(state.source, "archive");
        caps.sources.reverse();
        state.apply_capabilities(&caps);
        assert_eq!(state.source, "archive");
        assert_eq!(caps.maximum_query_length, 23);
        assert_eq!(caps.semantic_description, "Server explanation");
    }
    #[test]
    fn stale_search_revisions_are_rejected() {
        let mut s = State::default();
        let old = s.edit_query("one".into());
        let current = s.edit_query("two".into());
        assert!(!s.settle_query(old));
        assert!(s.settle_query(current));
        s.navigate(Screen::Home, Library::default());
        assert!(!s.settle_query(current));
    }
    #[test]
    fn required_options_and_title_guard() {
        let mut s = State::default();
        s.toggle_type(0);
        s.toggle_type(1);
        assert_eq!(s.types, [false, true, false]);
        s.methods = [false, false, true];
        s.toggle_title_only();
        assert_eq!(s.methods, [true, false, false]);
        s.toggle_title_only();
        assert!(!s.methods[2]);
    }
    #[test]
    fn navigation_uses_ids_after_record_reordering() {
        use crate::catalog::map_item;
        use screenroom_client_core::Item;
        let season = map_item(
            Item {
                id: "season-x".into(),
                parent_id: Some("series-x".into()),
                kind: "Season".into(),
                ..Item::default()
            },
            vec![],
        );
        let episode = map_item(
            Item {
                id: "episode-x".into(),
                parent_id: Some("season-x".into()),
                kind: "Episode".into(),
                ..Item::default()
            },
            vec![],
        );
        let mut records = vec![episode, season];
        let mut state = State::default();
        state.open("season-x", &records);
        assert_eq!(state.path, ["series-x", "season-x"]);
        records.reverse();
        state.open("episode-x", &records);
        assert_eq!(state.detail.as_deref(), Some("episode-x"));
        state.navigate(Screen::Search, Library::default());
        state.open("episode-x", &records);
        state.resolve_episode(&records);
        assert_eq!(state.path, ["series-x", "season-x"]);
        assert_eq!(state.detail.as_deref(), Some("episode-x"));
        assert!(state.search_origin);
    }
    #[test]
    fn episode_switches_and_deselection_keep_the_season_and_search_origin() {
        let items = [
            ("season", "series", "Season"),
            ("first", "season", "Episode"),
            ("second", "season", "Episode"),
            ("other", "different", "Episode"),
        ]
        .into_iter()
        .map(|(id, parent, kind)| {
            crate::catalog::map_item(
                screenroom_client_core::Item {
                    id: id.into(),
                    parent_id: Some(parent.into()),
                    kind: kind.into(),
                    ..Default::default()
                },
                Vec::new(),
            )
        })
        .collect::<Vec<_>>();
        let mut state = State {
            screen: Screen::Search,
            ..Default::default()
        };
        state.open("first", &items);
        state.resolve_episode(&items);
        assert_eq!(state.season_selection(&items).unwrap().id, "first");
        assert_eq!(state.season_panel(&items).unwrap().kind, Kind::Episode);
        for id in ["second", "first", "second"] {
            assert!(state.toggle_episode(id, &items));
            assert_eq!(state.season_selection(&items).unwrap().id, id);
            assert_eq!(state.path, ["series", "season"]);
        }
        assert!(!state.toggle_episode("other", &items));
        assert_eq!(state.season_selection(&items).unwrap().id, "second");
        assert!(state.toggle_episode("second", &items));
        assert!(state.detail.is_none());
        assert_eq!(state.season_panel(&items).unwrap().id, "season");
        assert!(state.search_origin);
        assert_eq!(state.path, ["series", "season"]);
    }
    #[test]
    fn deep_episode_selection_does_not_consume_siblings_or_change_pending_page() {
        let mut page = crate::paging::Paging::default();
        page.accept((1..=100).map(|n| n.to_string()), "more".into())
            .unwrap();
        page.accept((101..=200).map(|n| n.to_string()), "next".into())
            .unwrap();
        let items = page
            .ids
            .iter()
            .map(|id| {
                crate::catalog::map_item(
                    screenroom_client_core::Item {
                        id: id.clone(),
                        parent_id: Some("s".into()),
                        kind: "Episode".into(),
                        ..Default::default()
                    },
                    Vec::new(),
                )
            })
            .collect::<Vec<_>>();
        let mut state = State {
            screen: Screen::Browse,
            path: vec!["s".into()],
            ..Default::default()
        };
        for id in ["170", "200", "1", "170"] {
            assert!(state.toggle_episode(id, &items));
            assert_eq!(state.season_panel(&items).unwrap().id, id);
        }
        assert_eq!(page.ids.len(), 200);
        assert_eq!(page.begin().as_deref(), Some("next"));
    }
    #[test]
    fn query_debounce_and_network_pending_are_distinct() {
        let mut state = State::default();
        let revision = state.edit_query("query".into());
        state.toggle_type(2);
        assert!(state.query_debouncing);
        assert!(state.settle_query(revision));
        assert!(state.search_pending);
        assert!(!state.query_debouncing);
        assert!(!state.settle_query(revision));
    }
    #[test]
    fn unknown_votes_preserve_the_numeric_rating() {
        use crate::catalog::rating_labels;
        use serde_json::json;
        let (score, info) = rating_labels(
            &json!({"rating":6.1,"ratingProvider":"Provider","ratingScale":10,"votes":null,"retrievedAt":"2026-11-07"}),
        );
        assert_eq!(score, "Provider 6.1/10");
        assert_eq!(info, "Vote count unavailable · Rating as of 2026-11-07");
    }
    #[test]
    fn zero_votes_are_explicitly_unrated() {
        use crate::catalog::rating_labels;
        use serde_json::json;
        assert_eq!(
            rating_labels(
                &json!({"rating":0,"ratingProvider":"Provider","ratingScale":10,"votes":0})
            )
            .0,
            "Provider · Unrated"
        );
        assert_eq!(rating_labels(&json!({"rating":0,"votes":0})).1, "0 votes");
    }
    #[test]
    fn absent_rating_does_not_invent_a_score() {
        use crate::catalog::rating_labels;
        use serde_json::json;
        for record in [json!({}), json!({"rating":null,"votes":null})] {
            assert_eq!(
                rating_labels(&record),
                ("Rating · Unrated".into(), "No rating available.".into())
            );
        }
    }
    #[test]
    fn invalid_ratings_never_become_scores() {
        use serde_json::json;
        for record in [
            json!({"rating": -1, "ratingScale": 10}),
            json!({"rating": 11, "ratingScale": 10}),
            json!({"rating": 1, "ratingScale": 0}),
            json!({"rating": 1, "ratingScale": -5}),
        ] {
            assert_eq!(crate::catalog::rating_labels(&record).0, "Rating · Unrated");
        }
    }
}
