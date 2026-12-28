use super::*;

impl App {
    pub(crate) fn toast(&self, text: &str) {
        if let Some(overlay) = self.toasts.upgrade() {
            overlay.add_toast(adw::Toast::builder().title(text).timeout(3).build());
        }
    }

    pub(crate) fn confirm(
        self: &Rc<Self>,
        title: &str,
        context: &str,
        submit: impl Fn(&Rc<Self>) + 'static,
    ) {
        let form = column(10);
        form.append(&label(context, "row-heading"));
        self.dialog(title, "Confirm", &form, move |app| {
            submit(app);
            Ok(())
        });
    }

    pub(super) fn dialog(
        self: &Rc<Self>,
        title: &str,
        action: &str,
        form: &gtk::Box,
        submit: impl Fn(&Rc<Self>) -> Result<(), &'static str> + 'static,
    ) {
        let Some(parent) = self.page.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let focus = gtk::prelude::GtkWindowExt::focus(&parent).map(|w| w.downgrade());
        let body = column(16);
        body.set_margin_start(20);
        body.set_margin_end(20);
        body.set_margin_top(20);
        body.set_margin_bottom(20);
        body.append(form);
        let error = label("", "warning");
        error.set_visible(false);
        body.append(&error);
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        actions.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label("Cancel");
        let accept = gtk::Button::with_label(action);
        accept.add_css_class(if action == "Confirm" || action == "Stop" {
            "destructive-action"
        } else {
            "suggested-action"
        });
        actions.append(&cancel);
        actions.append(&accept);
        body.append(&actions);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(500)
            .child(&body)
            .build();
        let dialog = gtk::Window::builder()
            .transient_for(&parent)
            .modal(true)
            .destroy_with_parent(true)
            .title(title)
            .default_width(420)
            .child(&scroll)
            .build();
        self.modal.set(Some(&dialog));
        let tab = self.settings_tab.clone();
        dialog.connect_hide(move |_| {
            if !focus
                .as_ref()
                .and_then(|w| w.upgrade())
                .is_some_and(|widget| widget.is_mapped() && widget.grab_focus())
                && let Some(tab) = tab.upgrade().filter(|w| w.is_mapped())
            {
                tab.grab_focus();
            }
        });
        let weak = dialog.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
        });
        let weak = Rc::downgrade(self);
        accept.connect_clicked(move |_| {
            let Some(app) = weak.upgrade() else { return };
            let Some(dialog) = app.modal.upgrade() else {
                return;
            };
            match submit(&app) {
                Ok(()) => dialog.close(),
                Err(message) => {
                    error.set_text(message);
                    error.set_visible(true);
                }
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(|controller, key, _, mods| {
            use gtk::{gdk::Key, glib::Propagation};
            let Some(dialog) = controller.widget().and_downcast::<gtk::Window>() else {
                return Propagation::Proceed;
            };
            let focus = gtk::prelude::GtkWindowExt::focus(&dialog);
            if navigation::back(key, mods) {
                dialog.close();
            } else if matches!(key, Key::Up | Key::Down) {
                dialog.child_focus(if key == Key::Up {
                    gtk::DirectionType::TabBackward
                } else {
                    gtk::DirectionType::TabForward
                });
            } else if navigation::select(key)
                && let Some(button) = focus.and_downcast::<gtk::Button>()
            {
                button.emit_clicked();
            } else {
                return Propagation::Proceed;
            }
            Propagation::Stop
        });
        dialog.add_controller(keys);
        dialog.present();
        if !form.child_focus(gtk::DirectionType::TabForward) {
            cancel.grab_focus();
        }
    }
}
