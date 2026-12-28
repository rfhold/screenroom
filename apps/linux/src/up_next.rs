use super::*;
use gtk::glib;

type Lookup = tokio::task::JoinHandle<Result<Option<core::Item>, core::ClientError>>;

#[derive(Clone, Copy, Default, PartialEq)]
enum Phase {
    #[default]
    Playing,
    Waiting,
    Countdown,
    Dismissed,
}

impl Phase {
    fn accepts(self, active: bool, expected: Self) -> bool {
        self == expected && active
    }
}

pub(super) struct Next {
    phase: Cell<Phase>,
    lookup: RefCell<Option<Lookup>>,
    abort: tokio::task::AbortHandle,
    play: Box<dyn Fn(core::Item)>,
    panel: gtk::Box,
}

impl Next {
    pub fn new(
        client: Arc<core::Client>,
        id: String,
        scope: core::SourceLibraryScope,
        play: Box<dyn Fn(core::Item)>,
    ) -> Self {
        // Playback reports invalidate their client's pending reads.

        let lookup = crate::backend::runtime().spawn(crate::backend::operation(async move {
            client.next_episode(id, scope).await
        }));
        let panel = crate::home::column(18);
        panel.set_valign(gtk::Align::Center);
        panel.set_halign(gtk::Align::Center);
        panel.add_css_class("screenroom");
        Self {
            phase: Cell::default(),
            abort: lookup.abort_handle(),
            lookup: RefCell::new(Some(lookup)),
            play,
            panel,
        }
    }

    pub fn cancel(&self) {
        self.phase.set(Phase::Dismissed);
        self.abort.abort();
    }

    pub fn wait(&self, player: &Player) {
        self.phase.set(Phase::Waiting);
        player.header.set_visible(false);
        player.footer.set_visible(false);
        player.feedback.set_visible(false);
        player.notes.set_visible(false);
        player.stage.set_child(Some(&self.panel));
        self.panel
            .append(&dots::Activity::status("Finishing playback…"));
        let back = gtk::Button::with_label("Back to season");
        back.set_action_name(Some("episode.cancel"));
        self.panel.append(&back);
        back.grab_focus();
    }

    pub fn stopped(&self, player: &Rc<Player>, message: &'static str) {
        if self.phase.get() != Phase::Waiting {
            return;
        }
        let Some(task) = self.lookup.take() else {
            return;
        };
        let weak = Rc::downgrade(player);
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(player) = weak.upgrade() else { return };
            if !player.next_active(Phase::Waiting) {
                player.leave();
                return;
            }
            match result {
                Ok(Ok(Some(item))) => player.countdown(item, message),
                Ok(Ok(None)) => player.leave(),
                _ => {
                    (player.on_close)(&format!(
                        "{message} Couldn’t load the next episode. Open it from the season list."
                    ));
                    player.leave();
                }
            }
        });
    }
}

impl Player {
    pub(super) fn bind_next(self: &Rc<Self>) {
        let group = gtk::gio::SimpleActionGroup::new();
        let cancel = gtk::gio::SimpleAction::new("cancel", None);
        let weak = Rc::downgrade(self);
        cancel.connect_activate(move |_, _| {
            if let Some(player) = weak.upgrade() {
                player.close("player_exit");
            }
        });
        group.add_action(&cancel);
        self.stage.insert_action_group("episode", Some(&group));
    }

    fn next_active(&self, expected: Phase) -> bool {
        let active = self.stage.is_mapped()
            && self
                .window
                .upgrade()
                .is_some_and(|window| window.is_active());
        self.next
            .as_ref()
            .is_some_and(|next| next.phase.get().accepts(active, expected))
    }

    fn countdown(self: &Rc<Self>, item: core::Item, message: &str) {
        let next = self.next.as_ref().unwrap();
        next.phase.set(Phase::Countdown);
        let panel = &next.panel;
        crate::home::clear(panel);
        panel.append(&crate::home::label("Next episode", "row-heading"));
        let title = crate::home::label(&item.title, "heading");
        title.set_max_width_chars(40);
        panel.append(&title);
        panel.append(&crate::home::label(&item.subtitle, "muted"));
        let remaining = crate::home::label("Playing in 10 seconds", "row-heading");
        panel.append(&remaining);
        let play = gtk::Button::with_label("Play now");
        play.add_css_class("primary");
        let weak = Rc::downgrade(self);
        play.connect_clicked(move |_| {
            if let Some(player) = weak.upgrade()
                && player.next_active(Phase::Countdown)
            {
                player.leave();
                (player.next.as_ref().unwrap().play)(item.clone());
            }
        });
        panel.append(&play);
        let back = gtk::Button::with_label("Back to season");
        back.set_action_name(Some("episode.cancel"));
        panel.append(&back);
        panel.append(&crate::home::label(message, "muted"));
        play.grab_focus();
        let weak = Rc::downgrade(self);
        let start = Instant::now();
        glib::timeout_add_local(Duration::from_secs(1), move || {
            let Some(player) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !player.next_active(Phase::Countdown) {
                player.leave();
                return glib::ControlFlow::Break;
            }
            let seconds = 10_u64.saturating_sub(start.elapsed().as_secs());
            if seconds == 0 {
                play.emit_clicked();
                return glib::ControlFlow::Break;
            }
            remaining.set_text(&format!("Playing in {seconds} seconds"));
            glib::ControlFlow::Continue
        });
    }
}

#[test]
fn dismissal_and_background_reject_late_lookups_and_autoplay() {
    for expected in [Phase::Waiting, Phase::Countdown] {
        assert!(expected.accepts(true, expected));
        assert!(!expected.accepts(false, expected));
        assert!(!Phase::Dismissed.accepts(true, expected));
    }
    assert!(!Phase::Waiting.accepts(true, Phase::Countdown));
}
