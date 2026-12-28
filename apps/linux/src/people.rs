use super::{App, SHELF_EDGE, accessible_label, column, label, poster};
use adw::prelude::*;
use screenroom_client_core::Credit;
use std::rc::Rc;

fn portrait(person: &Credit, side: i32) -> gtk::Overlay {
    let initials = person
        .name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect::<String>();
    let fallback = gtk::Label::new(Some(&initials));
    fallback.add_css_class("initials");
    fallback.set_size_request(side, side);
    let wrapper = gtk::Overlay::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Center)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["portrait"])
        .child(&fallback)
        .build();
    if let Some(art) = &person.artwork {
        let image = poster::picture(&art.url, &art.label, side, side);
        image.set_halign(gtk::Align::Fill);
        image.set_valign(gtk::Align::Fill);
        wrapper.add_overlay(&image);
    }
    wrapper
}

impl App {
    pub fn person_chip(self: &Rc<Self>, person: &Credit) -> gtk::Button {
        let title = format!("Remove {} filter", person.name);
        let chip = self.button(&title, |app| {
            app.state.borrow_mut().person = None;
            app.state.borrow_mut().mode = crate::state::SearchMode::All;
            app.reset_search();
        });
        chip.add_css_class("person-chip");
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        content.append(&portrait(person, 32));
        let name = label(&person.name, "action-label");
        name.set_max_width_chars(22);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        content.append(&name);
        content.append(&gtk::Label::new(Some("×")));
        chip.set_child(Some(&content));
        accessible_label(&chip, &title);
        chip
    }

    pub fn people_row<'a>(
        self: &Rc<Self>,
        heading: &str,
        people: impl Iterator<Item = &'a Credit>,
    ) -> Option<gtk::Box> {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 18);
        for (index, person) in people.enumerate() {
            let card = column(6);
            card.set_width_request(poster::sized(146));
            card.set_valign(gtk::Align::Start);
            card.append(&portrait(person, poster::sized(104)));
            for (copy, class) in [(&person.name, "card-title"), (&person.role, "muted")] {
                if !copy.is_empty() {
                    let text = label(copy, class);
                    text.set_max_width_chars(16);
                    card.append(&text);
                }
            }
            let still = person
                .artwork
                .as_ref()
                .is_some_and(|art| art.kind == "character still");
            if still {
                card.append(&label("Character still", "card-meta"));
            }
            let selected = person.clone();
            let button = self.button(&person.name, move |app| {
                app.remember();
                let mut state = app.state.borrow_mut();
                let library = state.library.clone();
                state.fresh_search(library);
                state.person = Some(selected.clone());
                drop(state);
                app.reset_search();
            });
            button.add_css_class("person");
            button.set_widget_name(&format!("person-{heading}-{}-{index}", person.id));
            button.set_child(Some(&card));
            let title = [
                person.name.as_str(),
                person.role.as_str(),
                if still { "Character still" } else { "" },
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
            accessible_label(&button, &format!("Show titles with {title}"));
            row.append(&button);
        }
        row.first_child()?;
        row.set_margin_start(SHELF_EDGE);
        row.set_margin_end(SHELF_EDGE);
        row.set_margin_top(4);
        row.set_margin_bottom(6);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&row)
            .build();
        scroll.set_widget_name(&format!("people-{heading}"));
        scroll.add_css_class("shelf");
        accessible_label(&scroll, heading);
        self.watch_viewport(&scroll.hadjustment());
        let section = column(6);
        section.append(&self.shelf_heading(heading, &scroll));
        section.append(&scroll);
        Some(section)
    }
    pub(super) fn shelf_heading(
        self: &Rc<Self>,
        heading: &str,
        scroll: &gtk::ScrolledWindow,
    ) -> gtk::Box {
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title = label(heading, "row-heading");
        title.set_hexpand(true);
        title.set_margin_start(SHELF_EDGE);
        bar.append(&title);
        for (glyph, action, direction) in [("‹", "Previous", -1.), ("›", "More", 1.)] {
            let adjust = scroll.hadjustment();
            let step = self.button(glyph, move |_| {
                adjust.set_value(adjust.value() + direction * adjust.page_size() * 0.8);
            });
            step.set_widget_name(&format!("row-{action}-{heading}"));
            step.add_css_class("row-step");
            accessible_label(&step, &format!("{action} {heading}"));
            let weak = step.downgrade();
            let update = move |a: &gtk::Adjustment| {
                if let Some(step) = weak.upgrade() {
                    let limit = a.upper() - a.page_size();
                    step.set_visible(limit > a.lower() + 1.);
                    step.set_sensitive(if direction < 0. {
                        a.value() > a.lower() + 1.
                    } else {
                        a.value() < limit - 1.
                    });
                }
            };
            update(&scroll.hadjustment());
            scroll.hadjustment().connect_changed(update.clone());
            scroll.hadjustment().connect_value_changed(update);
            bar.append(&step);
        }
        bar
    }
}
