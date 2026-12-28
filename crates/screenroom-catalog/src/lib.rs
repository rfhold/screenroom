mod browse;
mod mapping;
mod page;
mod progress;
mod search;
mod transport;

use screenroom_backend::{
    catalog::CatalogRepository, media::MediaRepository, search::SearchRepository, sqlx::PgPool,
    storage::ObjectStorage,
};
use tonic::Status;

#[derive(Clone)]
pub struct Catalog {
    access_pool: PgPool,
    pub(crate) catalog: CatalogRepository,
    pub(crate) media: MediaRepository,
    pub(crate) search: SearchRepository,
    pub(crate) watched: screenroom_backend::watched::WatchedRepository,
    pub(crate) storage: Option<ObjectStorage>,
    pub(crate) origin: String,
    pub(crate) user_uri: Option<String>,
    pub(crate) progress_channel: std::sync::Arc<std::sync::OnceLock<tonic::transport::Channel>>,
    pub(crate) embedding: Option<screenroom_backend::embedding::EmbeddingClient>,
}

impl Catalog {
    // Leave at least half the configured pool available for other requests.
    fn can_overlap(&self, reads: u32) -> bool {
        self.access_pool.options().get_max_connections() / 2 >= reads
    }

    pub fn new(
        pool: PgPool,
        origin: String,
        storage: Option<ObjectStorage>,
        user_uri: Option<String>,
    ) -> Result<Self, Status> {
        let uri = origin
            .parse::<tonic::codegen::http::Uri>()
            .map_err(|_| Status::invalid_argument("public origin"))?;
        if !matches!(uri.scheme_str(), Some("http" | "https"))
            || uri.authority().is_none_or(|a| {
                a.as_str().contains('@')
                    || a.host().is_empty()
                    || (a.as_str().contains(':')
                        && !a.as_str().ends_with(']')
                        && a.port_u16().is_none())
            })
            || uri.path_and_query().is_some_and(|p| p.as_str() != "/")
            || origin.contains('#')
        {
            return Err(Status::invalid_argument("public origin"));
        }
        Ok(Self {
            access_pool: pool.clone(),
            catalog: CatalogRepository::new(pool.clone()),
            media: MediaRepository::new(pool.clone()),
            search: SearchRepository::new(pool.clone()),
            watched: screenroom_backend::watched::WatchedRepository::new(pool),
            storage,
            origin: origin.trim_end_matches('/').into(),
            user_uri,
            progress_channel: Default::default(),
            embedding: None,
        })
    }
    pub fn with_embedding(
        mut self,
        client: screenroom_backend::embedding::EmbeddingClient,
    ) -> Self {
        self.embedding = Some(client);
        self
    }
}

async fn read_pair<A, B, E>(
    parallel: bool,
    first: impl Future<Output = Result<A, E>>,
    second: impl Future<Output = Result<B, E>>,
) -> Result<(A, B), E> {
    if parallel {
        tokio::try_join!(first, second)
    } else {
        Ok((first.await?, second.await?))
    }
}

pub(crate) fn status(error: screenroom_backend::Error) -> Status {
    use screenroom_backend::Error;
    match error {
        Error::Invalid(message) => Status::invalid_argument(message),
        Error::NotFound => Status::not_found("not found"),
        Error::SourceBusy { .. } => Status::failed_precondition("source has an active run"),
        Error::Stale => Status::failed_precondition("stale state"),
        Error::Incompatible(_) => Status::failed_precondition("incompatible upstream response"),
        Error::Database(_) | Error::Unavailable | Error::Connection(_) => {
            Status::unavailable("backend unavailable")
        }
    }
}

pub use transport::serve;

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn read_pairs_follow_pool_budget_and_keep_input_order() {
        for size in 1..=8 {
            let pool = screenroom_backend::sqlx::postgres::PgPoolOptions::new()
                .max_connections(size)
                .connect_lazy("postgres://localhost/unused")
                .unwrap();
            let service = Catalog::new(pool, "https://example.com".into(), None, None).unwrap();
            assert_eq!(service.can_overlap(4), size >= 8);
            let second_finished = std::cell::Cell::new(false);
            let pair = read_pair(
                service.can_overlap(2),
                async {
                    tokio::task::yield_now().await;
                    assert_eq!(second_finished.get(), size >= 4);
                    Ok::<_, ()>("first")
                },
                async {
                    second_finished.set(true);
                    Ok("second")
                },
            )
            .await
            .unwrap();
            assert_eq!(pair, ("first", "second"));
        }
    }

    #[tokio::test]
    async fn required_failure_drops_pending_sibling() {
        let (sender, mut receiver) = tokio::sync::oneshot::channel::<()>();
        let result = read_pair(
            true,
            async {
                tokio::task::yield_now().await;
                Err::<(), _>("catalog")
            },
            async move {
                let _sender = sender;
                std::future::pending::<Result<(), &str>>().await
            },
        )
        .await;
        assert_eq!(result, Err("catalog"));
        assert_eq!(
            receiver.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        );
    }

    #[tokio::test]
    async fn public_origin_is_explicit_and_has_no_path_or_credentials() {
        let pool = screenroom_backend::sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/unused")
            .unwrap();
        for origin in [
            "https://example.com",
            "http://127.0.0.1:50052/",
            "http://[::1]:50052",
        ] {
            assert!(Catalog::new(pool.clone(), origin.into(), None, None).is_ok());
        }
        for origin in [
            "ftp://example.com",
            "https://user:password@example.com",
            "https://example.com/path",
            "https://example.com?query",
            "https://example.com/#fragment",
            "http://localhost:invalid",
        ] {
            assert!(
                Catalog::new(pool.clone(), origin.into(), None, None).is_err(),
                "{origin}"
            );
        }
    }
}
