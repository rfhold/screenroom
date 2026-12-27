use super::*;
use crate::backend::runtime;
use tokio::task::{AbortHandle, Id};

#[derive(Default)]
pub(super) enum WatchTask {
    #[default]
    Idle,
    Planning(AbortHandle),
    Dispatched(AbortHandle),
}

impl WatchTask {
    pub(super) fn busy(&self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub(super) fn dispatched(&self) -> bool {
        matches!(self, Self::Dispatched(_))
    }

    fn current(&self, id: Id) -> bool {
        matches!(self, Self::Planning(task) | Self::Dispatched(task) if task.id() == id)
    }

    pub(super) fn cancel_plan(&mut self) {
        if matches!(self, Self::Planning(_)) {
            self.cancel();
        }
    }

    pub(super) fn cancel(&mut self) {
        if let Self::Planning(task) | Self::Dispatched(task) = std::mem::take(self) {
            task.abort();
        }
    }
}

fn confirmation(count: u32, watched: bool) -> String {
    let episodes = if count == 1 { "episode" } else { "episodes" };
    let status = if watched { "watched" } else { "unwatched" };
    format!("Mark {count} {episodes} as {status} in Jellyfin? This may reset playback progress.")
}

fn outcome(updated: u32, failed: u32) -> String {
    if failed == 0 {
        format!("Synced to Jellyfin: {updated} updated.")
    } else {
        format!("Jellyfin: {updated} updated, {failed} failed. Check the list before trying again.")
    }
}

impl App {
    pub(super) fn watch_actions(self: &Rc<Self>, item: &catalog::Item) -> gtk::Box {
        let section = column(6);
        let actions = flow();
        let bulk = matches!(item.kind, Kind::Series | Kind::Season);
        let hint = label("Sync to Jellyfin · Playback progress may reset.", "muted");
        for watched in [true, false] {
            if !bulk && item.watched == Some(watched) {
                continue;
            }
            let name = if watched {
                "Mark watched"
            } else {
                "Mark unwatched"
            };
            let id = item.id.clone();
            let title = item.title.clone();
            let status = hint.clone();
            let button = self.button(name, move |app| {
                if app.watch_task.borrow().busy() {
                    return;
                }
                let Some(window) = app.page.root().and_downcast::<gtk::Window>() else {
                    return;
                };
                let (id, title, status) = (id.clone(), title.clone(), status.clone());
                let generation = app.generation.get();
                let scope = app.scope();
                let client = app.client.clone();
                let weak = Rc::downgrade(app);
                status.set_text("Checking Jellyfin…");
                let plan_id = id.clone();
                let plan_scope = scope.clone();
                let task = runtime().spawn(async move { client?.watch_plan(plan_id, plan_scope).await });
                let plan_task = task.id();
                app.watch_task.replace(WatchTask::Planning(task.abort_handle()));
                gtk::glib::MainContext::default().spawn_local(async move {
                    let result = task.await;
                    let Some(app) = weak.upgrade().filter(|a| a.generation.is_current(generation)) else {
                        return;
                    };
                    if !app.watch_task.borrow().current(plan_task) {
                        return;
                    }
                    let Ok(Ok(plan)) = result else {
                        app.watch_task.take();
                        status.set_text("Couldn’t check watched status. Check your Jellyfin profile and server, then try again.");
                        return;
                    };
                    if plan.count == 0 || (!bulk && plan.count != 1) || plan.token.is_empty() {
                        app.watch_task.take();
                        status.set_text("No matching title to update.");
                        return;
                    }
                    if bulk {
                        let dialog = gtk::AlertDialog::builder()
                            .modal(true)
                            .message(&title)
                            .detail(confirmation(plan.count, watched))
                            .buttons(["Cancel", "Sync to Jellyfin"])
                            .cancel_button(0)
                            .default_button(0)
                            .build();
                        let response = dialog.choose_future(Some(&window)).await;
                        if !app.generation.is_current(generation) || !app.watch_task.borrow().current(plan_task) {
                            return;
                        }
                        if !matches!(response, Ok(1)) {
                            app.watch_task.take();
                            status.set_text("Sync cancelled.");
                            return;
                        }
                    }
                    if !status.is_mapped() || app.scope() != scope {
                        app.watch_task.take();
                        return;
                    }
                    status.set_text("Syncing to Jellyfin…");
                    app.playback_notice.set_text("Syncing to Jellyfin…");
                    app.personal_reads.borrow_mut().cancel();
                    app.home_dirty.set(true);
                    for entry in app.history.borrow_mut().iter_mut() {
                        entry.dirty = true;
                    }
                    let client = app.client.clone();
                    let task = runtime().spawn(async move {
                        client?.set_watched(id, scope, watched, plan.token).await
                    });
                    let write_task = task.id();
                    app.watch_task.replace(WatchTask::Dispatched(task.abort_handle()));
                    let result = task.await;
                    if !app.generation.is_current(generation) || !app.watch_task.borrow().current(write_task) {
                        return;
                    }
                    app.watch_task.take();
                    let (message, failed) = match result {
                        Ok(Ok(result)) => (outcome(result.updated, result.failed), result.failed != 0),
                        _ => ("Couldn’t confirm the Jellyfin update. Check watched status before retrying.".into(), true),
                    };
                    app.playback_notice.set_text(&message);
                    app.page.announce(&message, gtk::AccessibleAnnouncementPriority::Medium);
                    if failed {
                        gtk::AlertDialog::builder()
                            .message(&title)
                            .detail(&message)
                            .build()
                            .show(Some(&window));
                    }
                    app.reload();
                });
            });
            button.update_property(&[gtk::accessible::Property::Description(&item.title)]);
            actions.insert(&button, -1);
        }
        section.append(&actions);
        section.append(&hint);
        section
    }
}

#[tokio::test]
async fn switching_siblings_cancels_only_plans_and_keeps_playback_blocked_until_write_returns() {
    let plan = tokio::spawn(std::future::pending::<()>());
    let mut state = WatchTask::Planning(plan.abort_handle());
    let old = plan.id();
    state.cancel_plan();
    assert!(plan.await.unwrap_err().is_cancelled());
    assert!(!state.busy());
    let (finish, pending) = tokio::sync::oneshot::channel();
    let write = tokio::spawn(pending);
    let id = write.id();
    state = WatchTask::Dispatched(write.abort_handle());
    for _ in 0..3 {
        state.cancel_plan();
        assert!(state.busy() && state.current(id));
        assert!(!state.current(old));
    }
    finish.send((18, 2)).unwrap();
    assert_eq!(write.await.unwrap().unwrap(), (18, 2));
    assert!(state.current(id));
    let _ = std::mem::take(&mut state);
    assert!(!state.busy());
}

#[test]
fn bulk_changes_name_the_exact_count_direction_and_partial_outcome() {
    assert!(confirmation(1, true).contains("1 episode as watched"));
    assert!(confirmation(151, false).contains("151 episodes as unwatched"));
    assert!(confirmation(151, false).contains("reset"));
    assert!(outcome(147, 4).contains("147 updated, 4 failed"));
}
