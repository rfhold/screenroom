pub const MAX_MS: u64 = 922_337_203_685_477;

pub fn failure_message(code: &screenroom_client_core::PlaybackErrorCode) -> &'static str {
    use screenroom_client_core::PlaybackErrorCode as Error;
    match code {
        Error::ProfileRequired => "Open Settings and link a Jellyfin profile to play this title.",
        Error::ProfileChanged => {
            "Your Jellyfin profile changed. Close the player, then reopen this title."
        }
        Error::SourceUnavailable | Error::UpstreamUnavailable => {
            "The media source is unavailable. Close the player and try later."
        }
        Error::ItemUnavailable => "This title is not available to play right now.",
        Error::UnsupportedMedia => "The player doesn’t support this video format.",
        Error::TranscodingUnavailable => "No compatible video format is available for this title.",
        Error::PlaybackAuthorizationUnavailable => {
            "Couldn’t get permission to play this title. Close the player and try later."
        }
        Error::PlaybackConflict | Error::OperationConflict => {
            "Couldn’t complete the playback change. Check playback in settings."
        }
        Error::SessionExpired => "This playback session expired. Reopen the title to continue.",
        Error::CapacityExhausted => "Too many videos are playing. Close the player and try later.",
        Error::Unspecified => {
            "Playback is unavailable. Check playback in settings or close the player."
        }
    }
}

pub fn session_blocked(session: &screenroom_client_core::PlaybackSession) -> bool {
    use screenroom_client_core::{PlaybackReportOutcome as Outcome, PlaybackState as State};
    !matches!(session.state, State::Ready | State::Playing | State::Paused)
        || session.transport.is_none()
        || session.failure_code.is_some()
        || session.cleanup_pending
        || session.pending_operation.is_some()
        || !matches!(
            session.report_outcome,
            Outcome::NotSent | Outcome::Confirmed
        )
}

pub fn accepted_report(
    current: &screenroom_client_core::PlaybackSession,
    sequence: u32,
    paused: bool,
    response: &screenroom_client_core::ReportPlaybackEventResponse,
) -> bool {
    use screenroom_client_core::PlaybackState as State;
    let expected = if paused {
        State::Paused
    } else {
        State::Playing
    };
    response.accepted_sequence == sequence
        && response.session.as_ref().is_some_and(|next| {
            !session_blocked(next)
                && next.state == expected
                && next.last_accepted_sequence == sequence
                && next.report_outcome == response.report_outcome
                && next.session_id == current.session_id
                && next.control_capability == current.control_capability
                && next.transport_revision == current.transport_revision
                && next.transport == current.transport
                && next.tracks == current.tracks
                && next.selected_source == current.selected_source
        })
}

pub fn milliseconds(value: &str) -> Option<u64> {
    if value.is_empty() || value.len() > 20 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse::<u64>().ok().filter(|ms| *ms <= MAX_MS)
}

pub fn logical_position(media: u64, offset: u64) -> Option<u64> {
    media.checked_add(offset).filter(|ms| *ms <= MAX_MS)
}

pub fn media_position(logical: u64, offset: u64) -> Option<u64> {
    logical.checked_sub(offset)
}

pub fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

#[derive(Default)]
pub struct Timeline {
    pub offset: u64,
    pub position: u64,
    pub duration: Option<u64>,
    pending: Option<u64>,
    exit: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum SeekAction {
    Native(u64),
    Gateway(u64),
}

#[derive(Default, Clone, Copy)]
pub struct Scrub {
    pub target: Option<u64>,
    previewed: Option<u64>,
}

impl Scrub {
    pub fn preview(&mut self, timeline: &Timeline) -> Option<u64> {
        let target = self.target?;
        if timeline.at_end(target) || self.previewed == Some(target) {
            return None;
        }
        let SeekAction::Native(position) = timeline.seek(target)? else {
            return None;
        };
        self.previewed = Some(target);
        Some(position)
    }

    pub fn finish(self, timeline: &Timeline, commit: bool) -> Option<u64> {
        if commit && self.target.is_some() {
            self.target
        } else {
            self.previewed.map(|_| timeline.position)
        }
    }
}

pub fn transport_update(
    session: &screenroom_client_core::PlaybackSession,
    request_id: String,
    position: u64,
    choices: Option<screenroom_client_core::PlaybackTrackChoices>,
    fallback: bool,
    quality: Option<screenroom_client_core::PlaybackQuality>,
) -> screenroom_client_core::UpdatePlaybackSessionRequest {
    screenroom_client_core::UpdatePlaybackSessionRequest {
        session_id: session.session_id.clone(),
        control_capability: session.control_capability.clone(),
        request_id,
        expected_transport_revision: session.transport_revision,
        position_ms: position.to_string(),
        track_choices: choices,
        compatible_transcode_fallback: fallback.then_some(true),
        quality,
    }
}

pub fn resume_hint(
    beginning: bool,
    progress: Option<u8>,
    runtime_ms: Option<u64>,
) -> Option<(u64, u64)> {
    let percent = progress.filter(|p| !beginning && (1..100).contains(p))?;
    let total = runtime_ms.filter(|ms| *ms > 0).unwrap_or(100);
    Some((total.saturating_mul(u64::from(percent)) / 100, total))
}

pub fn skip(from: u64, forward: bool, duration: Option<u64>) -> u64 {
    if forward {
        from.saturating_add(10_000)
            .min(duration.unwrap_or(u64::MAX))
    } else {
        from.saturating_sub(10_000)
    }
}

impl Timeline {
    pub fn stage_seek(&mut self, target: u64) {
        self.pending = Some(target);
    }
    pub fn requested(&self) -> u64 {
        self.pending.unwrap_or(self.position)
    }
    pub fn confirm_seek(&mut self) {
        if let Some(target) = self.pending.take()
            && self.exit.is_none()
        {
            self.position = target;
        }
    }
    pub fn stage_transport(&mut self, confirmed: u64) {
        self.stage_seek(self.position);
        self.position = confirmed;
    }
    pub fn at_end(&self, logical: u64) -> bool {
        self.exit.is_none() && logical > 0 && self.duration == Some(logical)
    }
    pub fn finish(&mut self) {
        if let Some(duration) = self.duration {
            self.position = duration;
        }
    }
    pub fn from_transport(
        transport: &screenroom_client_core::PlaybackTransport,
        saved_position: Option<u64>,
    ) -> Option<Self> {
        let offset = milliseconds(&transport.timeline_offset_ms)?;
        let position = saved_position.or_else(|| milliseconds(&transport.start_position_ms))?;
        let duration = match transport.duration_ms.as_deref() {
            Some(value) => Some(milliseconds(value)?),
            None => None,
        };
        media_position(position, offset)?;
        Some(Self::new(offset, position, duration))
    }
    pub fn seek(&self, logical: u64) -> Option<SeekAction> {
        if self.exit.is_some() || logical > MAX_MS || self.duration.is_some_and(|d| logical > d) {
            return None;
        }
        Some(match media_position(logical, self.offset) {
            Some(media) => SeekAction::Native(media),
            None => SeekAction::Gateway(logical),
        })
    }
    pub fn new(offset: u64, position: u64, duration: Option<u64>) -> Self {
        Self {
            offset,
            position,
            duration,
            pending: None,
            exit: None,
        }
    }
    pub fn observe(&mut self, media: u64) -> Option<u64> {
        if let Some(exit) = self.exit {
            return Some(exit);
        }
        self.position = logical_position(media, self.offset)?;
        Some(self.position)
    }
    pub fn freeze(&mut self) -> u64 {
        *self.exit.get_or_insert(self.position)
    }
}

/// Whether a stream stopped well before the end, as it does when the server falls behind.
pub fn ends_early(position: u64, duration: Option<u64>) -> bool {
    duration.is_some_and(|duration| position.saturating_add(30_000) < duration)
}

#[derive(Default)]
pub struct Reports {
    started: bool,
    sequence: u32,
    uncertain: bool,
}
impl Reports {
    pub fn uncertain(&self) -> bool {
        self.uncertain
    }
    pub fn fail(&mut self) {
        self.uncertain = true;
    }
    pub fn final_sequence(&self, accepted: u32) -> u32 {
        self.sequence.max(accepted).saturating_add(1)
    }
    pub fn next(&mut self, start: bool, accepted: u32) -> Option<u32> {
        if self.uncertain || start == self.started {
            return None;
        }
        self.sequence = self.sequence.max(accepted).checked_add(1)?;
        self.started |= start;
        Some(self.sequence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skips_are_ten_seconds_and_clamp_to_both_endpoints() {
        assert_eq!(skip(20_000, true, None), 30_000);
        assert_eq!(skip(20_000, false, None), 10_000);
        assert_eq!(skip(1_000, false, Some(60_000)), 0);
        assert_eq!(skip(51_000, true, Some(60_000)), 60_000);
    }
    #[test]
    fn scrub_coalesces_and_cancel_returns_to_saved_position_without_gateway_updates() {
        let timeline = Timeline::new(20_000, 42_000, Some(90_000));
        let mut scrub = Scrub::default();
        for t in [25_000, 30_000, 36_000] {
            scrub.target = Some(t);
        }
        assert_eq!(scrub.preview(&timeline), Some(16_000));
        assert_eq!(scrub.preview(&timeline), None);
        scrub.target = Some(1_000);
        assert_eq!(scrub.preview(&timeline), None);
        assert_eq!(scrub.finish(&timeline, true), Some(1_000));
        assert_eq!(scrub.finish(&timeline, false), Some(42_000));
        assert_eq!(timeline.position, 42_000);
    }
    #[test]
    fn exact_end_freezes_the_final_observation() {
        let mut timeline = Timeline::new(3_000, 42_000, Some(90_000));
        assert!(!timeline.at_end(89_999));
        assert!(timeline.at_end(90_000));
        timeline.finish();
        assert_eq!(timeline.freeze(), 90_000);
        assert_eq!(timeline.observe(0), Some(90_000));
        assert!(!timeline.at_end(90_000));
    }
    #[test]
    fn resume_preview_uses_percentage_without_guessing_a_duration() {
        assert_eq!(
            resume_hint(false, Some(40), Some(120_000)),
            Some((48_000, 120_000))
        );
        assert_eq!(resume_hint(false, Some(40), None), Some((40, 100)));
        assert_eq!(resume_hint(true, Some(40), None), None);
        assert_eq!(resume_hint(false, None, None), None);
    }
    #[test]
    fn only_a_stream_that_stops_far_from_the_end_is_early() {
        assert!(ends_early(3_600_000, Some(9_000_000)));
        assert!(!ends_early(8_990_000, Some(9_000_000)));
        assert!(!ends_early(5_000, None));
    }

    #[test]
    fn pre_origin_seek_updates_gateway_at_exact_target_and_installs_new_timeline() {
        use screenroom_client_core::{PlaybackSession, PlaybackTransport};
        let mut timeline = Timeline::new(120_000, 160_000, Some(300_000));
        let SeekAction::Gateway(target) = timeline.seek(30_000).unwrap() else {
            panic!("pre-origin seek must negotiate a gateway transport");
        };
        let current = PlaybackSession {
            transport_revision: 3,
            ..Default::default()
        };
        let request = transport_update(
            &current,
            "exact-seek-request".into(),
            target,
            None,
            false,
            None,
        );
        assert_eq!(request.position_ms, "30000");
        assert_eq!(request.expected_transport_revision, 3);
        assert_eq!(request.track_choices, None);
        assert_eq!(request.compatible_transcode_fallback, None);
        let exact_retry = request.clone();
        assert_eq!(exact_retry, request);
        timeline.stage_seek(target);
        assert_eq!(timeline.requested(), 30_000);
        assert_eq!(timeline.freeze(), 160_000);
        let transport = PlaybackTransport {
            revision: 4,
            timeline_offset_ms: "20000".into(),
            start_position_ms: request.position_ms,
            duration_ms: Some("300000".into()),
            ..Default::default()
        };
        let mut next = Timeline::from_transport(&transport, None).unwrap();
        next.stage_transport(timeline.position);
        assert_eq!(next.position, 160_000);
        assert_eq!(next.requested(), 30_000);
        next.confirm_seek();
        assert_eq!(next.position, 30_000);
        assert_eq!(next.seek(30_000), Some(SeekAction::Native(10_000)));
        assert_eq!(next.observe(10_000), Some(30_000));
        assert_eq!(next.observe(15_000), Some(35_000));
        assert_eq!(next.freeze(), 35_000);
        assert_eq!(next.observe(0), Some(35_000));
    }

    #[test]
    fn pending_native_seek_never_changes_recovery_or_frozen_exit_position() {
        let mut timeline = Timeline::new(10_000, 80_000, Some(120_000));
        timeline.stage_seek(30_000);
        assert_eq!(timeline.requested(), 30_000);
        assert_eq!(timeline.position, 80_000);
        timeline.confirm_seek();
        assert_eq!(timeline.position, 30_000);
        timeline.stage_seek(90_000);
        assert_eq!(timeline.freeze(), 30_000);
        timeline.confirm_seek();
        assert_eq!(timeline.position, 30_000);
    }

    #[test]
    fn pre_origin_seek_to_zero_and_seek_bounds_remain_logical() {
        let timeline = Timeline::new(120_000, 160_000, Some(300_000));
        assert_eq!(timeline.seek(0), Some(SeekAction::Gateway(0)));
        assert_eq!(timeline.seek(120_000), Some(SeekAction::Native(0)));
        assert_eq!(timeline.seek(300_000), Some(SeekAction::Native(180_000)));
        assert_eq!(timeline.seek(300_001), None);
    }
    #[test]
    fn locally_accepted_start_and_pause_keep_transport_usable_without_history_confirmation() {
        use screenroom_client_core::{
            PlaybackReportOutcome as Outcome, PlaybackSession, PlaybackState as State,
            PlaybackTransport, ReportPlaybackEventResponse,
        };
        let mut current = PlaybackSession {
            state: State::Ready,
            transport: Some(PlaybackTransport {
                revision: 2,
                ..Default::default()
            }),
            transport_revision: 2,
            session_id: "session".into(),
            control_capability: "control".into(),
            report_outcome: Outcome::NotSent,
            ..Default::default()
        };
        let mut reports = Reports::default();
        for (sequence, state) in [(1, State::Playing), (2, State::Paused)] {
            let paused = state == State::Paused;
            assert_eq!(
                reports.next(sequence == 1, current.last_accepted_sequence),
                Some(sequence)
            );
            let next = PlaybackSession {
                state,
                last_accepted_sequence: sequence,
                ..current.clone()
            };
            let mut reply = ReportPlaybackEventResponse {
                accepted_sequence: sequence,
                report_outcome: Outcome::NotSent,
                session: Some(next.clone()),
            };
            assert!(accepted_report(&current, sequence, paused, &reply));
            assert!(!accepted_report(&current, sequence, !paused, &reply));
            reply.accepted_sequence -= 1;
            assert!(!accepted_report(&current, sequence, paused, &reply));
            reply.accepted_sequence = sequence;
            for invalid in [
                PlaybackSession {
                    last_accepted_sequence: sequence - 1,
                    ..next.clone()
                },
                PlaybackSession {
                    state: State::Ready,
                    ..next.clone()
                },
                PlaybackSession {
                    transport_revision: 3,
                    ..next.clone()
                },
                PlaybackSession {
                    transport: Some(PlaybackTransport {
                        media_url: "https://example.invalid/replaced".into(),
                        ..next.transport.clone().unwrap()
                    }),
                    ..next.clone()
                },
                PlaybackSession {
                    control_capability: "different".into(),
                    ..next.clone()
                },
                PlaybackSession {
                    selected_source: Some(Default::default()),
                    ..next.clone()
                },
                PlaybackSession {
                    failure_code: Some(screenroom_client_core::PlaybackErrorCode::ProfileChanged),
                    ..next.clone()
                },
                PlaybackSession {
                    pending_operation: Some(Default::default()),
                    ..next.clone()
                },
                PlaybackSession {
                    report_outcome: Outcome::Confirmed,
                    ..next.clone()
                },
            ] {
                reply.session = Some(invalid);
                assert!(!accepted_report(&current, sequence, paused, &reply));
            }
            current = next;
        }
        assert_eq!(reports.final_sequence(current.last_accepted_sequence), 3);
    }

    #[test]
    fn uncertain_terminal_and_missing_transport_sessions_never_play() {
        use screenroom_client_core::{
            PlaybackReportOutcome as Outcome, PlaybackSession, PlaybackState as State,
            PlaybackTransport,
        };
        let ready = PlaybackSession {
            state: State::Ready,
            transport: Some(PlaybackTransport::default()),
            report_outcome: Outcome::NotSent,
            ..Default::default()
        };
        assert!(!session_blocked(&ready));
        for state in [
            State::Preparing,
            State::Stopping,
            State::Stopped,
            State::Expired,
            State::Failed,
            State::Uncertain,
            State::Unspecified,
        ] {
            assert!(session_blocked(&PlaybackSession {
                state,
                ..ready.clone()
            }));
        }
        for report_outcome in [
            Outcome::Pending,
            Outcome::Uncertain,
            Outcome::Failed,
            Outcome::Unspecified,
        ] {
            assert!(session_blocked(&PlaybackSession {
                report_outcome,
                ..ready.clone()
            }));
        }
        assert!(session_blocked(&PlaybackSession {
            transport: None,
            ..ready.clone()
        }));
        assert!(session_blocked(&PlaybackSession {
            cleanup_pending: true,
            ..ready
        }));
    }

    #[test]
    fn offsets_apply_once_and_backward_seek_is_not_monotonic() {
        let mut timeline = Timeline {
            offset: 120_000,
            ..Default::default()
        };
        assert_eq!(timeline.observe(40_000), Some(160_000));
        assert_eq!(media_position(130_000, timeline.offset), Some(10_000));
        assert_eq!(timeline.observe(10_000), Some(130_000));
        assert_eq!(media_position(100_000, timeline.offset), None);
    }

    #[test]
    fn exit_position_survives_detach_and_late_events() {
        let mut timeline = Timeline {
            position: 80_000,
            ..Default::default()
        };
        assert_eq!(timeline.freeze(), 80_000);
        assert_eq!(timeline.observe(0), Some(80_000));
        assert_eq!(timeline.freeze(), 80_000);
    }

    #[test]
    fn checked_wide_timelines_and_labels() {
        assert_eq!(milliseconds("922337203685477"), Some(MAX_MS));
        for value in ["", "-1", "1.0", "1e5", "922337203685478"] {
            assert_eq!(milliseconds(value), None);
        }
        assert_eq!(logical_position(MAX_MS, 1), None);
        assert_eq!(clock(3_661_000), "1:01:01");
        assert_eq!(clock(61_000), "1:01");
    }
    #[test]
    fn unavailable_states_offer_friendly_actions_without_raw_provider_errors() {
        use screenroom_client_core::PlaybackErrorCode as Error;
        assert_eq!(
            failure_message(&Error::ProfileRequired),
            "Open Settings and link a Jellyfin profile to play this title."
        );
        assert_eq!(
            failure_message(&Error::ItemUnavailable),
            "This title is not available to play right now."
        );
        assert!(!failure_message(&Error::UpstreamUnavailable).contains("http"));
    }

    #[test]
    fn reports_are_ordered_and_start_is_never_replayed_after_ambiguity() {
        let mut reports = Reports::default();
        assert_eq!(reports.next(false, 0), None);
        assert_eq!(reports.next(true, 0), Some(1));
        assert_eq!(reports.next(true, 1), None);
        assert_eq!(reports.next(false, 1), Some(2));
        reports.fail();
        assert!(reports.uncertain());
        assert_eq!(reports.next(true, 2), None);
        assert_eq!(reports.next(false, 2), None);
        assert_eq!(reports.final_sequence(2), 3);
    }

    #[test]
    fn reports_follow_sequence_not_position_and_reject_overflow() {
        let mut reports = Reports::default();
        assert_eq!(reports.next(true, 9), Some(10));
        assert_eq!(reports.next(false, 10), Some(11));
        assert_eq!(reports.next(false, u32::MAX), None);
    }
}
