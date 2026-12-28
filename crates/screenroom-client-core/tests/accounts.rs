#![cfg(not(target_arch = "wasm32"))]

use screenroom_client_core::*;
use screenroom_proto::user::v1 as wire;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tonic::{Request, Response, Status};

const USER: &str = "00000000-0000-0000-0000-000000000001";

fn client(listener: &tokio::net::TcpListener) -> Arc<Client> {
    Client::new(ClientConfig {
        endpoint: format!("http://{}", listener.local_addr().unwrap()),
        user_id: String::new(),
        timeout_ms: 2000,
    })
    .unwrap()
}

#[derive(Default, Clone)]
struct Accounts(Arc<AtomicUsize>);

fn authenticated<T>(request: &Request<T>) -> bool {
    let meta = request.metadata();
    meta.get("authorization")
        .is_some_and(|v| v == "Bearer test-session")
        && meta.get("x-screenroom-user-id").is_some_and(|v| v == USER)
}

#[tonic::async_trait]
impl wire::account_service_server::AccountService for Accounts {
    async fn sign_in(
        &self,
        req: Request<wire::SignInRequest>,
    ) -> Result<Response<wire::SignInResponse>, Status> {
        assert!(req.metadata().get("authorization").is_none());
        assert_eq!(req.into_inner().action.unwrap().operation, "select");
        Ok(Response::new(wire::SignInResponse {
            result: Some(wire::SignInResult {
                user_id: USER.into(),
                token: "test-session".into(),
                ..Default::default()
            }),
        }))
    }

    async fn manage(
        &self,
        req: Request<wire::ManageRequest>,
    ) -> Result<Response<wire::ManageResponse>, Status> {
        if !authenticated(&req) {
            return Err(Status::unauthenticated("session required"));
        }
        assert_eq!(req.into_inner().action.unwrap().operation, "view");
        Ok(Response::new(wire::ManageResponse {
            result: Some(wire::AccountView {
                device_id: "device".into(),
                ..Default::default()
            }),
        }))
    }

    async fn connect(
        &self,
        req: Request<wire::ConnectRequest>,
    ) -> Result<Response<wire::ConnectResponse>, Status> {
        assert!(authenticated(&req));
        let action = req.into_inner().action.unwrap();
        self.0.fetch_add(1, Ordering::SeqCst);
        if action.operation == "stop" {
            return Err(Status::unavailable("unavailable"));
        }
        Ok(Response::new(wire::ConnectResponse {
            result: Some(wire::DeviceView {
                command: Some(action),
                ..Default::default()
            }),
        }))
    }
}

#[tokio::test]
async fn account_session_isolated_and_commands_never_coalesced_cached_or_retried() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = client(&listener);
    let incoming = futures::stream::unfold(listener, |listener| async {
        Some((listener.accept().await.map(|(stream, _)| stream), listener))
    });
    let accounts = Accounts::default();
    let server = tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(wire::account_service_server::AccountServiceServer::new(
                accounts.clone(),
            ))
            .serve_with_incoming(incoming),
    );
    let result = base
        .clone()
        .sign_in(SignInAction {
            operation: "select".into(),
            ..Default::default()
        })
        .await
        .unwrap();
    let session = base.with_session(result.user_id, result.token).unwrap();
    let view = AccountAction {
        operation: "view".into(),
        ..Default::default()
    };
    assert_eq!(
        session
            .clone()
            .manage(view.clone())
            .await
            .unwrap()
            .device_id,
        "device"
    );
    assert!(matches!(
        base.manage(view).await,
        Err(ClientError::Rpc { code: 16, .. })
    ));
    let pulse = DeviceAction {
        operation: "pulse".into(),
        position_ms: u32::MAX,
        ..Default::default()
    };
    let (a, b) = tokio::join!(
        session.clone().connect(pulse.clone()),
        session.clone().connect(pulse.clone())
    );
    assert_eq!(a.unwrap().command.unwrap().position_ms, u32::MAX);
    assert!(b.is_ok());
    session.clone().connect(pulse).await.unwrap();
    assert!(matches!(
        session
            .connect(DeviceAction {
                operation: "stop".into(),
                ..Default::default()
            })
            .await,
        Err(ClientError::Unavailable { .. })
    ));
    assert_eq!(accounts.0.load(Ordering::SeqCst), 4);
    server.abort();
}

#[tokio::test]
async fn session_rejects_invalid_headers_and_sends_bearer_only_to_configured_artwork_origin() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = client(&listener);
    for token in ["", "secret\r\nx: bad", "secret token"] {
        let err = base.with_session(USER.into(), token.into()).err().unwrap();
        assert!(!err.to_string().contains("secret"));
    }
    let session = base
        .with_session(USER.into(), "test-session".into())
        .unwrap();
    let path = format!("/artwork/{USER}/revisions/1/native");
    let url = format!("http://{}{path}", listener.local_addr().unwrap());
    assert!(matches!(
        session
            .clone()
            .load_artwork(format!("https://example.invalid{path}"))
            .await,
        Err(ClientError::InvalidArgument { .. })
    ));
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(stream);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut headers).await.unwrap(), 0);
        }
        assert!(headers.contains("\r\nauthorization: Bearer test-session\r\n"));
        reader
            .get_mut()
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 3\r\n\r\nabc",
            )
            .await
            .unwrap();
    });
    assert_eq!(session.load_artwork(url).await.unwrap(), b"abc");
    server.await.unwrap();
}
