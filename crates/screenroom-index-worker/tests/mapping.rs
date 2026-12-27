use screenroom_catalog_adapter::{
    MediaKind,
    jellyfin::{ApiKey, ConnectionConfig, Item, LiveJellyfin, Person},
};
use screenroom_index_worker::{live::map_item, mapping};
use std::collections::BTreeMap;

#[test]
fn real_media_kinds_are_explicit() {
    for (kind, name) in [
        (MediaKind::Movie, "movie"),
        (MediaKind::Series, "series"),
        (MediaKind::Season, "season"),
        (MediaKind::Episode, "episode"),
    ] {
        assert_eq!(mapping::kind(kind), name);
    }
}
#[tokio::test]
async fn jellyfin_mapping_keeps_provider_identity_hierarchy_and_document_without_enrichment() {
    let adapter = LiveJellyfin::from_api_key(
        ConnectionConfig {
            source_key: "owned".into(),
            base_url: "http://127.0.0.1:1".into(),
            timeout_ms: 1000,
            max_response_bytes: 4096,
        },
        ApiKey::new("test-only".into()).unwrap(),
    )
    .unwrap();
    let mut item = Item {
        id: adapter.public_id("episode"),
        external_id: "episode".into(),
        parent_external_id: Some("season".into()),
        kind: MediaKind::Episode,
        title: "Owned episode".into(),
        overview: Some("Source supplied overview".into()),
        year: Some(2026),
        index: Some(1),
        provider_ids: BTreeMap::from([("imdb".into(), "tt123".into())]),
        artwork: vec![],
        people: vec![],
        runtime_seconds: Some(120),
        release_date: Some("2026-03-01".into()),
        added_at: Some("2026-03-02T04:05:06.0000000Z".into()),
    };
    let write = map_item(&adapter, &item, "library").unwrap();
    assert_eq!(write.external_id, "episode");
    assert_eq!(write.parent_public_id, Some(adapter.public_id("season")));
    assert_eq!(write.external_ids[0].external_id, "tt123");
    assert!(write.document.contains("Source supplied overview"));
    assert_eq!(write.metadata["release_date"], "2026-03-01");
    assert_eq!(write.metadata["added_at"], "2026-03-02T04:05:06.0000000Z");
    assert!(write.credits.is_empty());
    assert!(write.metadata["metadata_rights"].is_null());
    assert_eq!(write.provenance["provider"], "jellyfin");

    let mut actor = Person {
        external_id: "person".into(),
        name: "Person".into(),
        department: "Cast",
        role: "Lead".into(),
        image_tag: Some("tag".into()),
    };
    item.people.push(actor.clone());
    actor.department = "Crew";
    actor.role = "Director".into();
    actor.image_tag = None;
    item.people.push(actor);
    let mapped = map_item(&adapter, &item, "library").unwrap();
    assert_ne!(mapped.content_hash, write.content_hash);
    assert_eq!(mapped.document, write.document);
    assert_eq!(mapped.credits[0].department, "Cast");
    assert_eq!(mapped.credits[1].department, "Crew");
    assert_eq!(mapped.credits[1].ordinal, 1);
    assert_eq!(mapped.credits[1].metadata["portrait_tag"], "tag");
    assert_eq!(
        mapped.metadata["provider_artwork_inputs"],
        serde_json::json!([])
    );
    item.people[0].image_tag = Some("invalid/tag".into());
    let changed = map_item(&adapter, &item, "library").unwrap();
    assert_ne!(changed.content_hash, mapped.content_hash);
    assert!(changed.credits[0].metadata.get("portrait_tag").is_none());
}
