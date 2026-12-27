use super::{Client, ClientError, Item, Page, SourceLibraryScope};
use futures::{StreamExt, stream};
use std::collections::HashSet;
use std::sync::{Arc, atomic::Ordering};

// Catalog children are paged by public ID. Only the catalog's SxxEyy subtitle
// identifies both numbers, including for localized season titles.
fn numbers(item: &Item) -> Option<(u32, u32)> {
    if item.kind != "Episode" {
        return None;
    }
    let label = item.subtitle.rsplit(" · ").next()?.trim();
    let (season, episode) = label.strip_prefix('S')?.split_once('E')?;
    Some((season.trim_end().parse().ok()?, episode.parse().ok()?))
}

struct Lookup {
    client: Arc<Client>,
    scope: SourceLibraryScope,
    generation: u64,
}

impl Lookup {
    fn check(&self) -> Result<(), ClientError> {
        if self.client.generation.load(Ordering::SeqCst) != self.generation {
            return Err(ClientError::Cancelled);
        }
        Ok(())
    }

    async fn children(&self, parent: &str, mut visit: impl FnMut(Item)) -> Result<(), ClientError> {
        let mut seen = HashSet::new();
        let mut token = String::new();
        loop {
            self.check()?;
            let page = self
                .client
                .clone()
                .list_children(parent.into(), Page { size: 200, token }, self.scope.clone())
                .await?;
            self.check()?;
            for item in page.items {
                if item.parent_id.as_deref() == Some(parent) && !item.id.is_empty() {
                    visit(item);
                }
            }
            token = page.next_page_token;
            if token.is_empty() {
                return Ok(());
            }
            if !seen.insert(token.clone()) || seen.len() > 1000 {
                return Err(ClientError::InvalidResponse {
                    reason: "invalid children pagination".into(),
                });
            }
        }
    }
}

pub(super) async fn next(
    client: Arc<Client>,
    id: String,
    scope: SourceLibraryScope,
) -> Result<Option<Item>, ClientError> {
    let lookup = Lookup {
        generation: client.generation.load(Ordering::SeqCst),
        client: client.clone(),
        scope: scope.clone(),
    };
    let current = client.clone().get_item(id.clone(), scope.clone()).await?;
    lookup.check()?;
    let (Some((season, episode)), Some(parent)) = (numbers(&current), current.parent_id) else {
        return Ok(None);
    };
    if current.id != id || parent.is_empty() {
        return Ok(None);
    }
    let mut best = None;
    let consider = |best: &mut Option<((u32, u32), Item)>, item: Item| {
        let Some(key) = numbers(&item) else { return };
        let eligible = (season != 0 || key.0 == 0) && (key, &item.id) > ((season, episode), &id);
        if eligible
            && item.id != id
            && best
                .as_ref()
                .is_none_or(|(n, old)| (key, &item.id) < (*n, &old.id))
        {
            *best = Some((key, item));
        }
    };
    lookup
        .children(&parent, |item| consider(&mut best, item))
        .await?;
    let container = client.get_item(parent.clone(), scope).await?;
    lookup.check()?;
    let Some(series) = container.parent_id else {
        return Ok(best.map(|(_, item)| item));
    };
    if container.id != parent || container.kind != "Season" || series.is_empty() {
        return Ok(best.map(|(_, item)| item));
    }
    let mut seasons = Vec::new();
    lookup
        .children(&series, |item| {
            if item.kind == "Season" && item.id != parent {
                seasons.push(item.id);
            }
        })
        .await?;
    // Multiple containers can share a season number, regardless of title.
    let lookup = &lookup;
    let mut candidates = stream::iter(seasons.into_iter().map(|sibling| async move {
        let mut candidate = None;
        lookup
            .children(&sibling, |item| consider(&mut candidate, item))
            .await?;
        Ok::<_, ClientError>(candidate)
    }))
    .buffer_unordered(4);
    while let Some(result) = candidates.next().await {
        if let Some((_, item)) = result? {
            consider(&mut best, item);
        }
    }
    Ok(best.map(|(_, item)| item))
}
