//! Real Jellyfin mapping and private provider connections.
use crate::{Worker, mapping};
use screenroom_backend::{
    Error, Result,
    catalog::{CreditWrite, ExternalIdWrite, ItemWrite},
    embedding::{DOCUMENT_VERSION, MAX_INPUT_CHARS, input_hash, preprocess},
    ingest::Claim,
    media::{
        ArtworkInputManifest, ArtworkInputWrite, ArtworkReferenceInput, ArtworkVariant,
        ArtworkVariantInput, ValidatedImage,
    },
};
use screenroom_catalog_adapter::jellyfin::{Artwork, Item, LiveJellyfin, Person};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

impl Worker {
    pub fn with_connections(
        mut self,
        connections: screenroom_backend::connections::ConnectionRepository,
    ) -> Self {
        self.connections = connections;
        self
    }
    pub(crate) async fn provider(
        &self,
        claim: &Claim,
        source: &str,
    ) -> Result<Option<LiveJellyfin>> {
        use screenroom_backend::ingest::{
            OperationClass, RequestErrorClass, RequestOutcome, RequestOutcomeWrite,
        };
        let mut resolved = self.connections.resolve_for_indexing(source).await?;
        resolved.provider = self.transport(claim).provider(resolved.provider);
        let receipt = self
            .ingest
            .reserve_work_request(claim, OperationClass::Discovery)
            .await?;
        let result = resolved.provider.server_identity().await;
        if let Err(screenroom_catalog_adapter::jellyfin::Error::RateLimited {
            retry_after_seconds,
        }) = &result
        {
            self.ingest
                .defer_work(
                    claim,
                    &RequestOutcomeWrite {
                        receipt_id: receipt.id,
                        outcome: RequestOutcome::Retryable,
                        error_class: Some(RequestErrorClass::Throttled),
                    },
                    retry_after_seconds.unwrap_or(60).clamp(1, 86400) as i32,
                )
                .await?;
            return Ok(None);
        }
        let failure = match result {
            Ok(identity) if resolved.validate_identity(&identity).is_ok() => None,
            Ok(_) => Some((RequestErrorClass::Invalid, false)),
            Err(error) => Some(crate::full::provider_failure(&error)),
        };
        self.ingest
            .record_work_outcome(
                claim,
                &RequestOutcomeWrite {
                    receipt_id: receipt.id,
                    outcome: match failure {
                        None => RequestOutcome::Success,
                        Some((_, true)) => RequestOutcome::Retryable,
                        Some((_, false)) => RequestOutcome::Permanent,
                    },
                    error_class: failure.map(|(class, _)| class),
                },
            )
            .await?;
        if let Some((_, retryable)) = failure {
            self.ingest
                .fail(
                    claim,
                    if retryable {
                        screenroom_backend::queue::FailureClass::Transient
                    } else {
                        screenroom_backend::queue::FailureClass::Permanent
                    },
                    "connection_identity",
                    None,
                )
                .await?;
            return Ok(None);
        }
        self.providers.lock().await.insert(
            source.into(),
            (std::time::Instant::now(), resolved.provider.clone()),
        );
        Ok(Some(resolved.provider))
    }
    /// One verified client per source, shared by the image lanes and checked again
    /// every minute, so an image costs one request and not two.
    pub(crate) async fn shared_provider(
        &self,
        claim: &Claim,
        source: &str,
    ) -> Result<Option<LiveJellyfin>> {
        use screenroom_catalog_adapter::jellyfin::Error as ProviderError;
        let mut providers = self.providers.lock().await;
        let fresh = providers
            .get(source)
            .filter(|(checked, _)| checked.elapsed() < std::time::Duration::from_secs(60))
            .map(|(_, provider)| provider.clone());
        let provider = if let Some(provider) = fresh {
            provider
        } else {
            let resolved = self.connections.resolve_for_indexing(source).await?;
            let provider = self.transport(claim).provider(resolved.provider.clone());
            let verified = self
                .image_request(
                    claim,
                    screenroom_backend::ingest::OperationClass::Discovery,
                    async {
                        let identity = provider.server_identity().await?;
                        resolved
                            .validate_identity(&identity)
                            .map_err(|_| ProviderError::InvalidServerIdentity)
                    },
                )
                .await?;
            if verified.is_none() {
                return Ok(None);
            }
            providers.insert(source.into(), (std::time::Instant::now(), provider.clone()));
            provider
        };
        Ok(Some(self.transport(claim).provider(provider)))
    }
}

pub(crate) fn credits(people: &[Person]) -> Vec<CreditWrite> {
    let portraits: std::collections::BTreeMap<_, _> = people
        .iter()
        .filter_map(|person| {
            let tag = person.image_tag.as_deref()?;
            (valid_artwork_part(tag) && valid_artwork_part(&person.external_id))
                .then_some((&person.external_id, tag))
        })
        .collect();
    people
        .iter()
        .enumerate()
        .map(|(ordinal, person)| {
            let mut metadata = json!({});
            if let Some(tag) = portraits.get(&person.external_id) {
                metadata["portrait_tag"] = json!(tag);
            }
            CreditWrite {
                external_id: person.external_id.clone(),
                name: person.name.clone(),
                metadata,
                department: person.department.into(),
                role: person.role.clone(),
                ordinal: ordinal as i32,
            }
        })
        .collect()
}

pub(crate) fn metadata_hash(metadata: &Value, credits: &[CreditWrite]) -> Vec<u8> {
    let mut hash = Sha256::new();
    hash.update(metadata.to_string());
    hash.update(json!(credits).to_string());
    hash.finalize().to_vec()
}

pub fn map_item(adapter: &LiveJellyfin, item: &Item, library: &str) -> Result<ItemWrite> {
    let credits = credits(&item.people);
    let metadata = json!({"id":item.id,"kind":mapping::kind(item.kind),"title":item.title,"subtitle":"",
        "overview":item.overview,"year":item.year,"release_date":item.release_date,"added_at":item.added_at,"index":item.index,"runtime":item.runtime_seconds.map(|seconds|json!({"seconds":seconds})),
        "parent_id":item.parent_external_id.as_deref().map(|p|adapter.public_id(p)),
        "provider_ids":item.provider_ids,"provider_references":item.provider_ids.iter().map(|(provider,id)|json!({"provider":provider,"status":"source_supplied","url":reference_url(provider,id,item.kind).unwrap_or_default()})).collect::<Vec<_>>(),"tags":[],"artwork_keys":item.artwork.iter().map(artwork_key).collect::<Vec<_>>(),
        "provider_artwork_inputs":item.artwork.iter().filter(|a|valid_artwork(a)).map(|a|json!({"item_id":a.item_id,"kind":a.kind,"tag":a.tag})).collect::<Vec<_>>(),
        "artwork_availability":if item.artwork.is_empty(){"missing"}else{"pending"},
        "title_rights":null,"metadata_rights":null,"metadata_retrieved_at":null,"rating":null});
    let document = preprocess(&format!(
        "{} {}",
        item.title,
        item.overview.as_deref().unwrap_or("")
    ))
    .chars()
    .take(MAX_INPUT_CHARS)
    .collect::<String>();
    Ok(ItemWrite {
        public_id: item.id.clone(),
        kind: mapping::kind(item.kind).into(),
        parent_public_id: item
            .parent_external_id
            .as_deref()
            .map(|p| adapter.public_id(p)),
        external_id: item.external_id.clone(),
        source_revision: None,
        content_hash: metadata_hash(&metadata, &credits),
        metadata,
        provenance: json!({"provider":"jellyfin","license":null,"retrieved_at":null}),
        library_external_ids: vec![library.into()],
        external_ids: item
            .provider_ids
            .iter()
            .map(|(provider, id)| ExternalIdWrite {
                provider: provider.clone(),
                entity_kind: mapping::kind(item.kind).into(),
                external_id: id.clone(),
                evidence: json!({"provider":"jellyfin"}),
            })
            .collect(),
        credits,
        document_title: item.title.clone(),
        document,
        document_version: DOCUMENT_VERSION,
    })
}
fn reference_url(
    provider: &str,
    id: &str,
    kind: screenroom_catalog_adapter::MediaKind,
) -> Option<String> {
    use screenroom_catalog_adapter::MediaKind;
    let digits = |value: &str| {
        !value.is_empty()
            && value.len() <= 20
            && value.bytes().all(|b| b.is_ascii_digit())
            && value.bytes().any(|b| b != b'0')
    };
    if provider.eq_ignore_ascii_case("imdb") && id.strip_prefix("tt").is_some_and(digits) {
        return Some(format!("https://www.imdb.com/title/{id}/"));
    }
    if provider.eq_ignore_ascii_case("tmdb") && digits(id) {
        let entity = match kind {
            MediaKind::Movie => "movie",
            MediaKind::Series => "tv",
            // Episode/season IDs are not series IDs, and no series TMDB context is supplied.
            MediaKind::Episode | MediaKind::Season => return None,
        };
        return Some(format!("https://www.themoviedb.org/{entity}/{id}"));
    }
    None
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn artwork_key(art: &Artwork) -> String {
    format!(
        "live:{}",
        hex(&input_hash(&format!("{}:{}", art.item_id, art.kind)))
    )
}
pub(crate) fn valid_artwork(art: &Artwork) -> bool {
    [&art.item_id, &art.kind, &art.tag]
        .iter()
        .all(|s| valid_artwork_part(s))
}
fn valid_artwork_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
pub(crate) fn parse_artwork(rights: &Value) -> Result<Artwork> {
    let get = |key| {
        rights
            .get("provider_input")
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(Error::Invalid("artwork input"))
    };
    let art = Artwork {
        item_id: get("item_id")?,
        kind: get("kind")?,
        tag: get("tag")?,
    };
    if !valid_artwork(&art) {
        return Err(Error::Invalid("artwork input"));
    }
    Ok(art)
}
fn artwork_reference(art: &Artwork) -> ArtworkReferenceInput {
    let kind = match art.kind.as_str() {
        "Portrait" => "portrait",
        "Primary" => "poster",
        "Thumb" => "thumbnail",
        "Logo" => "logo",
        _ => "backdrop",
    };
    ArtworkReferenceInput {
        source_artwork_id: artwork_key(art),
        kind: kind.into(),
        rights: json!({"license":null,"provider":"jellyfin","provider_input":{"item_id":art.item_id,"kind":art.kind,"tag":art.tag}}),
        item_external_id: (kind != "portrait").then(|| art.item_id.clone()),
        person_external_id: (kind == "portrait").then(|| art.item_id.clone()),
        role: kind.into(),
        ordinal: 0,
    }
}

pub(crate) fn artwork_input(art: &Artwork, image: &ValidatedImage) -> ArtworkInputWrite {
    let digest: [u8; 32] = Sha256::digest(image.bytes()).into();
    ArtworkInputWrite {
        reference: artwork_reference(art),
        manifest: ArtworkInputManifest {
            version: 1,
            variants: vec![
                ArtworkVariantInput {
                    variant: ArtworkVariant::Original,
                    sha256: digest,
                },
                ArtworkVariantInput {
                    variant: ArtworkVariant::Native,
                    sha256: digest,
                },
            ],
        },
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;
    use screenroom_catalog_adapter::MediaKind;

    #[test]
    fn portrait_jobs_link_only_the_person_and_keep_identity_across_revisions() {
        let input = json!({"provider_input":{"item_id":"p1","kind":"Portrait","tag":"v1"}});
        let mut art = parse_artwork(&input).unwrap();
        let portrait = artwork_reference(&art);
        assert_eq!(portrait.person_external_id.as_deref(), Some("p1"));
        assert_eq!(portrait.item_external_id, None);
        assert_eq!(portrait.role, "portrait");
        assert_eq!(portrait.rights["provider_input"], input["provider_input"]);
        art.tag = "v2".into();
        assert_eq!(artwork_key(&art), portrait.source_artwork_id);
        art.kind = "Primary".into();
        let poster = artwork_reference(&art);
        assert_ne!(poster.source_artwork_id, portrait.source_artwork_id);
        assert_eq!(poster.person_external_id, None);
        assert_eq!(poster.item_external_id.as_deref(), Some("p1"));
    }

    #[test]
    fn mapping_preserves_ids_and_provenance_with_and_without_links() {
        use screenroom_catalog_adapter::jellyfin::{ApiKey, ConnectionConfig};
        let adapter = LiveJellyfin::from_api_key(
            ConnectionConfig {
                source_key: "isolated".into(),
                base_url: "http://127.0.0.1:1/".into(),
                timeout_ms: 1000,
                max_response_bytes: 1024,
            },
            ApiKey::new("isolated-test-key".into()).unwrap(),
        )
        .unwrap();
        let mut item = Item {
            id: "public".into(),
            external_id: "private".into(),
            parent_external_id: None,
            kind: MediaKind::Movie,
            title: "Test".into(),
            overview: None,
            year: None,
            index: None,
            provider_ids: [
                ("Imdb".into(), "tt1234567".into()),
                ("Tmdb".into(), "123".into()),
                ("Unknown".into(), "opaque".into()),
                ("Malformed".into(), "123/secret".into()),
            ]
            .into(),
            artwork: vec![],
            people: vec![],
            runtime_seconds: None,
            release_date: None,
            added_at: None,
        };
        for kind in [MediaKind::Movie, MediaKind::Episode] {
            item.kind = kind;
            let mapped = map_item(&adapter, &item, "library").unwrap();
            assert_eq!(mapped.metadata["provider_ids"], json!(item.provider_ids));
            assert_eq!(mapped.provenance["provider"], "jellyfin");
            assert_eq!(mapped.external_ids.len(), item.provider_ids.len());
            for reference in mapped.metadata["provider_references"].as_array().unwrap() {
                assert_eq!(reference["status"], "source_supplied");
                let provider = reference["provider"].as_str().unwrap();
                let original = &item.provider_ids[provider];
                assert!(mapped.external_ids.iter().any(|id| id.provider == provider
                    && id.external_id == *original
                    && id.evidence["provider"] == "jellyfin"));
                assert_eq!(
                    reference["url"],
                    reference_url(provider, original, kind).unwrap_or_default()
                );
            }
        }
    }

    #[test]
    fn known_references_use_kind_aware_validated_ids() {
        for kind in [MediaKind::Movie, MediaKind::Series, MediaKind::Episode] {
            assert_eq!(
                reference_url("IMDb", "tt0123456", kind).as_deref(),
                Some("https://www.imdb.com/title/tt0123456/")
            );
        }
        assert_eq!(
            reference_url("Tmdb", "123", MediaKind::Movie).as_deref(),
            Some("https://www.themoviedb.org/movie/123")
        );
        assert_eq!(
            reference_url("tmdb", "123", MediaKind::Series).as_deref(),
            Some("https://www.themoviedb.org/tv/123")
        );
        for kind in [MediaKind::Episode, MediaKind::Season] {
            assert!(reference_url("Tmdb", "123", kind).is_none());
        }
        for id in [
            "",
            "0",
            "-1",
            "123/456",
            "123?token=secret",
            "１２３",
            " 123",
            "123 ",
            "123456789012345678901",
        ] {
            assert!(
                reference_url("Tmdb", id, MediaKind::Movie).is_none(),
                "{id}"
            );
            assert!(
                reference_url("Imdb", &format!("tt{id}"), MediaKind::Movie).is_none(),
                "{id}"
            );
        }
        for id in ["123", "nm123", "TT123", "https://imdb.com/title/tt123"] {
            assert!(reference_url("Imdb", id, MediaKind::Movie).is_none());
        }
        assert!(reference_url("unknown", "123", MediaKind::Movie).is_none());
    }
}
