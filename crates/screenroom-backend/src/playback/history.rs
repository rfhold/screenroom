use super::*;

pub enum HistoryOutcome {
    NotDispatched,
    Completed,
    Unknown,
}

impl Operation {
    pub fn local_receipt(&self) -> bool {
        matches!(self.kind.as_str(), "event" | "stop")
            && self
                .result
                .as_ref()
                .is_some_and(|r| r["outcome"]["local"] == true)
    }
}

pub(super) async fn accept(
    tx: &mut Transaction<'_, Postgres>,
    operation: &Operation,
) -> Result<()> {
    if operation.kind == "stop" {
        // Leave a bounded window for the final report. Crash recovery releases
        // cleanup immediately; a lost worker cannot strand a device.
        sqlx::query(
            "UPDATE playback.cleanup SET available_at=clock_timestamp()+interval '30 seconds'
                     WHERE session_id=$1 AND revoke_device AND state='pending'",
        )
        .bind(operation.session_id)
        .execute(&mut **tx)
        .await?;
    } else {
        let paused = operation.body["paused"].as_bool().ok_or(Error::Stale)?;
        sqlx::query("UPDATE playback.sessions SET lease_until=LEAST(absolute_until,clock_timestamp()+make_interval(secs=>$2::int)),
                     state=CASE WHEN $3 THEN 'paused' ELSE 'playing' END,
                     paused_at=CASE WHEN $3 THEN COALESCE(paused_at,clock_timestamp()) ELSE NULL END,
                     updated_at=clock_timestamp() WHERE id=$1")
            .bind(operation.session_id).bind(LEASE_SECONDS).bind(paused).execute(&mut **tx).await?;
    }
    // This status completes the local mutation. Only effects carry provider evidence.
    sqlx::query("UPDATE playback.operations SET status='confirmed',finished_at=clock_timestamp() WHERE id=$1")
        .bind(operation.id).execute(&mut **tx).await?;
    record_snapshot(tx, operation, &serde_json::json!({"local":true})).await
}

impl PlaybackRepository {
    pub async fn accept_event(
        &self,
        authority: &Authority<'_>,
        sequence: u32,
        revision: u32,
        event: &EventBody,
    ) -> Result<Reservation> {
        self.reserve_in(
            authority,
            Mutation::Event { sequence },
            revision,
            &event.normalized()?,
            false,
            true,
        )
        .await
    }

    pub async fn accept_stop(
        &self,
        authority: &Authority<'_>,
        request_id: Uuid,
        final_sequence: u32,
        revision: u32,
        body: &Value,
    ) -> Result<Reservation> {
        self.reserve_in(
            authority,
            Mutation::Stop {
                request_id,
                final_sequence,
            },
            revision,
            body,
            false,
            true,
        )
        .await
    }

    /// Capture after commit. Waiting for the WAL writer holds no row locks,
    /// ownership connection, or pool slot between probes.
    pub async fn wal_marker(&self) -> Result<String> {
        Ok(
            sqlx::query_scalar("SELECT pg_current_wal_insert_lsn()::text")
                .fetch_one(&self.pool)
                .await?,
        )
    }

    pub async fn wait_for_wal(&self, marker: &str) -> Result<()> {
        loop {
            let flushed: bool =
                sqlx::query_scalar("SELECT pg_current_wal_flush_lsn() >= $1::text::pg_lsn")
                    .bind(marker)
                    .fetch_one(&self.pool)
                    .await?;
            if flushed {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }

    /// The only history queue lives in the owning gateway. Never reconstruct
    /// work from receipts on restart, even when an operation was never sent.
    pub async fn prepare_history(&self, operation: &Operation) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        skip_disk_wait(&mut tx).await?;
        let session = history_authority(&mut tx, operation, self.control_device, false).await?;
        reserve_effect(&mut tx, &session, operation.id).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn dispatch_history(&self, operation: &Operation) -> Result<Session> {
        let mut tx = self.pool.begin().await?;
        skip_disk_wait(&mut tx).await?;
        let session = history_authority(&mut tx, operation, self.control_device, false).await?;
        let claimed = sqlx::query(
            "UPDATE playback.operations o SET dispatched=true WHERE id=$1 AND claim=$2
            AND NOT dispatched AND (body->>'kind'='heartbeat' OR EXISTS(
                SELECT FROM playback.effects WHERE operation_id=o.id AND status='pending'))",
        )
        .bind(operation.id)
        .bind(operation.claim)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if claimed != 1 {
            return Err(Error::Stale);
        }
        tx.commit().await?;
        if operation.body["kind"] == "heartbeat" {
            return Ok(session);
        }
        // Flush both the effect and its single dispatch claim without holding
        // session locks. Recovery can safely release an unclaimed reservation.
        self.wait_for_wal(&self.wal_marker().await?).await?;
        let mut tx = self.pool.begin().await?;
        skip_disk_wait(&mut tx).await?;
        let session = history_authority(&mut tx, operation, self.control_device, true).await?;
        tx.commit().await?;
        Ok(session)
    }

    pub async fn finish_history(
        &self,
        operation: &Operation,
        outcome: HistoryOutcome,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        skip_disk_wait(&mut tx).await?;
        let _: Option<String> = sqlx::query_scalar("SELECT playback.lock_user($1)")
            .bind(operation.user_id)
            .fetch_one(&mut *tx)
            .await?;
        let session = locked_session(&mut tx, operation.session_id).await?;
        // Only the owning worker can prove that the dispatch guard never
        // returned success, including after a claim made before the WAL wait.
        let changed = sqlx::query("UPDATE playback.effects e SET
            status=CASE WHEN $5 THEN 'no_effect' WHEN $3 THEN 'completed' ELSE 'unknown' END,
            evidence=CASE WHEN $5 THEN 'not_dispatched' WHEN $3 THEN 'remote_completion' END,
            updated_at=clock_timestamp() FROM playback.operations o WHERE o.id=$1 AND o.claim=$2
            AND o.session_id=$4 AND o.status='confirmed' AND e.operation_id=o.id AND e.status='pending'")
            .bind(operation.id).bind(operation.claim).bind(matches!(outcome,HistoryOutcome::Completed))
            .bind(session.id).bind(matches!(outcome,HistoryOutcome::NotDispatched)).execute(&mut *tx).await?.rows_affected();
        if changed == 1 {
            advance_epoch(&mut tx, &session).await?;
        }
        if operation.kind == "stop" && session.state == "stopped" {
            sqlx::query(
                "UPDATE playback.cleanup SET available_at=clock_timestamp()
                         WHERE session_id=$1 AND revoke_device AND state='pending'",
            )
            .bind(session.id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

async fn history_authority(
    tx: &mut Transaction<'_, Postgres>,
    operation: &Operation,
    device: Option<Uuid>,
    claimed: bool,
) -> Result<Session> {
    let revision = lock_user(tx, operation.user_id).await?;
    let session = locked_session(tx, operation.session_id).await?;
    if session.user_id != operation.user_id
        || Some(app_device(&session.capabilities)?) != device
        || session.binding_revision != operation.binding_revision
        || session.transport_revision != operation.transport_revision
        || !lifetime_valid(
            session.lease_until,
            session.absolute_until,
            session.paused_at,
            Utc::now(),
        )
    {
        return Err(Error::Stale);
    }
    require_binding(tx, &session, &revision).await?;
    let valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM playback.operations
        WHERE id=$1 AND claim=$2 AND session_id=$3 AND transport_revision=$4 AND kind=$5
        AND status='confirmed' AND result->'outcome'->>'local'='true' AND dispatched=$7 AND body=$6
        AND (NOT $7 OR EXISTS(SELECT FROM playback.effects WHERE operation_id=$1 AND status='pending')))")
        .bind(operation.id).bind(operation.claim).bind(session.id).bind(session.transport_revision)
        .bind(&operation.kind).bind(&operation.body).bind(claimed).fetch_one(&mut **tx).await?;
    if !valid {
        return Err(Error::Stale);
    }
    if operation.kind == "stop" && session.state == "stopped" {
        let eligible: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM playback.cleanup
            WHERE session_id=$1 AND revoke_device AND state='pending' AND available_at>clock_timestamp())
            AND NOT EXISTS(SELECT FROM playback.sessions newer JOIN playback.sessions old ON old.id=$1
                WHERE newer.connection_id=old.connection_id AND newer.remote_profile_id=old.remote_profile_id
                AND newer.external_item_id=old.external_item_id AND newer.id<>old.id AND newer.created_at>=old.created_at)")
            .bind(session.id).fetch_one(&mut **tx).await?;
        if !eligible {
            return Err(Error::Stale);
        }
    } else if operation.kind != "event" || !matches!(session.state.as_str(), "playing" | "paused") {
        return Err(Error::Stale);
    }
    Ok(session)
}
