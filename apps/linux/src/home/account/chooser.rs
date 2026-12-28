use super::*;

impl Login {
    pub(super) fn start(&self) {
        match servers::launch() {
            Ok(Some(server)) => self.connect(server, true),
            Ok(None) => self.server_page(None),
            Err(message) => {
                let body = screen(self, "Server unavailable");
                body.append(&label(message, "warning"));
                let retry = gtk::Button::with_label("Retry");
                let weak = self.weak();
                retry.connect_clicked(move |_| {
                    if let Some(host) = weak() {
                        host.start();
                    }
                });
                body.append(&retry);
            }
        }
    }

    fn connect(&self, server: Server, launch: bool) {
        if !cfg!(debug_assertions) && self.measurement.borrow().is_none() {
            screenroom_client_core::initialize_client_telemetry(
                "linux".into(),
                option_env!("SCREENROOM_TELEMETRY_ENVIRONMENT")
                    .unwrap_or("production")
                    .into(),
            );
        }
        let mut host = self.clone();
        host.server = Some(server);
        remember::restore(&host, launch);
    }

    pub(super) fn server_action(&self, body: &gtk::Box) {
        let Some(server) = &self.server else { return };
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let name = label(&server.origin, "muted");
        name.set_hexpand(true);
        row.append(&name);
        if !server.pinned {
            let button = gtk::Button::with_label("Servers");
            let host = self.weak();
            button.connect_clicked(move |button| {
                let Some(host) = host() else { return };
                let Some(parent) = button.root().and_downcast::<gtk::Window>() else {
                    return;
                };
                let container = column(0);
                let dialog = gtk::Window::builder()
                    .modal(true)
                    .transient_for(&parent)
                    .destroy_with_parent(true)
                    .default_width(490)
                    .default_height(460)
                    .title("Screenroom servers")
                    .child(&container)
                    .build();
                dialog.add_css_class("server-dialog");
                let button = button.downgrade();
                dialog.connect_hide(move |_| {
                    if let Some(button) = button.upgrade().filter(|w| w.is_mapped()) {
                        button.grab_focus();
                    }
                });
                let body = screen(&container, "Servers");
                host.server_form(&body, Some(&dialog));
                let close = gtk::Button::with_label("Cancel");
                let weak = dialog.downgrade();
                close.connect_clicked(move |_| {
                    if let Some(dialog) = weak.upgrade() {
                        dialog.close();
                    }
                });
                body.append(&close);
                let keys = gtk::EventControllerKey::new();
                keys.connect_key_pressed(|controller, key, _, mods| {
                    if navigation::back(key, mods)
                        && let Some(dialog) = controller.widget().and_downcast::<gtk::Window>()
                    {
                        dialog.close();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
                dialog.add_controller(keys);
                dialog.present();
            });
            row.append(&button);
        }
        body.append(&row);
    }

    pub(super) fn server_page(&self, notice: Option<&str>) {
        self.generation.set(self.generation.get().wrapping_add(1));
        let body = screen(self, "Connect to Screenroom");
        if let Some(message) = notice {
            body.append(&label(message, "warning"));
        }
        self.server_form(&body, None);
    }

    fn server_form(&self, body: &gtk::Box, dialog: Option<&gtk::Window>) {
        let servers = match Servers::load() {
            Ok(list) => list,
            Err(message) => {
                body.append(&label(message, "warning"));
                return;
            }
        };
        let error = label("", "warning");
        error.set_visible(false);
        body.append(&error);
        let operation = |remove| {
            let host = self.weak();
            let popup = dialog.map(|d| d.downgrade());
            let error = error.clone();
            move |input: &str| {
                let Some(host) = host() else { return };
                match Servers::change(input, remove) {
                    Ok(choice) => {
                        if let Some(dialog) = popup.as_ref().and_then(|w| w.upgrade()) {
                            dialog.close();
                        }
                        if let Some(server) = choice {
                            host.connect(server, false);
                        } else {
                            host.server_page(None);
                        }
                    }
                    Err(message) => {
                        error.set_text(message);
                        error.set_visible(true);
                        error.announce(message, gtk::AccessibleAnnouncementPriority::High);
                    }
                }
            }
        };
        for address in servers.addresses {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let choose = gtk::Button::with_label(&address);
            choose.set_hexpand(true);
            if let Some(text) = choose.child().and_downcast::<gtk::Label>() {
                text.set_wrap(true);
                text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            }
            if servers.selected.as_ref() == Some(&address) {
                choose.add_css_class("selected");
                body.append(&label("Last selected", "muted"));
            }
            let select = operation(false);
            let target = address.clone();
            choose.connect_clicked(move |_| select(&target));
            row.append(&choose);
            let remove_label = format!("Remove {address}");
            let delete = operation(true);
            let confirm = column(8);
            let question = label(&format!("Remove {address} from this list?"), "muted");
            confirm.append(&question);
            let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let cancel = gtk::Button::with_label("Cancel");
            let accept = gtk::Button::with_label("Remove");
            accept.add_css_class("destructive-action");
            actions.append(&cancel);
            actions.append(&accept);
            confirm.append(&actions);
            let popup = gtk::Popover::builder().child(&confirm).build();
            let trigger = gtk::MenuButton::builder()
                .icon_name("user-trash-symbolic")
                .popover(&popup)
                .build();
            accessible_label(&trigger, &remove_label);
            trigger.set_tooltip_text(Some("Remove server"));
            let weak = popup.downgrade();
            accept.connect_clicked(move |_| {
                if let Some(popup) = weak.upgrade() {
                    popup.popdown();
                }
                delete(&address);
            });
            let weak = popup.downgrade();
            cancel.connect_clicked(move |_| {
                if let Some(popup) = weak.upgrade() {
                    popup.popdown();
                }
            });
            row.append(&trigger);
            body.append(&row);
        }
        let entry = field(body, "Server address", "");
        entry.set_placeholder_text(Some("Hostname or HTTPS address"));
        entry.set_input_purpose(gtk::InputPurpose::Url);
        entry.connect_map(|field| {
            field.grab_focus();
        });
        let connect = gtk::Button::with_label("Connect");
        connect.add_css_class("primary");
        let select = operation(false);
        let weak = entry.downgrade();
        connect.connect_clicked(move |_| {
            if let Some(entry) = weak.upgrade() {
                select(&entry.text());
            }
        });
        body.append(&connect);
        entry.connect_activate(move |_| connect.emit_clicked());
    }
}
