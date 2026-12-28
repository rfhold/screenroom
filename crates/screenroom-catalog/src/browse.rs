use crate::{Catalog, mapping, page, read_pair, status};
use screenroom_backend::{
    Uuid,
    catalog::{CreditCursor, Recent, Scope},
};
use screenroom_proto::catalog::v1::*;
use tonic::{Request, Response, Status};

const RECENT_TITLES: u32 = 24;
const RECENT_ROWS: [(Recent, &str, &str); 4] = [
    (
        Recent::ReleasedMovies,
        "released-movies",
        "Recently released movies",
    ),
    (Recent::AddedMovies, "added-movies", "Recently added movies"),
    (
        Recent::ReleasedShows,
        "released-shows",
        "Recently released TV",
    ),
    (Recent::AddedShows, "added-shows", "Recently added TV"),
];

#[tonic::async_trait]
impl browse_service_server::BrowseService for Catalog {
    async fn get_home(
        &self,
        request: Request<GetHomeRequest>,
    ) -> Result<Response<GetHomeResponse>, Status> {
        let user = crate::progress::selected_user(request.metadata())?;
        let deadline = crate::progress::Deadline::from_metadata(request.metadata())?;
        let r = request.into_inner();
        let scope = page::scope(&r.source_id, &r.library_id)?;
        // Both branches can hydrate two reads at once. Only progress is optional.
        let (mut rows, progress) = read_pair(
            self.can_overlap(4),
            self.home_rows(&scope, user.as_deref()),
            async { Ok(self.continue_watching(user.clone(), &scope, deadline).await) },
        )
        .await?;
        let (progress, read_error) = match progress {
            Ok(items) => (items, None),
            Err(_) => (
                vec![],
                Some(HomeRowReadError {
                    code: "progress_unavailable".into(),
                    message: "Continue watching is temporarily unavailable".into(),
                }),
            ),
        };
        rows.insert(
            0,
            HomeRow {
                id: "continue-watching".into(),
                title: "Continue watching".into(),
                items: progress,
                read_error,
            },
        );
        Ok(Response::new(GetHomeResponse { rows }))
    }
    async fn list_libraries(
        &self,
        request: Request<ListLibrariesRequest>,
    ) -> Result<Response<ListLibrariesResponse>, Status> {
        let r = request.into_inner();
        let scope = page::scope(&r.source_id, "")?;
        let binding = page::binding("libraries", "", &scope);
        let (size, after) = page::decode::<String>(r.page.as_ref(), &binding)?;
        let mut rows = self
            .catalog
            .library_page(&scope, after.as_deref(), size + 1)
            .await
            .map_err(status)?;
        let more = rows.len() > size as usize;
        rows.truncate(size as usize);
        let next_page_token = if more {
            page::encode(
                &binding,
                &rows
                    .last()
                    .ok_or_else(|| Status::internal("pagination"))?
                    .public_id,
            )?
        } else {
            String::new()
        };
        Ok(Response::new(ListLibrariesResponse {
            libraries: rows
                .into_iter()
                .map(|r| Library {
                    id: r.public_id,
                    title: r.title,
                })
                .collect(),
            next_page_token,
        }))
    }
    async fn list_library_items(
        &self,
        request: Request<ListLibraryItemsRequest>,
    ) -> Result<Response<ListLibraryItemsResponse>, Status> {
        let user = crate::progress::selected_user(request.metadata())?;
        let r = request.into_inner();
        let scope = page::scope(&r.source_id, &r.library_id)?;
        let binding = page::binding("items", "", &scope);
        let (size, after) = page::decode::<String>(r.page.as_ref(), &binding)?;
        let mut rows = self
            .catalog
            .list_top_level(&scope, after.as_deref(), size + 1)
            .await
            .map_err(status)?;
        let more = rows.len() > size as usize;
        rows.truncate(size as usize);
        let next_page_token = if more {
            page::encode(
                &binding,
                &rows
                    .last()
                    .ok_or_else(|| Status::internal("pagination"))?
                    .public_id,
            )?
        } else {
            String::new()
        };
        Ok(Response::new(ListLibraryItemsResponse {
            items: self.hydrate_items(&scope, rows, user.as_deref()).await?,
            next_page_token,
        }))
    }
}

#[tonic::async_trait]
impl catalog_service_server::CatalogService for Catalog {
    async fn get_catalog_info(
        &self,
        _: Request<GetCatalogInfoRequest>,
    ) -> Result<Response<GetCatalogInfoResponse>, Status> {
        let sources = self.catalog.sources().await.map_err(status)?;
        let mut notices = Vec::new();
        let mut seen = std::collections::BTreeMap::new();
        for source in sources
            .into_iter()
            .filter(|source| source.state == "enabled")
        {
            let Some(value) = source.configuration.get("notices") else {
                continue;
            };
            let values = value.as_array().ok_or_else(invalid_notice)?;
            for value in values {
                if !value.is_object() {
                    return Err(invalid_notice());
                }
                let field = |key: &str| -> Result<String, Status> {
                    match value.get(key) {
                        None => Ok(String::new()),
                        Some(value) => value.as_str().map(str::to_owned).ok_or_else(invalid_notice),
                    }
                };
                let notice = CatalogNotice {
                    id: field("id")?,
                    section: field("section")?,
                    title: field("title")?,
                    text: field("text")?,
                    link_label: field("link_label")?,
                    link_url: field("link_url")?,
                };
                if notice.id.trim().is_empty() || notice.id.chars().any(char::is_control) {
                    return Err(invalid_notice());
                }
                if let Some(existing) = seen.get(&notice.id) {
                    if existing != &notice {
                        return Err(Status::failed_precondition(
                            "conflicting catalog notice configuration",
                        ));
                    }
                    continue;
                }
                if notices.len() == 32 {
                    return Err(Status::failed_precondition("catalog notice limit exceeded"));
                }
                seen.insert(notice.id.clone(), notice.clone());
                notices.push(notice);
            }
        }
        let branding = self
            .media
            .branding(&screenroom_backend::catalog::Scope::default(), 8)
            .await
            .map_err(status)?
            .into_iter()
            .map(|row| mapping::artwork(row, &self.origin))
            .collect();
        let retrieved_at = self
            .catalog
            .metadata_snapshot(&screenroom_backend::catalog::Scope::default())
            .await
            .map_err(status)?
            .map(|date| {
                date.to_rfc3339_opts(screenroom_backend::chrono::SecondsFormat::AutoSi, true)
            })
            .unwrap_or_default();
        Ok(Response::new(GetCatalogInfoResponse {
            info: Some(CatalogInfo {
                notices,
                retrieved_at,
                branding,
            }),
        }))
    }
    async fn get_item(
        &self,
        request: Request<GetItemRequest>,
    ) -> Result<Response<GetItemResponse>, Status> {
        let user = crate::progress::selected_user(request.metadata())?;
        let r = request.into_inner();
        let scope = page::request_scope(r.scope)?;
        let row = self
            .catalog
            .get(&scope, &r.id)
            .await
            .map_err(status)?
            .ok_or_else(|| Status::not_found("item"))?;
        Ok(Response::new(GetItemResponse {
            item: self
                .hydrate_items(&scope, vec![row], user.as_deref())
                .await?
                .pop(),
        }))
    }
    async fn list_children(
        &self,
        request: Request<ListChildrenRequest>,
    ) -> Result<Response<ListChildrenResponse>, Status> {
        let user = crate::progress::selected_user(request.metadata())?;
        let r = request.into_inner();
        let scope = page::request_scope(r.scope)?;
        let binding = page::binding("children", &r.parent_id, &scope);
        let mut parent_scope = scope.clone();
        parent_scope.kinds.clear();
        let (size, after) = page::decode::<String>(r.page.as_ref(), &binding)?;
        let (parent, mut rows) = read_pair(
            self.can_overlap(2),
            self.catalog.get(&parent_scope, &r.parent_id),
            self.catalog
                .children(&scope, &r.parent_id, after.as_deref(), size + 1),
        )
        .await
        .map_err(status)?;
        let season_parent = parent
            .filter(|parent| parent.kind == "season")
            .map(|parent| parent.item_id);
        let more = rows.len() > size as usize;
        rows.truncate(size as usize);
        let next_page_token = if more {
            page::encode(
                &binding,
                &rows
                    .last()
                    .ok_or_else(|| Status::internal("pagination"))?
                    .public_id,
            )?
        } else {
            String::new()
        };
        Ok(Response::new(ListChildrenResponse {
            items: self
                .hydrate_items_in_season(&scope, rows, season_parent, user.as_deref())
                .await?,
            next_page_token,
        }))
    }
    async fn list_credits(
        &self,
        request: Request<ListCreditsRequest>,
    ) -> Result<Response<ListCreditsResponse>, Status> {
        let r = request.into_inner();
        let scope = page::request_scope(r.scope)?;
        let binding = page::binding("credits", &r.item_id, &scope);
        let (size, after) = page::decode::<CreditCursor>(r.page.as_ref(), &binding)?;
        let mut rows = self
            .catalog
            .credits(&scope, &r.item_id, after.as_ref(), size + 1)
            .await
            .map_err(status)?;
        let more = rows.len() > size as usize;
        rows.truncate(size as usize);
        let next_page_token = if more {
            page::encode(
                &binding,
                &rows
                    .last()
                    .ok_or_else(|| Status::internal("pagination"))?
                    .cursor(),
            )?
        } else {
            String::new()
        };
        Ok(Response::new(ListCreditsResponse {
            credits: self.hydrate_credits(&scope, rows).await?,
            next_page_token,
        }))
    }
    async fn search_people(
        &self,
        request: Request<SearchPeopleRequest>,
    ) -> Result<Response<SearchPeopleResponse>, Status> {
        let r = request.into_inner();
        let scope = page::request_scope(r.scope)?;
        let query = screenroom_backend::embedding::preprocess(&r.query);
        let binding = crate::search::compact_binding(&query, &scope, &["people".into()])?;
        let (size, after) = page::decode(r.page.as_ref(), &binding)?;
        let mut rows = self
            .catalog
            .search_people(&scope, &query, after.as_ref(), size + 1)
            .await
            .map_err(status)?;
        let next_page_token = if rows.len() > size as usize {
            rows.truncate(size as usize);
            let last = rows.last().ok_or_else(|| Status::internal("pagination"))?;
            page::encode(&binding, &(&last.name, last.person_id))?
        } else {
            String::new()
        };
        Ok(Response::new(SearchPeopleResponse {
            credits: self.hydrate_credits(&scope, rows).await?,
            next_page_token,
        }))
    }
    async fn list_person_titles(
        &self,
        request: Request<ListPersonTitlesRequest>,
    ) -> Result<Response<ListPersonTitlesResponse>, Status> {
        let user = crate::progress::selected_user(request.metadata())?;
        let r = request.into_inner();
        let scope = page::request_scope(r.scope)?;
        let person =
            Uuid::parse_str(&r.person_id).map_err(|_| Status::invalid_argument("person id"))?;
        let query = screenroom_backend::embedding::preprocess(&r.query);
        let binding = crate::search::compact_binding(
            &query,
            &scope,
            &["person_titles".into(), person.to_string()],
        )?;
        let (size, after) = page::decode(r.page.as_ref(), &binding)?;
        let mut rows = self
            .catalog
            .person_titles(&scope, person, &query, after.as_ref(), size + 1)
            .await
            .map_err(status)?;
        let next_page_token = if rows.len() > size as usize {
            rows.truncate(size as usize);
            let (day, last) = rows.last().ok_or_else(|| Status::internal("pagination"))?;
            page::encode(&binding, &(day, &last.public_id))?
        } else {
            String::new()
        };
        Ok(Response::new(ListPersonTitlesResponse {
            items: self
                .hydrate_items(
                    &scope,
                    rows.into_iter().map(|(_, item)| item).collect(),
                    user.as_deref(),
                )
                .await?,
            next_page_token,
        }))
    }
    async fn list_artwork(
        &self,
        request: Request<ListArtworkRequest>,
    ) -> Result<Response<ListArtworkResponse>, Status> {
        let r = request.into_inner();
        let scope = page::request_scope(r.scope)?;
        let binding = page::binding("artwork", "", &scope);
        let (size, after) = page::decode::<Uuid>(r.page.as_ref(), &binding)?;
        let mut rows = self
            .media
            .list(&scope, after, size + 1)
            .await
            .map_err(status)?;
        let more = rows.len() > size as usize;
        rows.truncate(size as usize);
        let next_page_token = if more {
            page::encode(
                &binding,
                &rows
                    .last()
                    .ok_or_else(|| Status::internal("pagination"))?
                    .id,
            )?
        } else {
            String::new()
        };
        Ok(Response::new(ListArtworkResponse {
            artwork: rows
                .into_iter()
                .map(|r| mapping::artwork(r, &self.origin))
                .collect(),
            next_page_token,
        }))
    }
}

fn invalid_notice() -> Status {
    Status::failed_precondition("invalid catalog notice configuration")
}

impl Catalog {
    async fn home_rows(&self, scope: &Scope, user: Option<&str>) -> Result<Vec<HomeRow>, Status> {
        let [movies, added_movies, shows, added_shows] =
            RECENT_ROWS.map(|(recent, ..)| self.catalog.recent(scope, recent, RECENT_TITLES));
        let ((mut titles, movies, added_movies), (shows, added_shows)) = read_pair(
            self.can_overlap(2),
            async {
                Ok((
                    self.catalog.list(scope, None, 50).await?,
                    movies.await?,
                    added_movies.await?,
                ))
            },
            async { Ok((shows.await?, added_shows.await?)) },
        )
        .await
        .map_err(status)?;
        let catalog_titles = titles.len();
        let counts = [movies, added_movies, shows, added_shows].map(|rows| {
            let count = rows.len();
            titles.extend(rows);
            count
        });
        // Read together, so five rows cost one look at posters and watched state.
        let mut items = self.hydrate_items(scope, titles, user).await?.into_iter();
        let catalog = items.by_ref().take(catalog_titles).collect();
        let mut rows: Vec<_> = RECENT_ROWS
            .into_iter()
            .zip(counts)
            .map(|((_, id, title), count)| HomeRow {
                id: id.into(),
                title: title.into(),
                items: items.by_ref().take(count).collect(),
                read_error: None,
            })
            .filter(|row| !row.items.is_empty())
            .collect();
        rows.push(HomeRow {
            id: "catalog".into(),
            title: "Catalog".into(),
            items: catalog,
            read_error: None,
        });
        Ok(rows)
    }

    async fn hydrate_credits(
        &self,
        scope: &screenroom_backend::catalog::Scope,
        rows: Vec<screenroom_backend::catalog::Credit>,
    ) -> Result<Vec<Credit>, Status> {
        let people: Vec<_> = rows.iter().map(|row| row.person_id).collect();
        let artwork = if people.is_empty() {
            std::collections::BTreeMap::new()
        } else {
            self.media
                .person_artwork(scope, &people)
                .await
                .map_err(status)?
        };
        Ok(rows
            .into_iter()
            .map(|r| Credit {
                id: r.person_id.to_string(),
                name: r.name,
                role: r.role,
                department: r.department,
                artwork: artwork
                    .get(&r.person_id)
                    .cloned()
                    .map(|row| mapping::artwork(row, &self.origin)),
            })
            .collect())
    }
}
