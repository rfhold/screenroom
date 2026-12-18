use super::App;
use adw::prelude::*;
use gtk::{Widget, gdk::Key, glib::Propagation};
use std::rc::Rc;

pub fn select(key: Key) -> bool {
    matches!(
        key,
        Key::Return | Key::KP_Enter | Key::Select | Key::SelectButton
    )
}

pub fn back(key: Key, modifiers: gtk::gdk::ModifierType) -> bool {
    matches!(key, Key::Back | Key::Escape)
        || (key == Key::Left && modifiers.contains(gtk::gdk::ModifierType::ALT_MASK))
}

fn visit(widget: &Widget, callback: &mut impl FnMut(&Widget) -> bool) {
    if !widget.is_visible() || !widget.is_sensitive() || !callback(widget) {
        return;
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        visit(&current, callback);
        child = current.next_sibling();
    }
}

fn controls(root: &impl IsA<Widget>) -> Vec<Widget> {
    let mut result = vec![];
    visit(root.as_ref(), &mut |widget| {
        if widget.is::<gtk::Button>()
            || widget.is::<gtk::CheckButton>()
            || widget.is::<gtk::Entry>()
            || widget.is::<gtk::Scale>()
            || widget.is::<gtk::Expander>()
            || widget.is::<gtk::MenuButton>()
            || widget.is::<gtk::DropDown>()
        {
            result.push(widget.clone());
            return false;
        }
        !widget.is::<gtk::Scrollbar>() && !widget.is::<gtk::WindowControls>()
    });
    result
}

fn current(root: &impl IsA<Widget>, widgets: &[Widget]) -> Option<Widget> {
    let focus = root.root()?.focus()?;
    widgets
        .iter()
        .find(|w| **w == focus || focus.is_ancestor(*w))
        .cloned()
}

fn focus_without_scroll(widget: &Widget) -> Vec<gtk::Viewport> {
    let mut viewports = Vec::new();
    let mut parent = widget.parent();
    while let Some(ancestor) = parent {
        if let Some(viewport) = ancestor.downcast_ref::<gtk::Viewport>() {
            viewports.push((viewport.clone(), viewport.is_scroll_to_focus()));
            viewport.set_scroll_to_focus(false);
        }
        parent = ancestor.parent();
    }
    widget.grab_focus();
    viewports
        .into_iter()
        .map(|(viewport, enabled)| {
            viewport.set_scroll_to_focus(enabled);
            viewport
        })
        .collect()
}

fn reveal(widget: &Widget) {
    let viewports = focus_without_scroll(widget);
    if widget.width() > 0 && widget.height() > 0 {
        scroll_to(widget, viewports);
    }
}

fn scroll_to(widget: &Widget, viewports: Vec<gtk::Viewport>) {
    for viewport in viewports {
        if let Some(child) = viewport.child()
            && let Some(bounds) = widget.compute_bounds(&child)
        {
            for (adjustment, start, size) in [
                (
                    viewport.hadjustment(),
                    bounds.x() + child.margin_start() as f32,
                    bounds.width(),
                ),
                (
                    viewport.vadjustment(),
                    bounds.y() + child.margin_top() as f32,
                    bounds.height(),
                ),
            ] {
                if let Some(adj) = adjustment {
                    let start = f64::from(start);
                    let end = start + f64::from(size);
                    let offset = if start < adj.value() + 8. {
                        start - 8.
                    } else {
                        (end + 8. - adj.page_size()).max(adj.value())
                    };
                    adj.set_value(offset);
                }
            }
        }
    }
}

// New cards can accept focus before GTK allocates their position in a wrapping grid.
pub(super) fn focus_after_layout(widget: &Widget) {
    focus_without_scroll(widget);
    widget.add_tick_callback(move |widget, _| {
        if widget.has_focus() {
            if widget.width() <= 0 || widget.height() <= 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            reveal(widget);
        }
        gtk::glib::ControlFlow::Break
    });
}

// Use allocated positions so wrapping, zoom and independent shelf offsets all count.
pub fn move_focus(root: &impl IsA<Widget>, key: Key) -> bool {
    let widgets = controls(root);
    let Some(from) = current(root, &widgets) else {
        return false;
    };
    move_from(root, &widgets, &from, key)
}

fn move_from(root: &impl IsA<Widget>, widgets: &[Widget], from: &Widget, key: Key) -> bool {
    let Some(origin) = from.compute_bounds(root) else {
        return false;
    };
    let horizontal = matches!(key, Key::Left | Key::Right);
    let sign = if matches!(key, Key::Left | Key::Up) {
        -1.
    } else {
        1.
    };
    let next = widgets
        .iter()
        .filter_map(|widget| {
            let bounds = widget.compute_bounds(root)?;
            let dx = bounds.x() - origin.x();
            let dy = bounds.y() - origin.y();
            let (distance, offset) = if horizontal {
                if bounds.y().max(origin.y())
                    >= (bounds.y() + bounds.height()).min(origin.y() + origin.height())
                {
                    return None;
                }
                (dx * sign, dy.abs())
            } else {
                if bounds.y().max(origin.y())
                    < (bounds.y() + bounds.height()).min(origin.y() + origin.height())
                {
                    return None;
                }
                (dy * sign, dx.abs())
            };
            (distance > 1.).then_some(((distance as i32, offset as i32), widget))
        })
        .min_by_key(|(score, _)| *score);
    if let Some((_, target)) = next {
        reveal(target);
        return true;
    }
    false
}

impl App {
    pub(super) fn shelves(&self) -> Vec<gtk::ScrolledWindow> {
        let mut shelves = vec![];
        visit(self.page.upcast_ref(), &mut |widget| {
            if widget.has_css_class("shelf") {
                shelves.push(widget.clone().downcast().unwrap());
                return false;
            }
            !widget.is::<gtk::Button>()
        });
        shelves
    }

    pub(super) fn focus_name(&self) -> String {
        current(&self.page, &controls(&self.page))
            .or_else(|| current(&self.sidebar, &controls(&self.sidebar)))
            .map(|widget| widget.widget_name().to_string())
            .unwrap_or_default()
    }

    pub(super) fn restore_focus(&self, name: &str) {
        if let Some(widget) = controls(&self.sidebar)
            .into_iter()
            .chain(controls(&self.page))
            .find(|w| w.widget_name() == name)
        {
            reveal(&widget);
        } else {
            self.focus_content();
        }
    }

    pub(super) fn focus_content(&self) {
        let items = controls(&self.page);
        if let Some(widget) = items
            .iter()
            .find(|w| {
                w.has_css_class("preferred")
                    || w.is::<gtk::Entry>()
                    || w.has_css_class("poster-card")
            })
            .or_else(|| items.first())
        {
            if widget.has_css_class("poster-card") || widget.has_css_class("preferred") {
                focus_after_layout(widget);
            } else {
                widget.grab_focus();
            }
        }
    }

    pub(super) fn set_sidebar(self: &Rc<Self>, expanded: bool, name: &str) {
        self.state.borrow_mut().expanded = expanded;
        if !expanded && self.profile.borrow().changing() {
            self.reload();
        } else {
            self.render_sidebar();
        }
        if let Some(target) = controls(&self.sidebar)
            .iter()
            .find(|w| w.widget_name() == name)
        {
            focus_after_layout(target);
        }
    }

    pub(super) fn bind_navigation(self: &Rc<Self>, root: &gtk::Box) {
        for adjustment in [self.page.hadjustment(), self.page.vadjustment()] {
            let weak = root.downgrade();
            adjustment.connect_page_size_notify(move |_| {
                let Some(root) = weak.upgrade().filter(|root| root.has_css_class("remote")) else {
                    return;
                };
                root.add_tick_callback(|root, _| {
                    if let Some(focus) = root.root().and_then(|window| window.focus())
                        && focus.has_css_class("poster-card")
                    {
                        reveal(&focus);
                    }
                    gtk::glib::ControlFlow::Break
                });
            });
        }
        let pointer = gtk::GestureClick::new();
        pointer.set_propagation_phase(gtk::PropagationPhase::Capture);
        pointer.connect_pressed(|gesture, _, _, _| {
            if let Some(root) = gesture.widget() {
                root.remove_css_class("remote");
            }
        });
        root.add_controller(pointer);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        let return_target = gtk::glib::WeakRef::<Widget>::new();
        keys.connect_key_pressed(move |controller, key, _, modifiers| {
            let Some(app) = weak.upgrade() else {
                return Propagation::Proceed;
            };
            let Some(window) = app.page.root().and_downcast::<gtk::Window>() else {
                return Propagation::Proceed;
            };
            let focus = gtk::prelude::GtkWindowExt::focus(&window);
            if focus
                .as_ref()
                .is_some_and(|w| w.ancestor(gtk::WindowControls::static_type()).is_some())
            {
                return Propagation::Proceed;
            }
            if let Some(popover) = focus
                .as_ref()
                .and_then(|w| w.ancestor(gtk::Popover::static_type()))
                .and_downcast::<gtk::Popover>()
            {
                if back(key, modifiers) {
                    popover.popdown();
                    return Propagation::Stop;
                }
                return Propagation::Proceed;
            }
            let rail = focus.as_ref().is_some_and(|w| w.is_ancestor(&app.sidebar));
            if (back(key, modifiers)
                || select(key)
                || matches!(key, Key::Up | Key::Down | Key::Left | Key::Right | Key::Tab))
                && let Some(root) = controller.widget()
            {
                root.add_css_class("remote");
            }
            if back(key, modifiers) {
                if rail && app.state.borrow().expanded {
                    app.set_sidebar(false, "rail-toggle");
                } else if let Some(settings) = controls(&app.page)
                    .iter()
                    .find(|w| {
                        matches!(
                            w.widget_name().as_str(),
                            "search-options" | "catalog-details"
                        )
                    })
                    .and_then(|w| w.downcast_ref::<gtk::ToggleButton>())
                    .filter(|button| button.is_active())
                {
                    settings.set_active(false);
                    reveal(settings.upcast_ref());
                } else {
                    app.back();
                }
                return Propagation::Stop;
            }
            if modifiers.intersects(
                gtk::gdk::ModifierType::CONTROL_MASK
                    | gtk::gdk::ModifierType::ALT_MASK
                    | gtk::gdk::ModifierType::SHIFT_MASK,
            ) || !(select(key) || matches!(key, Key::Up | Key::Down | Key::Left | Key::Right))
            {
                return Propagation::Proceed;
            }
            window.set_focus_visible(true);
            let region = if rail { &app.sidebar } else { &app.page };
            let widgets = controls(region);
            let Some(widget) = current(region, &widgets) else {
                app.focus_content();
                return Propagation::Stop;
            };
            if select(key) {
                if widget.is::<gtk::Entry>() {
                    if let Some(first) = widgets.iter().find(|w| w.has_css_class("poster-card")) {
                        reveal(first);
                        return Propagation::Stop;
                    }
                    return Propagation::Proceed;
                }
                if let Some(menu) = widget.downcast_ref::<gtk::MenuButton>() {
                    menu.popup();
                } else if let Some(button) = widget.downcast_ref::<gtk::Button>() {
                    button.emit_clicked();
                } else if !widget.activate() {
                    return Propagation::Proceed;
                }
                return Propagation::Stop;
            }
            if let Some(entry) = widget.downcast_ref::<gtk::Entry>() {
                if matches!(key, Key::Left | Key::Right)
                    && (entry.selection_bounds().is_some()
                        || (key == Key::Left && entry.position() > 0)
                        || (key == Key::Right && entry.position() < i32::from(entry.text_length())))
                {
                    return Propagation::Proceed;
                }
            }
            if rail && key == Key::Right {
                if let Some(target) = return_target
                    .upgrade()
                    .filter(|widget| widget.is_mapped() && widget.is_sensitive())
                {
                    reveal(&target);
                } else {
                    app.focus_content();
                }
            } else if !move_from(region, &widgets, &widget, key) {
                if key == Key::Left && !rail {
                    return_target.set(Some(&widget));
                    if let Some(active) = controls(&app.sidebar)
                        .iter()
                        .find(|w| w.has_css_class("selected"))
                    {
                        reveal(active);
                    }
                } else if matches!(key, Key::Up | Key::Down) {
                    let adj = region.vadjustment();
                    let sign = if key == Key::Up { -1. } else { 1. };
                    adj.set_value(adj.value() + sign * adj.page_size() * 0.7);
                }
            }
            Propagation::Stop
        });
        root.add_controller(keys);
    }
}
