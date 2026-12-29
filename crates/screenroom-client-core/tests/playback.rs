#![cfg(not(target_arch = "wasm32"))]
use screenroom_client_core::*;
use screenroom_proto::playback_gateway::v1 as w;
use screenroom_proto::user::v1 as user;
use std::sync::{Arc, Mutex};
use tonic::{Request, Response, Status};

const ID: &str = "11111111-1111-4111-8111-111111111111";
#[derive(Clone, Default)]
struct Double {
    creates: Arc<Mutex<Vec<w::CreatePlaybackSessionRequest>>>,
    reports: Arc<Mutex<Vec<u32>>>,
    checks: Arc<Mutex<usize>>,
    consumed: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}
#[tonic::async_trait]
impl user::account_service_server::AccountService for Double {
    async fn sign_in(
        &self,
        _: Request<user::SignInRequest>,
    ) -> Result<Response<user::SignInResponse>, Status> {
        unreachable!()
    }
    async fn manage(
        &self,
        request: Request<user::ManageRequest>,
    ) -> Result<Response<user::ManageResponse>, Status> {
        assert_eq!(request.into_inner().action.unwrap().operation, "history");
        Ok(Response::new(user::ManageResponse {
            result: Some(Default::default()),
        }))
    }
    async fn connect(
        &self,
        request: Request<user::ConnectRequest>,
    ) -> Result<Response<user::ConnectResponse>, Status> {
        assert_eq!(request.into_inner().action.unwrap().operation, "pulse");
        let command = user::DeviceAction {
            operation: "pause".into(),
            session_id: ID.into(),
            ..Default::default()
        };
        self.consumed.notify_one();
        self.release.notified().await;
        Ok(Response::new(user::ConnectResponse {
            result: Some(user::DeviceView {
                command: Some(command),
                ..Default::default()
            }),
        }))
    }
}
fn session() -> w::PlaybackSession {
    w::PlaybackSession {
        session_id: ID.into(),
        control_capability: "a".repeat(64),
        state: 2,
        report_outcome: 1,
        transport_revision: 1,
        ..Default::default()
    }
}
#[tonic::async_trait]
impl w::playback_service_server::PlaybackService for Double {
    async fn create_playback_session(
        &self,
        r: Request<w::CreatePlaybackSessionRequest>,
    ) -> Result<Response<w::CreatePlaybackSessionResponse>, Status> {
        assert!(r.metadata().contains_key("x-screenroom-user-id"));
        let request = r.into_inner();
        self.creates.lock().unwrap().push(request.clone());
        if request.item_id == "lost-reply"
            && self
                .creates
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.item_id == request.item_id)
                .count()
                == 1
        {
            return Err(Status::deadline_exceeded("lost reply"));
        }
        if request.item_id == "conflict" {
            return Err(Status::already_exists("playback_conflict"));
        }
        if request.item_id == "provider-deadline" {
            return Err(Status::deadline_exceeded("upstream_unavailable"));
        }
        if request.item_id == "cancel" {
            self.consumed.notify_one();
            return Err(Status::unavailable("lost reply"));
        }
        if request.item_id == "ambiguous" {
            return Err(Status::unavailable("private-secret"));
        }
        if request.item_id == "authorization_unavailable" {
            return Err(Status::unavailable("playback_authorization_unavailable"));
        }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        Ok(Response::new(w::CreatePlaybackSessionResponse {
            session: Some(session()),
        }))
    }
    async fn get_playback_session(
        &self,
        _: Request<w::GetPlaybackSessionRequest>,
    ) -> Result<Response<w::GetPlaybackSessionResponse>, Status> {
        *self.checks.lock().unwrap() += 1;
        let local = self.reports.lock().unwrap().last() == Some(&11);
        Ok(Response::new(w::GetPlaybackSessionResponse {
            session: (!self.reports.lock().unwrap().is_empty()).then(|| w::PlaybackSession {
                state: w::PlaybackState::Playing as i32,
                report_outcome: if local {
                    w::PlaybackReportOutcome::NotSent
                } else {
                    w::PlaybackReportOutcome::Confirmed
                } as i32,
                last_accepted_sequence: if local { 11 } else { 8 },
                ..session()
            }),
        }))
    }
    async fn update_playback_session(
        &self,
        _: Request<w::UpdatePlaybackSessionRequest>,
    ) -> Result<Response<w::UpdatePlaybackSessionResponse>, Status> {
        Err(Status::failed_precondition("profile_changed"))
    }
    async fn report_playback_event(
        &self,
        r: Request<w::ReportPlaybackEventRequest>,
    ) -> Result<Response<w::ReportPlaybackEventResponse>, Status> {
        let sequence = r.into_inner().sequence;
        self.reports.lock().unwrap().push(sequence);
        if sequence == 1 {
            let confirmed = w::PlaybackReportOutcome::Confirmed as i32;
            return Ok(Response::new(w::ReportPlaybackEventResponse {
                accepted_sequence: sequence,
                report_outcome: confirmed,
                session: Some(w::PlaybackSession {
                    report_outcome: confirmed,
                    last_accepted_sequence: sequence,
                    ..session()
                }),
            }));
        }
        Err(Status::deadline_exceeded("late confirmation"))
    }
    async fn stop_playback_session(
        &self,
        _: Request<w::StopPlaybackSessionRequest>,
    ) -> Result<Response<w::StopPlaybackSessionResponse>, Status> {
        Ok(Response::new(w::StopPlaybackSessionResponse {
            session: Some(session()),
        }))
    }
}
#[tokio::test]
async fn confirmed_report_preserves_consumed_command_but_identity_change_and_cancel_abort_pulses() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = Client::new(ClientConfig {
        endpoint: format!("http://{}", listener.local_addr().unwrap()),
        user_id: ID.into(),
        timeout_ms: 2000,
    })
    .unwrap()
    .with_session(ID.into(), "test-session".into())
    .unwrap();
    let incoming = futures::stream::unfold(listener, |listener| async {
        Some((listener.accept().await.map(|(s, _)| s), listener))
    });
    let double = Double::default();
    let task = tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(w::playback_service_server::PlaybackServiceServer::new(
                double.clone(),
            ))
            .add_service(user::account_service_server::AccountServiceServer::new(
                double.clone(),
            ))
            .serve_with_incoming(incoming),
    );
    let pulse = || async {
        let pending = tokio::spawn(client.clone().connect(DeviceAction {
            operation: "pulse".into(),
            ..Default::default()
        }));
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            double.consumed.notified(),
        )
        .await
        .unwrap();
        pending
    };
    let pending = pulse().await;
    let report = client
        .clone()
        .report_playback_event(ReportPlaybackEventRequest {
            session_id: ID.into(),
            control_capability: "a".repeat(64),
            transport_revision: 1,
            sequence: 1,
            kind: PlaybackEventKind::Heartbeat,
            position_ms: "75000".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(report.report_outcome, PlaybackReportOutcome::Confirmed);
    double.release.notify_one();
    let command = pending.await.unwrap().unwrap().command.unwrap();
    assert_eq!(command.operation, "pause");
    assert_eq!(command.session_id, ID);

    let pending = pulse().await;
    client
        .clone()
        .manage(AccountAction {
            operation: "history".into(),
            enabled: true,
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(matches!(
        pending.await.unwrap(),
        Err(ClientError::Cancelled)
    ));
    let pending = pulse().await;
    client.cancel_all();
    assert!(matches!(
        pending.await.unwrap(),
        Err(ClientError::Cancelled)
    ));
    task.abort();
}
#[tokio::test]
async fn dedicated_deadline_exact_create_recovery_no_report_replay_and_cancellation() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let double = Double::default();
    let server = double.clone();
    let incoming = futures::stream::unfold(listener, |listener| async {
        Some((listener.accept().await.map(|(s, _)| s), listener))
    });
    let task = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(w::playback_service_server::PlaybackServiceServer::new(
                server,
            ))
            .serve_with_incoming(incoming)
            .await
            .unwrap();
    });
    let client = Client::new(ClientConfig {
        endpoint,
        user_id: ID.into(),
        timeout_ms: 10,
    })
    .unwrap();
    let mut request = CreatePlaybackSessionRequest {
        request_id: ID.into(),
        item_id: "movie".into(),
        client_capabilities: Some(PlaybackClientCapabilities {
            mp4: true,
            h264: true,
            aac: true,
            ..Default::default()
        }),
        start_policy: PlaybackStartPolicy::Position,
        position_ms: Some("922337203685477".into()),
        ..Default::default()
    };
    assert!(
        client
            .clone()
            .create_playback_session(request.clone())
            .await
            .unwrap()
            .session
            .is_some()
    );
    assert_eq!(
        double.creates.lock().unwrap()[0].position_ms.as_deref(),
        Some("922337203685477")
    );
    assert_eq!(double.creates.lock().unwrap()[0].start_policy, 3);
    request.item_id = "ambiguous".into();
    assert!(matches!(
        client
            .clone()
            .create_playback_session(request.clone())
            .await,
        Err(ClientError::PlaybackUncertain)
    ));
    let requests = double.creates.lock().unwrap().clone();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1], requests[2]);
    request.item_id = "lost-reply".into();
    assert!(
        client
            .clone()
            .create_playback_session(request.clone())
            .await
            .unwrap()
            .session
            .is_some()
    );
    let requests = double.creates.lock().unwrap().clone();
    assert_eq!(requests.len(), 5);
    assert_eq!(requests[3], requests[4]);
    request.item_id = "conflict".into();
    assert!(matches!(
        client
            .clone()
            .create_playback_session(request.clone())
            .await,
        Err(ClientError::Playback {
            code: PlaybackErrorCode::PlaybackConflict
        })
    ));
    assert_eq!(double.creates.lock().unwrap().len(), 6);
    request.item_id = "provider-deadline".into();
    assert!(matches!(
        client
            .clone()
            .create_playback_session(request.clone())
            .await,
        Err(ClientError::PlaybackUncertain)
    ));
    assert_eq!(double.creates.lock().unwrap().len(), 7);
    assert!(matches!(
        client
            .clone()
            .get_playback_session(GetPlaybackSessionRequest {
                session_id: ID.into(),
                control_capability: "a".repeat(64)
            })
            .await,
        Err(ClientError::InvalidResponse { .. })
    ));
    assert!(matches!(
        client
            .clone()
            .update_playback_session(UpdatePlaybackSessionRequest {
                session_id: ID.into(),
                control_capability: "a".repeat(64),
                request_id: ID.into(),
                expected_transport_revision: 1,
                position_ms: "0".into(),
                ..Default::default()
            })
            .await,
        Err(ClientError::Playback {
            code: PlaybackErrorCode::ProfileChanged
        })
    ));
    request.item_id = "cancel".into();
    let mut event = ReportPlaybackEventRequest {
        session_id: ID.into(),
        control_capability: "a".repeat(64),
        transport_revision: 1,
        sequence: 8,
        kind: PlaybackEventKind::Heartbeat,
        position_ms: "75000".into(),
        ..Default::default()
    };
    let recovered = client
        .clone()
        .report_playback_event(event.clone())
        .await
        .unwrap();
    assert_eq!(recovered.accepted_sequence, 8);
    assert_eq!(recovered.report_outcome, PlaybackReportOutcome::Confirmed);
    event.sequence = 9;
    assert!(matches!(
        client.clone().report_playback_event(event.clone()).await,
        Err(ClientError::PlaybackUncertain)
    ));
    event.kind = PlaybackEventKind::Progress;
    event.sequence = 10;
    assert!(matches!(
        client.clone().report_playback_event(event.clone()).await,
        Err(ClientError::PlaybackUncertain)
    ));
    event.sequence = 11;
    let accepted = client
        .clone()
        .report_playback_event(event.clone())
        .await
        .unwrap();
    assert_eq!(accepted.accepted_sequence, 11);
    assert_eq!(accepted.report_outcome, PlaybackReportOutcome::NotSent);
    event.paused = true;
    assert!(matches!(
        client.clone().report_playback_event(event).await,
        Err(ClientError::PlaybackUncertain)
    ));
    assert_eq!(*double.reports.lock().unwrap(), [8, 9, 10, 11, 11]);
    assert_eq!(*double.checks.lock().unwrap(), 6);
    let pending = tokio::spawn(client.clone().create_playback_session(request.clone()));
    double.consumed.notified().await;
    client.cancel_all();
    assert!(matches!(
        pending.await.unwrap(),
        Err(ClientError::PlaybackUncertain)
    ));
    let pending = tokio::spawn(client.clone().create_playback_session(request));
    double.consumed.notified().await;
    let _ = client.clone().set_jellyfin_link(ID.into(), ID.into()).await;
    assert!(matches!(
        pending.await.unwrap(),
        Err(ClientError::PlaybackUncertain)
    ));
    assert_eq!(double.creates.lock().unwrap().len(), 9);
    task.abort();
}

#[tokio::test]
async fn create_unavailable_prerequisite_returns_typed_error_not_mutation_uncertainty() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let double = Double::default();
    let server = double.clone();
    let incoming = futures::stream::unfold(listener, |listener| async {
        Some((listener.accept().await.map(|(s, _)| s), listener))
    });
    let task = tokio::spawn(async move {
        tonic::transport::Server::builder()
            .add_service(w::playback_service_server::PlaybackServiceServer::new(
                server,
            ))
            .serve_with_incoming(incoming)
            .await
            .unwrap();
    });
    let client = Client::new(ClientConfig {
        endpoint,
        user_id: ID.into(),
        timeout_ms: 10,
    })
    .unwrap();
    let error = client
        .create_playback_session(CreatePlaybackSessionRequest {
            request_id: ID.into(),
            item_id: "authorization_unavailable".into(),
            client_capabilities: Some(PlaybackClientCapabilities {
                mp4: true,
                h264: true,
                aac: true,
                ..Default::default()
            }),
            start_policy: PlaybackStartPolicy::Resume,
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            ClientError::Playback {
                code: PlaybackErrorCode::PlaybackAuthorizationUnavailable
            }
        ),
        "{error:?}"
    );
    assert_eq!(double.creates.lock().unwrap().len(), 1);
    task.abort();
}
