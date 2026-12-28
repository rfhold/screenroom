use screenroom_client_core as core;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Movie,
    Series,
    Season,
    Episode,
    Collection,
    Other,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Movie => "Movie",
            Self::Series => "Series",
            Self::Season => "Season",
            Self::Episode => "Episode",
            Self::Collection => "Collection",
            Self::Other => "Title",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub year: u16,
    pub meta: String,
    pub runtime: Option<String>,
    pub runtime_ms: Option<u64>,
    pub overview: String,
    pub colors: (String, String),
    pub parent: Option<String>,
    pub progress: Option<u8>,
    pub watched: Option<bool>,
    pub rights: Value,
    pub metadata: Value,
    pub credits: Vec<core::Credit>,
    pub art: Option<Value>,
}
impl Item {
    pub fn is_watched(&self) -> bool {
        self.watched == Some(true)
    }
    pub fn playback_accessibility(&self, progress: Option<u8>) -> String {
        let mut labels = Vec::new();
        if let Some(watched) = self.watched {
            labels.push(if watched { "Watched" } else { "Unwatched" }.to_owned());
        }
        if let Some(progress) = progress {
            labels.push(format!("Playback progress {progress}%"));
        }
        labels.join(", ")
    }
    pub fn card_accessibility(&self, progress: Option<u8>) -> String {
        [
            self.title.clone(),
            self.kind.label().into(),
            self.meta.clone(),
            self.playback_accessibility(progress),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
    }
}
#[derive(Clone)]
pub struct Shelf {
    pub id: String,
    pub title: String,
    pub items: Vec<(String, Option<u8>)>,
    pub error: Option<&'static str>,
}
impl From<&core::HomeRow> for Shelf {
    fn from(row: &core::HomeRow) -> Self {
        Self {
            id: row.id.clone(),
            title: row.title.clone(),
            items: row
                .items
                .iter()
                .map(|item| {
                    (
                        item.id.clone(),
                        item.progress_percent.map(|p| p.min(100) as u8),
                    )
                })
                .collect(),
            error: row
                .read_error
                .as_ref()
                .map(|error| crate::presentation::row_error(&error.code)),
        }
    }
}

#[derive(Clone, Default)]
pub struct Catalog {
    pub items: Vec<Item>,
    pub libraries: Vec<core::MediaLibrary>,
    pub members: HashMap<String, Vec<String>>,
    pub children: HashMap<String, Vec<String>>,
    pub homes: HashMap<String, Vec<Shelf>>,
}
thread_local! { static DATA: RefCell<Catalog> = RefCell::default(); }
pub fn install(mut data: Catalog) {
    for ids in data.members.values_mut().chain(data.children.values_mut()) {
        let mut seen = std::collections::HashSet::new();
        ids.retain(|id| seen.insert(id.clone()));
    }
    DATA.with(|d| d.replace(data));
}
pub fn merge_items(items: Vec<core::Item>) {
    DATA.with(|data| {
        let mut data = data.borrow_mut();
        for item in items {
            if let Some(existing) = data.items.iter_mut().find(|i| i.id == item.id) {
                *existing = map_item(item, vec![]);
            } else {
                data.items.push(map_item(item, vec![]));
            }
        }
    });
}
pub fn catalog() -> Vec<Item> {
    DATA.with(|d| d.borrow().items.clone())
}
pub fn snapshot() -> Catalog {
    DATA.with(|d| d.borrow().clone())
}

impl Catalog {
    pub fn update_personal(&mut self, fresh: &core::Item) -> Option<Item> {
        let item = self.items.iter_mut().find(|i| i.id == fresh.id)?;
        item.watched = fresh.watched;
        item.progress = fresh.progress_percent.map(|p| p.min(100) as u8);
        for row in self.homes.values_mut().flatten() {
            for (id, progress) in &mut row.items {
                if id == &fresh.id {
                    *progress = item.progress;
                }
            }
        }
        Some(item.clone())
    }
}

pub fn update_personal(fresh: &core::Item) -> Option<Item> {
    DATA.with(|data| data.borrow_mut().update_personal(fresh))
}
pub fn home_rows(library: &str) -> Vec<Shelf> {
    DATA.with(|d| d.borrow().homes.get(library).cloned().unwrap_or_default())
}
pub fn libraries() -> Vec<core::MediaLibrary> {
    DATA.with(|d| d.borrow().libraries.clone())
}
pub fn members(library: &str) -> Vec<String> {
    DATA.with(|d| d.borrow().members.get(library).cloned().unwrap_or_default())
}
pub fn children(parent: &str) -> Vec<String> {
    DATA.with(|d| d.borrow().children.get(parent).cloned().unwrap_or_default())
}
pub fn replace_home(library: &str, rows: Vec<core::HomeRow>) {
    let shelves = rows.iter().map(Shelf::from).collect();
    merge_items(rows.into_iter().flat_map(|r| r.items).collect());
    DATA.with(|d| d.borrow_mut().homes.insert(library.into(), shelves));
}
pub fn append_page(library: &str, parent: Option<&str>, ids: Vec<String>, items: Vec<core::Item>) {
    merge_items(items);
    DATA.with(|d| {
        let mut data = d.borrow_mut();
        let entries = if let Some(parent) = parent {
            data.children.entry(parent.into()).or_default()
        } else {
            data.members.entry(library.into()).or_default()
        };
        for id in ids {
            if !entries.contains(&id) {
                entries.push(id);
            }
        }
    });
}
pub fn art_for(id: &str) -> Option<Value> {
    catalog()
        .into_iter()
        .find(|i| i.id == id)
        .and_then(|i| i.art)
}
pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
pub fn rating_labels(metadata: &Value) -> (String, String) {
    let provider = text(metadata, "ratingProvider");
    let provider = if provider.is_empty() {
        "Rating"
    } else {
        provider
    };
    let scale = metadata["ratingScale"].as_f64();
    let rating = metadata["rating"].as_f64().filter(|value| {
        value.is_finite()
            && *value >= 0.0
            && scale.is_none_or(|scale| scale.is_finite() && scale > 0.0 && *value <= scale)
    });
    match (rating, metadata["votes"].as_u64()) {
        (Some(rating), votes) => (
            if votes == Some(0) {
                format!("{provider} · Unrated")
            } else {
                match scale {
                    Some(scale) => format!("{provider} {rating:.1}/{scale}"),
                    None => format!("{provider} {rating:.1}"),
                }
            },
            match text(metadata, "retrievedAt") {
                "" => vote_count(votes),
                date => format!("{} · Rating as of {date}", vote_count(votes)),
            },
        ),
        _ => (
            format!("{provider} · Unrated"),
            "No rating available.".into(),
        ),
    }
}

fn vote_count(votes: Option<u64>) -> String {
    match votes {
        Some(1) => "1 vote".into(),
        Some(votes) => format!("{votes} votes"),
        None => "Vote count unavailable".into(),
    }
}
pub fn art_record(art: &core::Artwork) -> Value {
    json!({"id":art.id,"file":art.url,"label":art.label,"creator":art.creator,"license":art.license,"licenseUrl":art.license_url,"source":art.source,"type":art.kind})
}
pub fn provider_info(metadata: &Value) -> String {
    metadata["providers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            format!(
                "{} · {}{}",
                text(r, "provider"),
                crate::presentation::reference_status(text(r, "status")),
                if text(r, "url").is_empty() {
                    String::new()
                } else {
                    format!(" · {}", text(r, "url"))
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn kind(value: &str) -> Kind {
    match value {
        "Series" => Kind::Series,
        "Season" => Kind::Season,
        "Episode" => Kind::Episode,
        "Movie" => Kind::Movie,
        "collection" | "Collection" => Kind::Collection,
        _ => Kind::Other,
    }
}

#[test]
fn browse_categories_use_catalog_kinds() {
    assert_eq!(kind("Series"), Kind::Series);
    assert_eq!(kind("Movie"), Kind::Movie);
    assert_eq!(kind("collection"), Kind::Collection);
    assert_eq!(kind("Collection"), Kind::Collection);
    assert_eq!(kind("Box"), Kind::Other);
}

pub fn map_item(item: core::Item, credits: Vec<core::Credit>) -> Item {
    let rating = item.rating.as_ref();
    let rights = item.title_rights.unwrap_or_default();
    Item {
        id: item.id,
        title: item.title,
        kind: kind(&item.kind),
        year: item.year as u16,
        meta: item.subtitle,
        runtime_ms: item
            .runtime
            .as_ref()
            .and_then(|r| r.seconds)
            .map(|s| u64::from(s) * 1000),
        runtime: item.runtime.and_then(|runtime| {
            if !runtime.display.trim().is_empty() {
                return Some(runtime.display);
            }
            let minutes = (runtime.seconds?.saturating_add(30)) / 60;
            match (minutes / 60, minutes % 60) {
                (0, 0) => None,
                (0, m) => Some(format!("{m}m")),
                (h, 0) => Some(format!("{h}h")),
                (h, m) => Some(format!("{h}h {m}m")),
            }
        }),
        overview: item.overview,
        colors: (
            item.colors.first().cloned().unwrap_or("#303038".into()),
            item.colors.get(1).cloned().unwrap_or("#505058".into()),
        ),
        parent: item.parent_id,
        progress: item.progress_percent.map(|v| v.min(100) as u8),
        watched: item.watched,
        rights: json!({"rights":rights.label,"note":rights.note,"source":rights.source,"license":rights.license_url,"attribution":rights.attribution}),
        metadata: json!({"rating":rating.map(|r| r.value),"ratingProvider":rating.map(|r| r.provider.clone()),"ratingScale":rating.map(|r| r.scale),"votes":rating.and_then(|r| r.votes),"retrievedAt":rating.map(|r| r.retrieved_at.clone()),"date":item.release_date,"providers":item.provider_references,"rights":item.metadata_rights,"metadataRetrievedAt":item.metadata_retrieved_at,"notes":item.provenance_notes}),
        credits,
        art: item.artwork.as_ref().map(art_record),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn confirmed_refresh_replaces_only_personal_fields_even_when_unknown() {
        let mut episode = core::Item {
            id: "episode".into(),
            title: "Original title".into(),
            watched: Some(false),
            progress_percent: Some(50),
            ..Default::default()
        };
        let mut data = Catalog {
            items: vec![map_item(episode.clone(), vec![core::Credit::default()])],
            ..Default::default()
        };
        episode.title.clear();
        episode.watched = Some(true);
        episode.progress_percent = None;
        let refreshed = data.update_personal(&episode).unwrap();
        assert_eq!(refreshed.title, "Original title");
        assert_eq!(refreshed.credits.len(), 1);
        assert_eq!(refreshed.watched, Some(true));
        assert_eq!(refreshed.progress, None);
        episode.watched = None;
        assert_eq!(data.update_personal(&episode).unwrap().watched, None);
        episode.id = "different episode".into();
        assert!(data.update_personal(&episode).is_none());
    }
    use super::*;
    #[test]
    fn watched_state_is_explicit_and_independent_of_progress() {
        for watched in [None, Some(false), Some(true), Some(false), None, Some(true)] {
            let mapped = map_item(
                core::Item {
                    id: "stable-item".into(),
                    watched,
                    progress_percent: Some(100),
                    ..Default::default()
                },
                vec![],
            );
            assert_eq!(mapped.watched, watched);
            assert_eq!(mapped.is_watched(), watched == Some(true));
            assert_eq!(
                mapped.playback_accessibility(None).contains("Unwatched"),
                watched == Some(false)
            );
            let label = mapped.card_accessibility(mapped.progress);
            assert_eq!(
                label.matches("Watched").count(),
                usize::from(watched == Some(true))
            );
            assert!(label.contains("Playback progress 100%"));
            assert_eq!(mapped.id, "stable-item");
        }
        let mapped = map_item(
            core::Item {
                watched: Some(true),
                ..Default::default()
            },
            vec![],
        );
        assert_eq!(mapped.playback_accessibility(None), "Watched");
    }
    #[test]
    fn arbitrary_provider_scale_and_metadata_survive_mapping() {
        let mapped = map_item(
            core::Item {
                id: "unfamiliar-title".into(),
                colors: vec!["#123456".into(), "#abcdef".into()],
                rating: Some(core::Rating {
                    provider: "Local Review Board".into(),
                    value: 3.5,
                    scale: 5.0,
                    votes: None,
                    retrieved_at: "rating-date".into(),
                }),
                provider_references: vec![core::ProviderReference {
                    provider: "Other catalog".into(),
                    status: "Archived".into(),
                    url: "https://example.org/item".into(),
                }],
                metadata_rights: Some(core::Rights {
                    label: "Separate metadata terms".into(),
                    ..Default::default()
                }),
                metadata_retrieved_at: "metadata-date".into(),
                provenance_notes: vec!["Server correction".into()],
                ..Default::default()
            },
            vec![],
        );
        assert_eq!(mapped.colors, ("#123456".into(), "#abcdef".into()));
        assert_eq!(
            rating_labels(&mapped.metadata).0,
            "Local Review Board 3.5/5"
        );
        assert_eq!(
            mapped.metadata["rights"]["label"],
            "Separate metadata terms"
        );
        assert_eq!(mapped.metadata["metadataRetrievedAt"], "metadata-date");
        assert_eq!(mapped.metadata["notes"][0], "Server correction");
        let providers = provider_info(&mapped.metadata);
        assert_eq!(
            providers,
            "Other catalog · Archived · https://example.org/item"
        );
        assert!(!providers.contains("Jellyfin"));
    }
    #[test]
    fn absent_rating_keeps_independent_metadata_provenance() {
        let mapped = map_item(
            core::Item {
                metadata_retrieved_at: "metadata-only-date".into(),
                metadata_rights: Some(core::Rights {
                    note: "Metadata only".into(),
                    ..Default::default()
                }),
                ..Default::default()
            },
            vec![],
        );
        assert_eq!(rating_labels(&mapped.metadata).0, "Rating · Unrated");
        assert_eq!(mapped.metadata["metadataRetrievedAt"], "metadata-only-date");
        assert_eq!(mapped.metadata["rights"]["note"], "Metadata only");
        assert_eq!(provider_info(&mapped.metadata), "");
    }
}
