use super::*;

#[tokio::test]
async fn overlapping_stops_refresh_independent_cards_and_reject_stale_reads() {
    let mut reads = PersonalReads::default();
    let old = tokio::spawn(std::future::pending::<()>());
    let first = tokio::spawn(std::future::pending::<()>());
    let second = tokio::spawn(std::future::pending::<()>());
    reads.track("e1".into(), old.abort_handle());
    reads.track("e2".into(), second.abort_handle());
    reads.track("e1".into(), first.abort_handle());
    assert!(!reads.finish("e1", old.id()));
    assert!(old.await.unwrap_err().is_cancelled());
    assert!(reads.finish("e2", second.id()));
    assert!(reads.finish("e1", first.id()));
    assert!(!reads.finish("e1", first.id()));
    reads.track("e1".into(), first.abort_handle());
    reads.track("e2".into(), second.abort_handle());
    reads.cancel();
    assert!(!reads.finish("e1", first.id()));
    assert!(first.await.unwrap_err().is_cancelled());
    assert!(second.await.unwrap_err().is_cancelled());
}

#[test]
fn search_origin_detail_does_not_restart_search_and_cancel_artwork() {
    let mut state = State {
        screen: Screen::Search,
        query: "Man of Steel".into(),
        ..Default::default()
    };
    assert!(should_resume_search(&state));

    // Resuming search cancels the detail's artwork load, needed for its new size.
    let item = catalog::map_item(
        screenroom_client_core::Item {
            id: "selected-item".into(),
            kind: "Movie".into(),
            ..Default::default()
        },
        vec![],
    );
    state.open(&item.id, std::slice::from_ref(&item));
    assert_eq!(state.detail.as_deref(), Some("selected-item"));
    assert!(!should_resume_search(&state));
    assert_eq!(state.query, "Man of Steel");

    state.detail = None;
    assert!(should_resume_search(&state));
}

#[test]
fn post_load_search_resume_requires_the_search_page_and_a_query() {
    let mut state = State::default();
    assert!(!should_resume_search(&state));
    state.query = "retained query".into();
    for screen in [Screen::Home, Screen::Browse] {
        state.screen = screen;
        assert!(!should_resume_search(&state));
    }
    state.screen = Screen::Search;
    assert!(should_resume_search(&state));
    state.query.clear();
    assert!(!should_resume_search(&state));
}
