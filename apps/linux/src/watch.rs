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

fn confirmation(count: u32, bulk: bool) -> String {
    let targets = match (bulk, count) {
        (false, _) => "this title".to_string(),
        (true, 1) => "1 episode".to_string(),
        _ => format!("{count} episodes"),
    };
    format!("Change watched status for {targets}? This may reset playback progress.")
}

fn outcome(updated: u32, failed: u32) -> String {
    if failed == 0 {
        format!("{updated} updated.")
    } else {
        format!("{updated} updated, {failed} failed. Check the list before trying again.")
    }
}

fn show_result(button: &gtk::Button, message: &str, failed: bool) {
    let icon = dots::Icon::new(if failed { "error" } else { "success" }, 24);
    button.set_child(Some(&icon));
    button.set_tooltip_text(Some(message));
    button.update_property(&[gtk::accessible::Property::Description(message)]);
    button.announce(message, gtk::AccessibleAnnouncementPriority::Medium);
    let weak = button.downgrade();
    gtk::glib::timeout_add_seconds_local_once(if failed { 6 } else { 2 }, move || {
        if let Some(button) = weak
            .upgrade()
            .filter(|button| button.child().as_ref() == Some(icon.upcast_ref()))
        {
            let name = button.widget_name();
            button.set_child(Some(&dots::Icon::new(
                if name == "action-Mark unwatched" {
                    "eye-off"
                } else {
                    "eye"
                },
                24,
            )));
            button.set_tooltip_text(Some(name.trim_start_matches("action-")));
        }
    });
}

impl App {
    pub(super) fn watch_actions(self: &Rc<Self>, item: &catalog::Item) -> gtk::Button {
        let bulk = matches!(item.kind, Kind::Series | Kind::Season);
        let direction = item.watched.filter(|_| !bulk).map(|value| !value);
        let name = match direction {
            Some(true) => "Mark watched",
            Some(false) => "Mark unwatched",
            None => "Change watched status",
        };
        let id = item.id.clone();
        let title = item.title.clone();
        let button = gtk::Button::new();
        button.set_widget_name(&format!("action-{name}"));
        button.add_css_class("watch-action");
        button.set_child(Some(&dots::Icon::new(
            if direction == Some(false) {
                "eye-off"
            } else {
                "eye"
            },
            24,
        )));
        button.set_tooltip_text(Some(name));
        accessible_label(&button, name);
        button.update_property(&[gtk::accessible::Property::Description(&item.title)]);
        if self
            .watch_feedback
            .borrow()
            .as_ref()
            .is_some_and(|(target, _, _)| target == &id)
        {
            let (_, message, failed) = self.watch_feedback.take().unwrap();
            button.connect_map(move |button| {
                show_result(button, &message, failed);
            });
        }
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |button| {
            let Some(app) = weak.upgrade() else {
                return;
            };
            if app.watch_task.borrow().busy() {
                return;
            }
            let Some(window) = app.page.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let (id, title, button) = (id.clone(), title.clone(), button.clone());
            let generation = app.generation.get();
            let scope = app.scope();
            let client = app.client.clone();
            let weak = Rc::downgrade(&app);
            let spinner = gtk::Spinner::new();
            spinner.start();
            button.set_child(Some(&spinner));
            button.set_tooltip_text(Some("Checking watched status…"));
            let plan_id = id.clone();
            let plan_scope = scope.clone();
            let task =
                runtime().spawn(async move { client?.watch_plan(plan_id, plan_scope).await });
            let plan_task = task.id();
            app.watch_task
                .replace(WatchTask::Planning(task.abort_handle()));
            gtk::glib::MainContext::default().spawn_local(async move {
                let result = task.await;
                let Some(app) = weak
                    .upgrade()
                    .filter(|a| a.generation.is_current(generation))
                else {
                    return;
                };
                if !app.watch_task.borrow().current(plan_task) {
                    return;
                }
                let Ok(Ok(plan)) = result else {
                    app.watch_task.take();
                    show_result(
                        &button,
                        "Couldn’t check watched status. Check your profile and try again.",
                        true,
                    );
                    return;
                };
                if plan.count == 0 || (!bulk && plan.count != 1) || plan.token.is_empty() {
                    app.watch_task.take();
                    show_result(&button, "No matching title to update.", true);
                    return;
                }
                if !button.is_mapped() || app.scope() != scope {
                    app.watch_task.take();
                    return;
                }
                let watched = if let Some(watched) = direction {
                    watched
                } else {
                    let dialog = gtk::AlertDialog::builder()
                        .modal(true)
                        .message(&title)
                        .detail(confirmation(plan.count, bulk))
                        .buttons(["Cancel", "Mark watched", "Mark unwatched"])
                        .cancel_button(0)
                        .default_button(0)
                        .build();
                    let response = dialog.choose_future(Some(&window)).await;
                    if !app.generation.is_current(generation)
                        || !app.watch_task.borrow().current(plan_task)
                    {
                        return;
                    }
                    match response {
                        Ok(1) => true,
                        Ok(2) => false,
                        _ => {
                            app.watch_task.take();
                            button.set_child(Some(&dots::Icon::new("eye", 24)));
                            button.set_tooltip_text(Some(name));
                            return;
                        }
                    }
                };
                if !button.is_mapped() || app.scope() != scope {
                    app.watch_task.take();
                    return;
                }
                button.set_tooltip_text(Some("Updating watched status…"));
                app.personal_reads.borrow_mut().cancel();
                app.home_dirty.set(true);
                for entry in app.history.borrow_mut().iter_mut() {
                    entry.dirty = true;
                }
                let client = app.client.clone();
                let target = id.clone();
                let task = runtime().spawn(async move {
                    client?
                        .set_watched(target, scope, watched, plan.token)
                        .await
                });
                let write_task = task.id();
                app.watch_task
                    .replace(WatchTask::Dispatched(task.abort_handle()));
                let result = task.await;
                if !app.generation.is_current(generation)
                    || !app.watch_task.borrow().current(write_task)
                {
                    return;
                }
                app.watch_task.take();
                let (message, failed) = match result {
                    Ok(Ok(result))
                        if result.updated.saturating_add(result.failed) == plan.count =>
                    {
                        (outcome(result.updated, result.failed), result.failed != 0)
                    }
                    _ => (
                        "Couldn’t confirm the update. Check watched status before retrying.".into(),
                        true,
                    ),
                };
                show_result(&button, &message, failed);
                if failed && button.is_mapped() {
                    gtk::AlertDialog::builder()
                        .message(&title)
                        .detail(&message)
                        .build()
                        .show(Some(&window));
                }
                if bulk {
                    app.reload();
                } else {
                    app.refresh_personal(id.clone());
                }
                app.watch_feedback.replace(Some((id, message, failed)));
            });
        });
        button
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
fn bulk_changes_name_the_exact_count_and_partial_outcome() {
    assert!(confirmation(1, true).contains("1 episode?"));
    assert!(confirmation(151, true).contains("151 episodes?"));
    assert!(confirmation(151, false).contains("reset"));
    assert!(outcome(147, 4).contains("147 updated, 4 failed"));
}
