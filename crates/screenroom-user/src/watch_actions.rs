use crate::repository::bounded;
use screenroom_backend::{Error, Uuid, watched::actions::Selection};
use screenroom_proto::common::v1::SourceLibraryScope;
use tonic::Status;

pub(crate) fn selection(
    user: Uuid,
    id: String,
    scope: Option<SourceLibraryScope>,
) -> Result<Selection, Status> {
    let scope = scope.ok_or_else(|| Status::invalid_argument("scope required"))?;
    bounded(&id)?;
    for key in [&scope.source_id, &scope.library_id] {
        if !key.is_empty() {
            bounded(key)?;
        }
    }
    Ok(Selection {
        user,
        id,
        source: scope.source_id,
        library: scope.library_id,
    })
}

pub(crate) fn status(error: Error) -> Status {
    match error {
        Error::Invalid(reason) => Status::failed_precondition(reason),
        Error::Stale => Status::failed_precondition("watched selection stale or pending"),
        _ => Status::unavailable("watched provider unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watched_selection_requires_explicit_scope_and_valid_identifiers() {
        let user = Uuid::new_v4();
        assert!(selection(user, "episode".into(), None).is_err());
        assert!(selection(user, "".into(), Some(SourceLibraryScope::default())).is_err());
        let scope = SourceLibraryScope {
            source_id: "s".into(),
            library_id: "l".into(),
        };
        let value = selection(user, "episode".into(), Some(scope)).unwrap();
        assert_eq!(value.user, user);
        assert_eq!(value.source, "s");
        assert_eq!(value.library, "l");
    }
}
