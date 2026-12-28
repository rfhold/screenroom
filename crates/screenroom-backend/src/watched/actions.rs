use super::WatchedRepository;
use crate::{Error, Result, Uuid, connections::ConnectionRepository};
use futures_util::{StreamExt, stream::FuturesUnordered};
use screenroom_catalog_adapter::{
    jellyfin::{LiveJellyfin, WatchOutcome},
    user_state::MAX_WATCHED_OBSERVATIONS,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Postgres, Transaction};
use tokio::time::{Duration, Instant};

#[derive(Clone, Serialize)]
pub struct Selection {
    pub user: Uuid,
    pub id: String,
    pub source: String,
    pub library: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct Root {
    source: Uuid,
    source_key: String,
    connection: Uuid,
    generation: i64,
    revision: String,
    profile: String,
    epoch: i64,
    item: Uuid,
    source_item: Uuid,
    external_id: String,
    kind: String,
}

type Target = (Uuid, String);

pub struct Plan {
    root: Root,
    targets: Vec<Target>,
    pub token: String,
}

impl Plan {
    pub fn count(&self) -> u32 {
        self.targets.len() as u32
    }

    fn check(&self, token: &str) -> Result<()> {
        if token != self.token {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

impl Selection {
    fn plan(&self, root: Root, targets: Vec<Target>) -> Result<Plan> {
        if targets.is_empty() || targets.len() > MAX_WATCHED_OBSERVATIONS {
            return Err(Error::Invalid("invalid watched target count"));
        }
        let input = serde_json::to_vec(&(self, &root, &targets)).map_err(|_| Error::Unavailable)?;
        let token = format!("{:x}", Sha256::digest(input));
        Ok(Plan {
            root,
            targets,
            token,
        })
    }

    async fn resolve(&self, db: &mut PgConnection) -> Result<Plan> {
        let mut roots: Vec<Root> = sqlx::query_as(
            "SELECT DISTINCT s.id AS source,s.source_key,c.id AS connection,c.generation,u.updated_at::text AS revision,
               COALESCE(l.jellyfin_user_id,'') AS profile,COALESCE(f.epoch,0) AS epoch,
               i.id AS item,i.source_item,i.external_id,i.kind
             FROM personal.watch_targets i
             JOIN catalog.sources s ON s.id=i.source_id AND s.state='enabled' AND s.provider='jellyfin'
             JOIN connections.jellyfin c ON c.source_id=s.id AND s.configuration->>'connection_id'=c.id::text
               AND s.configuration->>'connection_generation'=c.generation::text AND s.configuration->>'locator_revision'=c.revision
             JOIN identity.users u ON u.id=$1 AND u.state='enabled'
             LEFT JOIN identity.jellyfin_user_links l ON l.user_id=u.id AND l.source_id=s.source_key
             LEFT JOIN playback.freshness f ON f.user_id=u.id AND f.source_id=s.id AND f.binding_revision=u.updated_at::text
             WHERE i.public_id=$2 AND ($3='' OR s.source_key=$3) AND ($4='' OR i.library=$4)
             LIMIT 2")
            .bind(self.user).bind(&self.id).bind(&self.source).bind(&self.library).fetch_all(&mut *db).await?;
        if roots.len() != 1 {
            return Err(Error::Invalid("missing or ambiguous watched selection"));
        }
        let root = roots.remove(0);
        if root.profile.is_empty() {
            return Err(Error::Invalid("linked profile required"));
        }
        let targets = match root.kind.as_str() {
            "movie" | "episode" => vec![(root.source_item, root.external_id.clone())],
            "season" | "series" => {
                sqlx::query_as(
                    "WITH eligible AS NOT MATERIALIZED (
                   SELECT * FROM personal.watch_targets WHERE source_id=$1 AND ($2='' OR library=$2)
                 )
                 SELECT DISTINCT e.source_item,e.external_id FROM eligible e WHERE e.kind='episode'
                   AND (e.parent_id=$3 OR ($4='series' AND e.parent_id IN (
                     SELECT id FROM eligible WHERE kind='season' AND parent_id=$3)))
                 ORDER BY e.source_item LIMIT $5",
                )
                .bind(root.source)
                .bind(&self.library)
                .bind(root.item)
                .bind(&root.kind)
                .bind((MAX_WATCHED_OBSERVATIONS + 1) as i64)
                .fetch_all(db)
                .await?
            }
            _ => return Err(Error::Invalid("unsupported watched selection")),
        };
        self.plan(root, targets)
    }
}

impl WatchedRepository {
    pub async fn watch_plan(&self, selection: &Selection) -> Result<Plan> {
        let mut db = self.pool.acquire().await?;
        selection.resolve(&mut db).await
    }

    pub async fn set_watched(
        &self,
        connections: &ConnectionRepository,
        selection: &Selection,
        token: &str,
        watched: bool,
        actor: crate::access::Principal,
    ) -> Result<(u32, u32)> {
        let deadline = Instant::now() + Duration::from_secs(8);
        let plan = self.watch_plan(selection).await?;
        plan.check(token)?;
        let root = &plan.root;
        let connection = connections.resolve(&root.source_key).await?;
        if connection.id() != root.connection {
            return Err(Error::Stale);
        }
        connection.verify_identity().await?;
        connection
            .provider
            .validate_profile(&root.profile)
            .await
            .map_err(|e| match e {
                screenroom_catalog_adapter::jellyfin::Error::InvalidScope => {
                    Error::Invalid("profile unavailable")
                }
                _ => Error::Unavailable,
            })?;

        // Serialize with playback's reserve_effect, including other local users of this profile.
        let mut tx = self.pool.begin().await?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,1935897197))")
            .bind(format!("{}:{}", root.source, root.profile))
            .execute(&mut *tx)
            .await?;
        selection.resolve(&mut tx).await?.check(token)?;
        let pending: bool = sqlx::query_scalar("SELECT playback.has_pending_effect($1,$2,$3)")
            .bind(selection.user)
            .bind(root.source)
            .bind(&root.revision)
            .fetch_one(&mut *tx)
            .await?;
        if pending {
            return Err(Error::Stale);
        }
        if Instant::now() + Duration::from_secs(3) >= deadline {
            return Err(Error::Unavailable);
        }
        let batch = Uuid::new_v4();
        let claim = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO personal.watch_effects(id,source_id,remote_profile_id,user_id,binding_revision,
               connection_id,connection_generation,watched,targets,dispatch_claim)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,sha256(uuid_send($10)))",
        )
        .bind(batch)
        .bind(root.source)
        .bind(&root.profile)
        .bind(selection.user)
        .bind(&root.revision)
        .bind(root.connection)
        .bind(root.generation)
        .bind(watched)
        .bind(sqlx::types::Json(&plan.targets))
        .bind(claim)
        .execute(&mut *tx)
        .await?;
        // On caller cancellation drain only requests already dispatched, then settle the fence.
        let (reply, result) = tokio::sync::oneshot::channel();
        let owner = self.clone();
        let selection = selection.clone();
        tokio::spawn(async move {
            let result = async {
                tx.commit().await?;
                owner
                    .dispatch(
                        &selection,
                        &plan,
                        &connection.provider,
                        batch,
                        claim,
                        watched,
                        deadline,
                        actor,
                        &reply,
                    )
                    .await
            }
            .await;
            let _ = reply.send(result);
        });
        result.await.map_err(|_| Error::Unavailable)?
    }

    #[allow(clippy::too_many_arguments)]
    async fn dispatch(
        &self,
        selection: &Selection,
        plan: &Plan,
        provider: &LiveJellyfin,
        batch: Uuid,
        claim: Uuid,
        watched: bool,
        deadline: Instant,
        actor: crate::access::Principal,
        reply: &tokio::sync::oneshot::Sender<Result<(u32, u32)>>,
    ) -> Result<(u32, u32)> {
        let root = &plan.root;
        // Lock source before users, matching the source invalidation trigger's lock order.
        let mut tx = self.pool.begin().await?;
        let enabled: bool = sqlx::query_scalar("SELECT personal.lock_watch_dispatch($1,$2)")
            .bind(batch)
            .bind(claim)
            .fetch_one(&mut *tx)
            .await?;
        let authorized = sqlx::query("SELECT FROM identity.accounts a JOIN identity.devices d ON d.user_id=a.user_id
                JOIN identity.users u ON u.id=a.user_id LEFT JOIN identity.households h ON h.id=a.household_id
                WHERE a.mode=$1 AND a.user_id=$2 AND d.id=$3 AND u.state='enabled'
                AND d.expires_at>clock_timestamp()
                AND (CASE WHEN a.shared_history THEN h.shared_user_id ELSE a.user_id END)=$4
                FOR SHARE OF a,d,u")
                .bind(crate::access::mode().map_err(|_| Error::Unavailable)?)
                .bind(actor.user_id).bind(actor.device_id).bind(selection.user)
                .fetch_optional(&mut *tx).await?.is_some();
        if !enabled || !authorized {
            settle(tx, batch, claim, &[]).await?;
            return Err(Error::Stale);
        }
        sqlx::query("SELECT id FROM identity.users WHERE id=$1 OR id IN (
            SELECT user_id FROM identity.jellyfin_user_links WHERE source_id=$2 AND jellyfin_user_id=$3 AND identity.active_history(user_id,$4))
            ORDER BY id FOR UPDATE")
            .bind(selection.user)
            .bind(&root.source_key)
            .bind(&root.profile)
            .bind(crate::access::mode().map_err(|_| Error::Unavailable)?)
            .execute(&mut *tx)
            .await?;
        if let Err(error) = selection
            .resolve(&mut tx)
            .await
            .and_then(|p| p.check(&plan.token))
        {
            settle(tx, batch, claim, &[]).await?;
            return Err(error);
        }
        let mut targets = plan.targets.iter();
        let mut results = FuturesUnordered::new();
        let mut outcome = BatchResult::default();
        loop {
            while results.len() < 6
                && outcome.unknown.is_empty()
                && !reply.is_closed()
                && Instant::now() + Duration::from_secs(3) < deadline
            {
                let Some((id, external)) = targets.next() else {
                    break;
                };
                results.push(async move {
                    let status = provider
                        .set_watched(&root.profile, external, watched, batch.as_u128())
                        .await;
                    (*id, status)
                });
            }
            let Some((id, status)) = results.next().await else {
                break;
            };
            outcome.record(id, status);
        }
        if !outcome.unknown.is_empty() {
            // Keep the durable fence. Even after reconciliation pre-dispatch data is obsolete.
            advance_epochs(&mut tx, root).await?;
        } else {
            finish(&mut tx, root, &outcome.confirmed, watched).await?;
        }
        settle(tx, batch, claim, &outcome.unknown).await?;
        Ok(outcome.counts(plan.count()))
    }
}

#[derive(Default)]
struct BatchResult {
    confirmed: Vec<Uuid>,
    unknown: Vec<Uuid>,
}

impl BatchResult {
    fn record(&mut self, id: Uuid, status: WatchOutcome) {
        match status {
            WatchOutcome::Confirmed => self.confirmed.push(id),
            WatchOutcome::Rejected => (),
            WatchOutcome::Unknown => self.unknown.push(id),
        }
    }

    fn counts(&self, total: u32) -> (u32, u32) {
        let updated = self.confirmed.len() as u32;
        (updated, total - updated)
    }
}

async fn settle(
    mut tx: Transaction<'_, Postgres>,
    batch: Uuid,
    claim: Uuid,
    unknown: &[Uuid],
) -> Result<()> {
    sqlx::query("SELECT personal.finish_watch_dispatch($1,$2,$3)")
        .bind(batch)
        .bind(claim)
        .bind(unknown)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn advance_epochs(db: &mut PgConnection, root: &Root) -> Result<Vec<(Uuid, String, i64)>> {
    Ok(sqlx::query_as(
        "INSERT INTO playback.freshness(user_id,source_id,binding_revision,epoch)
         SELECT u.id,$1,u.updated_at::text,1 FROM identity.users u JOIN identity.jellyfin_user_links l ON l.user_id=u.id
         WHERE l.source_id=$2 AND l.jellyfin_user_id=$3 AND u.state='enabled' AND identity.active_history(u.id,$4)
         ON CONFLICT(user_id,source_id,binding_revision) DO UPDATE SET epoch=playback.freshness.epoch+1,updated_at=clock_timestamp()
         RETURNING user_id,binding_revision,epoch")
        .bind(root.source).bind(&root.source_key).bind(&root.profile)
        .bind(crate::access::mode().map_err(|_| Error::Unavailable)?).fetch_all(db).await?)
}

async fn finish(
    db: &mut PgConnection,
    root: &Root,
    confirmed: &[Uuid],
    watched: bool,
) -> Result<()> {
    for (user, revision, epoch) in advance_epochs(db, root).await? {
        // Preserve the original expiry for unaffected observations, never revive an older epoch.
        sqlx::query("UPDATE personal.watched_snapshots SET playback_epoch=$4 WHERE user_id=$1 AND source_id=$2 AND binding_revision=$3 AND playback_epoch=$4-1")
            .bind(user).bind(root.source).bind(&revision).bind(epoch).execute(&mut *db).await?;
        sqlx::query("UPDATE personal.watch_confirmations SET playback_epoch=$4 WHERE user_id=$1 AND source_id=$2 AND binding_revision=$3 AND playback_epoch=$4-1")
            .bind(user).bind(root.source).bind(&revision).bind(epoch).execute(&mut *db).await?;
        sqlx::query("INSERT INTO personal.watch_confirmations(user_id,source_id,binding_revision,playback_epoch,source_item_id,watched)
            SELECT $1,$2,$3,$4,unnest($5::uuid[]),$6
            ON CONFLICT(user_id,source_id,source_item_id) DO UPDATE SET binding_revision=$3,playback_epoch=$4,watched=$6,fetched_at=clock_timestamp()")
            .bind(user).bind(root.source).bind(&revision).bind(epoch).bind(confirmed).bind(watched).execute(&mut *db).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Selection, Root) {
        let selection = Selection {
            user: Uuid::new_v4(),
            id: "series".into(),
            source: "source".into(),
            library: "shows".into(),
        };
        let root = Root {
            source: Uuid::new_v4(),
            source_key: "source".into(),
            connection: Uuid::new_v4(),
            generation: 1,
            revision: "current".into(),
            profile: "personal".into(),
            epoch: 3,
            item: Uuid::new_v4(),
            source_item: Uuid::new_v4(),
            external_id: "external".into(),
            kind: "series".into(),
        };
        (selection, root)
    }

    #[test]
    fn bulk_confirmation_rejects_stale_targets_and_preserves_profile_isolation() {
        let (mut selection, root) = fixture();
        let mut targets = vec![(Uuid::new_v4(), "a".into()), (Uuid::new_v4(), "b".into())];
        let plan = selection.plan(root, targets.clone()).unwrap();
        assert_eq!(plan.count(), 2);
        assert_eq!(plan.token.len(), 64);
        let token = plan.token;
        let mut root = plan.root;
        let original = selection.user;
        selection.user = Uuid::new_v4();
        let changed = selection.plan(root, targets.clone()).unwrap();
        assert!(changed.check(&token).is_err());
        selection.user = original;
        root = changed.root;
        root.profile = "other".into();
        let changed = selection.plan(root, targets.clone()).unwrap();
        assert!(changed.check(&token).is_err());
        root = changed.root;
        root.profile = "personal".into();
        targets[1].1 = "replacement".into();
        let changed = selection.plan(root, targets.clone()).unwrap();
        assert!(changed.check(&token).is_err());
        targets[1].1 = "b".into();
        root = changed.root;
        root.epoch += 1;
        assert!(
            selection
                .plan(root, targets)
                .unwrap()
                .check(&token)
                .is_err()
        );
    }

    #[test]
    fn partial_bulk_counts_include_rejected_unknown_and_undispatched() {
        let mut result = BatchResult::default();
        result.record(Uuid::new_v4(), WatchOutcome::Confirmed);
        assert_eq!(result.counts(1), (1, 0));
        result.record(Uuid::new_v4(), WatchOutcome::Rejected);
        assert_eq!(result.counts(2), (1, 1));
        assert!(result.unknown.is_empty());
        let ambiguous = Uuid::new_v4();
        result.record(ambiguous, WatchOutcome::Unknown);
        assert_eq!(result.unknown, vec![ambiguous]);
        assert_eq!(result.counts(4), (1, 3));
    }
}
