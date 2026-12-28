mod devices;
mod household;
mod profiles;
pub mod progress;
pub mod repository;
mod signin;
mod watch_actions;
pub mod watched;

use repository::{Repository, uuid};
use screenroom_backend::access::{self, Principal};
use screenroom_observability::telemetry::rpc_layer;
use screenroom_proto::user::{internal::v1 as internal, v1::*};
use tonic::{Request, Response, Status};

impl UserService {
    async fn principal<T>(&self, request: &Request<T>) -> Result<Principal, Status> {
        access::authorize(
            self.repository.pool(),
            &request.metadata().clone().into_headers(),
        )
        .await
    }

    async fn personal<T>(
        &self,
        mut request: Request<T>,
        profiles: bool,
    ) -> Result<Request<T>, Status> {
        let mut headers = request.metadata().clone().into_headers();
        let actor = access::bind(self.repository.pool(), &mut headers).await?;
        if profiles && !actor.admin {
            return Err(Status::permission_denied(
                "Ask a server administrator to manage profiles",
            ));
        }
        *request.metadata_mut() = tonic::metadata::MetadataMap::from_headers(headers);
        request.extensions_mut().insert(actor);
        Ok(request)
    }
}

#[tonic::async_trait]
impl account_service_server::AccountService for UserService {
    async fn sign_in(
        &self,
        request: Request<SignInRequest>,
    ) -> Result<Response<SignInResponse>, Status> {
        let actor = if request.metadata().contains_key("authorization") {
            Some(self.principal(&request).await?)
        } else {
            None
        };
        let action = request
            .into_inner()
            .action
            .ok_or_else(|| Status::invalid_argument("Missing action"))?;
        let result = signin::sign_in(self.repository.pool(), actor.as_ref(), action).await?;
        Ok(Response::new(SignInResponse {
            result: Some(result),
        }))
    }

    async fn manage(
        &self,
        request: Request<ManageRequest>,
    ) -> Result<Response<ManageResponse>, Status> {
        let actor = self.principal(&request).await?;
        let action = request
            .into_inner()
            .action
            .ok_or_else(|| Status::invalid_argument("Missing action"))?;
        let action = if action.operation == "profile" {
            if !actor.admin {
                return Err(Status::permission_denied("Administrator required"));
            }
            let target = uuid(&action.target)?;
            let mode = access::mode().map_err(|_| access::required())?;
            let valid: bool = screenroom_backend::sqlx::query_scalar(
                "SELECT EXISTS(SELECT FROM identity.accounts a JOIN identity.users u ON u.id=a.user_id
                 WHERE a.user_id=$1 AND a.mode=$2 AND u.state='enabled')"
            ).bind(target).bind(mode).fetch_one(self.repository.pool()).await
                .map_err(|_| Status::unavailable("Account storage unavailable"))?;
            if !valid {
                return Err(Status::not_found("Account unavailable"));
            }
            let mut metadata = tonic::metadata::MetadataMap::new();
            metadata.insert(
                screenroom_proto::LOCAL_USER_ID_METADATA_KEY,
                target.to_string().parse().unwrap(),
            );
            if action.profile_id.is_empty() {
                let mut req = Request::new(ClearJellyfinLinkRequest {
                    source_id: action.value,
                });
                *req.metadata_mut() = metadata;
                req.extensions_mut().insert(actor);
                profiles::deadline(self.unlink(req)).await?;
            } else {
                let mut req = Request::new(SetJellyfinLinkRequest {
                    source_id: action.value,
                    jellyfin_user_id: action.profile_id,
                });
                *req.metadata_mut() = metadata;
                req.extensions_mut().insert(actor);
                profiles::deadline(self.select_profile(req)).await?;
            }
            AccountAction {
                operation: "view".into(),
                ..Default::default()
            }
        } else {
            action
        };
        let result = household::manage(self.repository.pool(), &actor, action).await?;
        Ok(Response::new(ManageResponse {
            result: Some(result),
        }))
    }

    async fn connect(
        &self,
        request: Request<ConnectRequest>,
    ) -> Result<Response<ConnectResponse>, Status> {
        let actor = self.principal(&request).await?;
        let action = request
            .into_inner()
            .action
            .ok_or_else(|| Status::invalid_argument("Missing action"))?;
        let result = devices::connect(self.repository.pool(), &actor, action).await?;
        Ok(Response::new(ConnectResponse {
            result: Some(result),
        }))
    }
}

#[derive(Clone)]
pub struct UserService {
    pub repository: Repository,
    pub connections: screenroom_backend::connections::ConnectionRepository,
}

pub fn local_selector<T>(request: &Request<T>) -> Result<screenroom_backend::Uuid, Status> {
    let mut values = request
        .metadata()
        .get_all(screenroom_proto::LOCAL_USER_ID_METADATA_KEY)
        .iter();
    let value = values
        .next()
        .ok_or_else(|| Status::invalid_argument("local user selector required"))?;
    if values.next().is_some() {
        return Err(Status::invalid_argument("duplicate local user selector"));
    }
    uuid(
        value
            .to_str()
            .map_err(|_| Status::invalid_argument("invalid local user selector"))?,
    )
}

#[tonic::async_trait]
impl user_service_server::UserService for UserService {
    async fn watch_plan(
        &self,
        request: Request<WatchPlanRequest>,
    ) -> Result<Response<WatchPlanResponse>, Status> {
        let request = self.personal(request, false).await?;
        let user = local_selector(&request)?;
        let body = request.into_inner();
        let selection = watch_actions::selection(user, body.id, body.scope)?;
        let plan =
            screenroom_backend::watched::WatchedRepository::new(self.repository.pool().clone())
                .watch_plan(&selection)
                .await
                .map_err(watch_actions::status)?;
        Ok(Response::new(WatchPlanResponse {
            count: plan.count(),
            token: plan.token,
        }))
    }

    async fn set_watched(
        &self,
        request: Request<SetWatchedRequest>,
    ) -> Result<Response<SetWatchedResponse>, Status> {
        let request = self.personal(request, false).await?;
        let actor = request
            .extensions()
            .get::<Principal>()
            .copied()
            .ok_or_else(access::required)?;
        let user = local_selector(&request)?;
        let body = request.into_inner();
        let selection = watch_actions::selection(user, body.id, body.scope)?;
        let (updated, failed) =
            screenroom_backend::watched::WatchedRepository::new(self.repository.pool().clone())
                .set_watched(
                    &self.connections,
                    &selection,
                    &body.token,
                    body.watched,
                    actor,
                )
                .await
                .map_err(watch_actions::status)?;
        Ok(Response::new(SetWatchedResponse { updated, failed }))
    }
    async fn list_jellyfin_sources(
        &self,
        request: Request<ListJellyfinSourcesRequest>,
    ) -> Result<Response<ListJellyfinSourcesResponse>, Status> {
        let request = self.personal(request, false).await?;
        self.sources(request).await.map(Response::new)
    }
    async fn list_jellyfin_profiles(
        &self,
        request: Request<ListJellyfinProfilesRequest>,
    ) -> Result<Response<ListJellyfinProfilesResponse>, Status> {
        let request = self.personal(request, true).await?;
        profiles::deadline(self.profiles(request))
            .await
            .map(Response::new)
    }
    async fn get_jellyfin_link(
        &self,
        request: Request<GetJellyfinLinkRequest>,
    ) -> Result<Response<GetJellyfinLinkResponse>, Status> {
        let request = self.personal(request, false).await?;
        self.read_link(request).await.map(Response::new)
    }
    async fn set_jellyfin_link(
        &self,
        request: Request<SetJellyfinLinkRequest>,
    ) -> Result<Response<SetJellyfinLinkResponse>, Status> {
        let request = self.personal(request, true).await?;
        profiles::deadline(self.select_profile(request))
            .await
            .map(Response::new)
    }
    async fn clear_jellyfin_link(
        &self,
        request: Request<ClearJellyfinLinkRequest>,
    ) -> Result<Response<ClearJellyfinLinkResponse>, Status> {
        let request = self.personal(request, true).await?;
        self.unlink(request).await.map(Response::new)
    }
    async fn get_current_user(
        &self,
        request: Request<GetCurrentUserRequest>,
    ) -> Result<Response<GetCurrentUserResponse>, Status> {
        let id = self.principal(&request).await?.user_id;
        let user = self.repository.user(id).await?;
        Ok(Response::new(GetCurrentUserResponse {
            user: Some(User {
                id: user.id.to_string(),
                display_name: user.display_name,
            }),
        }))
    }
}

#[tonic::async_trait]
impl internal::playback_state_service_server::PlaybackStateService for UserService {
    async fn get_continue_watching(
        &self,
        request: Request<internal::GetContinueWatchingRequest>,
    ) -> Result<Response<internal::GetContinueWatchingResponse>, Status> {
        Ok(Response::new(self.progress(request.into_inner()).await?))
    }
}

pub async fn serve(
    service: UserService,
    listener: tokio::net::TcpListener,
    shutdown: impl Future<Output = ()> + Send + 'static,
    origins: Vec<tonic::codegen::http::HeaderValue>,
) -> Result<(), tonic::transport::Error> {
    use tonic::codegen::http::{HeaderName, Method};
    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([Method::POST])
        .allow_headers(
            [
                "content-type",
                "authorization",
                "x-grpc-web",
                "x-user-agent",
                "grpc-timeout",
                "traceparent",
                "tracestate",
                screenroom_proto::LOCAL_USER_ID_METADATA_KEY,
            ]
            .map(HeaderName::from_static),
        )
        .expose_headers(["grpc-status", "grpc-message"].map(HeaderName::from_static));
    tonic::transport::Server::builder()
        .accept_http1(true)
        .timeout(std::time::Duration::from_secs(10))
        .layer(cors)
        .layer(tonic_web::GrpcWebLayer::new())
        .layer(screenroom_observability::telemetry::RpcStatusLayer)
        .layer(rpc_layer())
        .add_service(
            account_service_server::AccountServiceServer::new(service.clone())
                .max_decoding_message_size(64 * 1024),
        )
        .add_service(user_service_server::UserServiceServer::new(service))
        .serve_with_incoming_shutdown(
            tokio_stream::wrappers::TcpListenerStream::new(listener),
            shutdown,
        )
        .await
}

pub async fn serve_private(
    service: UserService,
    listener: tokio::net::TcpListener,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), tonic::transport::Error> {
    tonic::transport::Server::builder()
        .timeout(std::time::Duration::from_secs(10))
        .layer(screenroom_observability::telemetry::RpcStatusLayer)
        .layer(rpc_layer())
        .add_service(
            internal::playback_state_service_server::PlaybackStateServiceServer::new(service),
        )
        .serve_with_incoming_shutdown(
            tokio_stream::wrappers::TcpListenerStream::new(listener),
            shutdown,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_is_one_uuid_not_authentication() {
        let mut request = Request::new(());
        assert!(local_selector(&request).is_err());
        request.metadata_mut().insert(
            screenroom_proto::LOCAL_USER_ID_METADATA_KEY,
            "bad".parse().unwrap(),
        );
        assert!(local_selector(&request).is_err());
        request.metadata_mut().insert(
            screenroom_proto::LOCAL_USER_ID_METADATA_KEY,
            "00000000-0000-0000-0000-000000000001".parse().unwrap(),
        );
        assert!(local_selector(&request).is_ok());
        request.metadata_mut().append(
            screenroom_proto::LOCAL_USER_ID_METADATA_KEY,
            "00000000-0000-0000-0000-000000000002".parse().unwrap(),
        );
        assert!(local_selector(&request).is_err());
    }
}
