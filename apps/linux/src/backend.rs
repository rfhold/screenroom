use crate::{
    assets::Pixels,
    catalog::{self, Catalog},
    state::Screen,
};
use screenroom_client_core::{self as core, Client, ClientConfig, Page, SourceLibraryScope};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, OnceLock},
    time::Duration,
};

pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(ARTWORK_LANES)
            .enable_all()
            .build()
            .expect("Tokio runtime")
    })
}

pub fn client(
    server: &crate::servers::Server,
    catalog: bool,
) -> Result<Arc<Client>, core::ClientError> {
    Client::new(ClientConfig {
        user_id: String::new(),
        endpoint: server.origin.clone(),
        timeout_ms: if catalog { 15_000 } else { 3000 },
    })
}

fn invalid(reason: &str) -> core::ClientError {
    core::ClientError::InvalidResponse {
        reason: reason.into(),
    }
}
pub async fn operation<T>(
    work: impl std::future::Future<Output = Result<T, core::ClientError>>,
) -> Result<T, core::ClientError> {
    let budget = Duration::from_secs(120);
    #[cfg(feature = "e2e")]
    let budget = std::env::var("SCREENROOM_E2E_OPERATION_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| (1..=120_000).contains(value))
        .map(Duration::from_millis)
        .unwrap_or(budget);
    operation_until(tokio::time::Instant::now() + budget, work).await
}
async fn operation_until<T>(
    deadline: tokio::time::Instant,
    work: impl std::future::Future<Output = Result<T, core::ClientError>>,
) -> Result<T, core::ClientError> {
    tokio::time::timeout_at(deadline, work)
        .await
        .map_err(|_| invalid("operation deadline"))?
}
pub async fn paginate<T, F, Fut>(mut fetch: F) -> Result<Vec<T>, core::ClientError>
where
    F: FnMut(Page) -> Fut,
    Fut: std::future::Future<Output = Result<(Vec<T>, String), core::ClientError>>,
{
    tokio::time::timeout(Duration::from_secs(120), async {
        let mut records = Vec::new();
        let mut token = String::new();
        let mut seen = HashSet::new();
        for _ in 0..512 {
            let (page, next) = fetch(Page { size: 100, token }).await?;
            records.extend(page);
            if records.len() > 10_000 {
                return Err(invalid("pagination item limit"));
            }
            if next.is_empty() {
                return Ok(records);
            }
            if !seen.insert(next.clone()) {
                return Err(invalid("repeated page token"));
            }
            token = next;
        }
        Err(invalid("pagination page limit"))
    })
    .await
    .map_err(|_| invalid("pagination deadline"))?
}
pub struct Snapshot {
    pub catalog: Catalog,
    pub art: HashMap<String, Pixels>,
    pub capabilities: core::SearchCapabilities,
    pub next: String,
}
pub async fn load(
    client: Arc<Client>,
    scope: SourceLibraryScope,
    screen: Screen,
    target: Option<String>,
    detail: bool,
    category: Option<catalog::Kind>,
) -> Result<Snapshot, core::ClientError> {
    operation(load_snapshot(
        client, scope, screen, target, detail, category,
    ))
    .await
}
async fn load_snapshot(
    client: Arc<Client>,
    scope: SourceLibraryScope,
    screen: Screen,
    target: Option<String>,
    detail: bool,
    category: Option<catalog::Kind>,
) -> Result<Snapshot, core::ClientError> {
    let libraries = paginate(|page| {
        let client = client.clone();
        let source = scope.source_id.clone();
        async move {
            let r = client.list_libraries(source, page).await?;
            Ok((r.libraries, r.next_page_token))
        }
    });
    let content = load_content(
        client.clone(),
        scope.clone(),
        screen,
        target,
        detail,
        category,
    );
    assemble(libraries, client.clone().get_search_capabilities(), content).await
}

async fn assemble(
    libraries: impl Future<Output = Result<Vec<core::MediaLibrary>, core::ClientError>>,
    capabilities: impl Future<Output = Result<core::SearchCapabilities, core::ClientError>>,
    content: impl Future<Output = Result<(Catalog, String), core::ClientError>>,
) -> Result<Snapshot, core::ClientError> {
    let (libraries, capabilities, (mut data, next)) =
        tokio::try_join!(libraries, capabilities, content)?;
    data.libraries = libraries;
    eprintln!(
        "Core catalog ready: {} items; artwork follows incrementally",
        data.items.len()
    );
    Ok(Snapshot {
        catalog: data,
        art: HashMap::new(),
        capabilities,
        next,
    })
}

async fn load_content(
    client: Arc<Client>,
    scope: SourceLibraryScope,
    screen: Screen,
    target: Option<String>,
    detail: bool,
    category: Option<catalog::Kind>,
) -> Result<(Catalog, String), core::ClientError> {
    let mut data = Catalog::default();
    let items;
    let mut next = String::new();
    if let Some(id) = target {
        let (hierarchy, children) = detail_items(
            id,
            detail,
            |id| client.clone().get_item(id, scope.clone()),
            |id, token| item_page(client.clone(), scope.clone(), Some(id), token),
        )
        .await?;
        data.items = hierarchy;
        if let Some((parent, page)) = children {
            items = page.items;
            next = page.next_page_token;
            data.children
                .insert(parent, items.iter().map(|i| i.id.clone()).collect());
        } else {
            items = Vec::new();
        }
    } else if screen == Screen::Home {
        let rows = client.clone().get_home(scope.clone()).await?;
        data.homes.insert(
            scope.library_id.clone(),
            rows.iter().map(catalog::Shelf::from).collect(),
        );
        items = rows.into_iter().flat_map(|r| r.items).collect();
    } else if screen == Screen::Browse {
        let response =
            browse_page(client.clone(), scope.clone(), None, String::new(), category).await?;
        next = response.next_page_token;
        items = response.items;
        data.members.insert(
            scope.library_id.clone(),
            items.iter().map(|i| i.id.clone()).collect(),
        );
    } else {
        items = Vec::new();
    }
    let mut seen: HashSet<_> = data.items.iter().map(|i| i.id.clone()).collect();
    for item in items {
        if seen.insert(item.id.clone()) {
            data.items.push(catalog::map_item(item, Vec::new()));
        }
    }
    Ok((data, next))
}

async fn detail_items<Get, List>(
    id: String,
    detail: bool,
    get: impl Fn(String) -> Get,
    list: impl Fn(String, String) -> List,
) -> Result<(Vec<catalog::Item>, Option<(String, core::ItemPage)>), core::ClientError>
where
    Get: Future<Output = Result<core::Item, core::ClientError>>,
    List: Future<Output = Result<core::ItemPage, core::ClientError>>,
{
    let item = get(id).await?;
    let mut parent = item.parent_id.clone();
    let mut hierarchy = vec![catalog::map_item(item, Vec::new())];
    let mut ancestors = HashSet::new();
    // Only an episode's immediate parent determines which list to request.
    if hierarchy[0].kind == catalog::Kind::Episode
        && let Some(id) = parent.take()
    {
        ancestors.insert(id.clone());
        let direct = get(id).await?;
        parent = direct.parent_id.clone();
        hierarchy.push(catalog::map_item(direct, Vec::new()));
    }
    let season = hierarchy
        .get(1)
        .filter(|item| item.kind == catalog::Kind::Season);
    let lineage = async {
        let mut rest = Vec::new();
        while let Some(id) = parent.take() {
            if ancestors.len() >= 16 || !ancestors.insert(id.clone()) {
                return Err(invalid("invalid hierarchy"));
            }
            let ancestor = get(id).await?;
            parent = ancestor.parent_id.clone();
            rest.push(catalog::map_item(ancestor, Vec::new()));
        }
        Ok(rest)
    };
    let children = async {
        if detail && season.is_none() {
            return Ok(None);
        }
        let parent = season.unwrap_or(&hierarchy[0]);
        let mut page = list(parent.id.clone(), String::new()).await?;
        if season.is_some() {
            let mut tokens = HashSet::new();
            let mut found = page.items.iter().any(|child| child.id == hierarchy[0].id);
            while !page.next_page_token.is_empty() && !found {
                if tokens.len() >= 511
                    || page.items.len() >= 10_000
                    || !tokens.insert(page.next_page_token.clone())
                {
                    return Err(invalid("invalid season continuation"));
                }
                let response = list(parent.id.clone(), page.next_page_token).await?;
                found = response
                    .items
                    .iter()
                    .any(|child| child.id == hierarchy[0].id);
                page.next_page_token = response.next_page_token;
                page.items.extend(response.items);
            }
        }
        if page.next_page_token.is_empty() {
            numbered_children(parent, &mut page.items);
        }
        Ok(Some((parent.id.clone(), page)))
    };
    let (rest, children) = tokio::try_join!(lineage, children)?;
    hierarchy.extend(rest);
    Ok((hierarchy, children))
}

pub async fn credits(
    client: Arc<Client>,
    id: String,
    scope: SourceLibraryScope,
) -> Result<Vec<core::Credit>, core::ClientError> {
    paginate(|page| {
        let client = client.clone();
        let id = id.clone();
        let scope = scope.clone();
        async move {
            let r = client.list_credits(id, page, scope).await?;
            Ok((r.credits, r.next_page_token))
        }
    })
    .await
}

fn numbered_children(parent: &catalog::Item, children: &mut [core::Item]) {
    let number = |child: &core::Item| -> Option<u32> {
        if child.parent_id.as_ref() != Some(&parent.id) {
            return None;
        }
        match (parent.kind, child.kind.as_str()) {
            (catalog::Kind::Series, "Season") => {
                let mut words = child.title.split_whitespace();
                let (name, number) = (words.next()?, words.next()?);
                if name.eq_ignore_ascii_case("season")
                    && words.next().is_none()
                    && number.bytes().all(|c| c.is_ascii_digit())
                {
                    number.parse().ok()
                } else {
                    None
                }
            }
            (catalog::Kind::Season, "Episode") => {
                crate::presentation::episode_labels(&child.subtitle, true)
                    .number
                    .strip_prefix('E')?
                    .parse()
                    .ok()
            }
            _ => None,
        }
    };
    if children.iter().all(|item| number(item).is_some()) {
        children.sort_by_cached_key(number);
    }
}
pub async fn browse_page(
    client: Arc<Client>,
    scope: SourceLibraryScope,
    parent: Option<String>,
    mut token: String,
    category: Option<catalog::Kind>,
) -> Result<core::ItemPage, core::ClientError> {
    let Some(kind) = category.filter(|_| parent.is_none()) else {
        return item_page(client, scope, parent, token).await;
    };
    operation(async move {
        let mut seen = HashSet::new();
        loop {
            if !seen.insert(token.clone()) {
                return Err(invalid("repeated category page"));
            }
            let mut page = item_page(client.clone(), scope.clone(), None, token).await?;
            page.items.retain(|item| catalog::kind(&item.kind) == kind);
            if !page.items.is_empty() || page.next_page_token.is_empty() || seen.len() >= 8 {
                return Ok(page);
            }
            token = page.next_page_token;
        }
    })
    .await
}
pub async fn item_page(
    client: Arc<Client>,
    scope: SourceLibraryScope,
    parent: Option<String>,
    token: String,
) -> Result<core::ItemPage, core::ClientError> {
    operation(async move {
        let page = Page { size: 100, token };
        if let Some(parent) = parent {
            client.list_children(parent, page, scope).await
        } else {
            client.list_library_items(scope, page).await
        }
    })
    .await
}
/// Images fetched and decoded at once, so a wall of posters fills quickly.
const ARTWORK_LANES: usize = 4;

pub async fn visible_artwork(
    client: Arc<Client>,
    mut viewport: tokio::sync::watch::Receiver<Vec<String>>,
    sender: tokio::sync::mpsc::Sender<HashMap<String, Pixels>>,
) -> Result<(), core::ClientError> {
    let mut seen = HashSet::new();
    while viewport.changed().await.is_ok() {
        // Each viewport owns one finite batch. Scrolling lets the images under way finish.
        let mut urls = viewport.borrow_and_update().clone().into_iter();
        let batch = operation(async {
            let mut lanes = tokio::task::JoinSet::new();
            loop {
                while lanes.len() < ARTWORK_LANES && !viewport.has_changed().unwrap_or(true) {
                    let Some(url) = urls.find(|url| !seen.contains(url)) else {
                        break;
                    };
                    let client = client.clone();
                    seen.insert(url.clone());
                    lanes.spawn(async move {
                        let records = [serde_json::json!({"file": url})];
                        load_artwork_records(&records, |url| client.clone().load_artwork(url)).await
                    });
                }
                let Some(done) = lanes.join_next().await else {
                    return Ok(());
                };
                let image = done.map_err(|_| core::ClientError::Cancelled)??;
                if sender.send(image).await.is_err() {
                    return Err(core::ClientError::Cancelled);
                }
            }
        })
        .await;
        if matches!(batch, Err(core::ClientError::Cancelled)) {
            return batch;
        }
        if batch.is_err() {
            // Out of time: images that were under way may be asked for again.
            seen.clear();
        }
    }
    Ok(())
}
async fn load_artwork_records<F, Fut>(
    records: &[serde_json::Value],
    mut fetch: F,
) -> Result<HashMap<String, Pixels>, core::ClientError>
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, core::ClientError>>,
{
    let mut art = HashMap::new();
    for record in records {
        tokio::task::yield_now().await;
        let url = catalog::text(record, "file").to_owned();
        if art.contains_key(&url) {
            continue;
        }
        match fetch(url.clone()).await {
            Ok(bytes) => {
                eprintln!("core LoadArtwork: {url}, {} bytes", bytes.len());
                match image::load_from_memory(&bytes) {
                    Ok(image) => {
                        let image = if image.width().max(image.height()) > 768 {
                            image.thumbnail(768, 768)
                        } else {
                            image
                        };
                        let image = image.to_rgba8();
                        art.insert(
                            url,
                            Pixels {
                                width: image.width() as i32,
                                height: image.height() as i32,
                                data: image.into_raw(),
                            },
                        );
                    }
                    Err(error) => eprintln!("Artwork unavailable {url}: {error}"),
                }
            }
            Err(core::ClientError::Cancelled) => return Err(core::ClientError::Cancelled),
            Err(error) => eprintln!("Artwork unavailable {url}: {error}"),
        }
    }
    Ok(art)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn home_overlaps_navigation_reads_and_cancels_on_failure() {
        let ready = tokio::sync::Barrier::new(3);
        let request = assemble(
            async {
                ready.wait().await;
                Ok(Vec::new())
            },
            async {
                ready.wait().await;
                Ok(Default::default())
            },
            async {
                ready.wait().await;
                Ok((Catalog::default(), "next".into()))
            },
        );
        let snapshot = tokio::time::timeout(Duration::from_secs(1), request)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(snapshot.next, "next");
        let (guard, closed) = tokio::sync::oneshot::channel::<()>();
        let failed = assemble(
            async { Err(invalid("library unavailable")) },
            std::future::pending(),
            async move {
                let _guard = guard;
                std::future::pending().await
            },
        )
        .await;
        assert!(
            matches!(failed,Err(core::ClientError::InvalidResponse {reason}) if reason == "library unavailable")
        );
        assert!(closed.await.is_err());
    }

    #[tokio::test]
    async fn episode_pages_overlap_series_read_and_stop_at_the_selected_episode() {
        let ready = tokio::sync::Barrier::new(2);
        let barrier = &ready;
        let detail = detail_items(
            "episode".into(),
            true,
            |id| async move {
                let (kind, parent) = match id.as_str() {
                    "episode" => ("Episode", Some("season".into())),
                    "season" => ("Season", Some("series".into())),
                    "series" => {
                        barrier.wait().await;
                        ("Series", None)
                    }
                    _ => panic!("extra read"),
                };
                Ok(core::Item {
                    id,
                    kind: kind.into(),
                    parent_id: parent,
                    ..Default::default()
                })
            },
            |id, token| async move {
                assert_eq!(id, "season");
                let (episode, next) = match token.as_str() {
                    "" => {
                        barrier.wait().await;
                        ("first", "second")
                    }
                    "second" => ("episode", "third"),
                    _ => panic!("unexpected continuation"),
                };
                Ok(core::ItemPage {
                    items: vec![core::Item {
                        id: episode.into(),
                        ..Default::default()
                    }],
                    next_page_token: next.into(),
                })
            },
        );
        let (items, page) = tokio::time::timeout(Duration::from_secs(1), detail)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["episode", "season", "series"]
        );
        let (parent, page) = page.unwrap();
        assert_eq!(parent, "season");
        assert_eq!(page.next_page_token, "third");
        assert_eq!(page.items.len(), 2);
    }

    #[tokio::test]
    async fn invalid_episode_hierarchy_cancels_pending_list() {
        let result = detail_items(
            "episode".into(),
            true,
            |id| async move {
                Ok(core::Item {
                    kind: if id == "episode" { "Episode" } else { "Season" }.into(),
                    id,
                    parent_id: Some("season".into()),
                    ..Default::default()
                })
            },
            |_, _| std::future::pending(),
        )
        .await;
        assert!(
            matches!(result,Err(core::ClientError::InvalidResponse{reason}) if reason=="invalid hierarchy")
        );
    }
    #[tokio::test]
    async fn whole_operation_budget_covers_metadata_and_unique_image_bodies() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let observed = requests.clone();
        let server = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                observed.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(80)).await;
                let _ = stream.write_all(png.get_ref()).await;
            }
        });
        let (dropped, closed) = tokio::sync::oneshot::channel::<()>();
        let mut dropped = Some(dropped);
        let mut index = 0;
        let started = tokio::time::Instant::now();
        let result = operation_until(started + Duration::from_millis(190), async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let records = ["one", "two", "three"].map(|file| serde_json::json!({"file":file}));
            load_artwork_records(&records, |_| {
                index += 1;
                let dropped = if index == 2 { dropped.take() } else { None };
                async move {
                    let _held = dropped;
                    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
                    let mut body = Vec::new();
                    stream.read_to_end(&mut body).await.unwrap();
                    Ok(body)
                }
            })
            .await
        })
        .await;
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("operation deadline")
        );
        assert!(started.elapsed() < Duration::from_millis(350));
        assert_eq!(
            requests.load(Ordering::SeqCst),
            2,
            "later image must not be requested"
        );
        assert!(closed.await.is_err());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(requests.load(Ordering::SeqCst), 2);
        server.abort();
    }
    fn artwork_records() -> Vec<serde_json::Value> {
        ["first", "second"]
            .map(|file| serde_json::json!({"file":file}))
            .to_vec()
    }
    #[tokio::test]
    async fn aborted_snapshot_drops_pending_artwork_without_more_requests() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let requests = Arc::new(AtomicUsize::new(0));
        let observed = requests.clone();
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let mut entered = Some(entered_tx);
        let mut release = Some(release_rx);
        let task = tokio::spawn(async move {
            load_artwork_records(&artwork_records(), move |_| {
                requests.fetch_add(1, Ordering::SeqCst);
                entered.take().unwrap().send(()).unwrap();
                let release = release.take().unwrap();
                async move {
                    let _ = release.await;
                    Ok(Vec::new())
                }
            })
            .await
        });
        tokio::time::timeout(Duration::from_secs(1), entered_rx)
            .await
            .unwrap()
            .unwrap();
        task.abort();
        assert!(matches!(task.await, Err(error) if error.is_cancelled()));
        assert_eq!(observed.load(Ordering::SeqCst), 1);
        assert!(release_tx.send(()).is_err());
    }
    #[tokio::test]
    async fn missing_artwork_leaves_a_placeholder_and_loads_later_images() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let mut requests = Vec::new();
        let pixels = load_artwork_records(&artwork_records(), |url| {
            requests.push(url.clone());
            std::future::ready(if url == "first" {
                Err(core::ClientError::NotFound {
                    reason: "missing image".into(),
                })
            } else {
                Ok(png.get_ref().clone())
            })
        })
        .await
        .unwrap();
        assert_eq!(requests, ["first", "second"]);
        assert!(!pixels.contains_key("first"));
        assert_eq!(pixels["second"].data.len(), 4);
    }
    #[tokio::test]
    async fn all_continuations_preserve_order_beyond_one_hundred() {
        let mut requests = Vec::new();
        let records = paginate(|page| {
            requests.push(page.token.clone());
            let offset = if page.token.is_empty() {
                0
            } else {
                page.token.parse::<usize>().unwrap()
            };
            let end = (offset + page.size as usize).min(251);
            std::future::ready(Ok((
                (offset..end).collect::<Vec<_>>(),
                if end < 251 {
                    end.to_string()
                } else {
                    String::new()
                },
            )))
        })
        .await
        .unwrap();
        assert_eq!(records, (0..251).collect::<Vec<_>>());
        assert_eq!(requests, ["", "100", "200"]);
    }
    #[tokio::test]
    async fn repeated_token_fails() {
        assert!(
            paginate(|_| std::future::ready(Ok((vec![1], "same".into()))))
                .await
                .is_err()
        );
    }
    #[tokio::test]
    async fn continuation_failure_never_succeeds_partially() {
        assert!(
            paginate(|p| std::future::ready(if p.token.is_empty() {
                Ok((vec![1], "next".into()))
            } else {
                Err(invalid("failed"))
            }))
            .await
            .is_err()
        );
    }
    #[tokio::test]
    async fn page_limit_fails() {
        let mut count = 0;
        assert!(
            paginate::<u8, _, _>(|_| {
                count += 1;
                std::future::ready(Ok((vec![], count.to_string())))
            })
            .await
            .is_err()
        );
        assert_eq!(count, 512);
    }
    #[tokio::test]
    async fn artwork_cancel_stops_requests() {
        let records = vec![
            serde_json::json!({"file":"one"}),
            serde_json::json!({"file":"two"}),
        ];
        let mut count = 0;
        assert!(matches!(
            load_artwork_records(&records, |_| {
                count += 1;
                std::future::ready(Err(core::ClientError::Cancelled))
            })
            .await,
            Err(core::ClientError::Cancelled)
        ));
        assert_eq!(count, 1);
    }
    #[tokio::test]
    async fn unavailable_or_corrupt_artwork_never_gets_fallback_bytes() {
        let records = vec![
            serde_json::json!({"file":"unavailable"}),
            serde_json::json!({"file":"corrupt"}),
        ];
        let art = load_artwork_records(&records, |url| {
            std::future::ready(if url == "unavailable" {
                Err(invalid("unavailable"))
            } else {
                Ok(b"not an image".to_vec())
            })
        })
        .await
        .unwrap();
        assert!(art.is_empty());
    }
}
