use crate::catalog::{Item, Kind};
use adw::prelude::*;
use gtk::cairo;
use std::cell::RefCell;

#[path = "poster_progress.rs"]
mod progress;

thread_local! { static TEXTURES: RefCell<crate::cache::Cache<(String, i32, i32, bool), gtk::gdk::Texture>> = RefCell::new(crate::cache::Cache::new(crate::cache::TEXTURE_ENTRIES, crate::cache::TEXTURE_BYTES)); }
type TextureKey = (String, i32, i32, bool);
thread_local! { static LIVE_TEXTURES: RefCell<crate::cache::LiveIndex<TextureKey, gtk::glib::WeakRef<gtk::gdk::Texture>>> = RefCell::default(); }
type PendingPicture = (
    gtk::glib::WeakRef<gtk::Picture>,
    String,
    String,
    i32,
    i32,
    bool,
);
thread_local! { static PENDING: RefCell<Vec<PendingPicture>> = RefCell::default(); }
pub fn refresh_pending() {
    LIVE_TEXTURES.with(|textures| {
        textures
            .borrow_mut()
            .prune(|texture| texture.upgrade().is_some())
    });
    let pending = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for (weak, file, title, width, height, contain) in pending {
        if let Some(picture) = weak.upgrade() {
            if crate::assets::contains(&file) {
                let loaded = fitted_picture(&file, &title, width, height, contain);
                picture.set_paintable(loaded.paintable().as_ref());
                picture.set_content_fit(if contain {
                    gtk::ContentFit::Contain
                } else {
                    gtk::ContentFit::Cover
                });
                crate::home::accessible_label(&picture, &title);
            } else {
                PENDING.with(|p| {
                    p.borrow_mut()
                        .push((weak, file, title, width, height, contain))
                });
            }
        }
    }
}
pub fn nearby(page: &gtk::ScrolledWindow) -> Vec<String> {
    let width = page.width() as f32;
    let height = page.height() as f32;
    let mut visible = Vec::new();
    let mut upcoming = Vec::new();
    PENDING.with(|pending| {
        for (widget, url, ..) in pending.borrow().iter() {
            let Some(bounds) = widget
                .upgrade()
                .and_then(|picture| picture.compute_bounds(page))
            else {
                continue;
            };
            let dx = (bounds.x() - width).max(-bounds.x() - bounds.width());
            let dy = (bounds.y() - height).max(-bounds.y() - bounds.height());
            if dx < 0. && dy < 0. {
                visible.push(url.clone());
            } else if dx < 320. && dy < 420. {
                upcoming.push(url.clone());
            }
        }
    });
    visible.extend(upcoming);
    visible
}

pub fn picture(file: &str, title: &str, width: i32, height: i32) -> gtk::Picture {
    fitted_picture(file, title, width, height, false)
}
pub fn fitted_picture(
    file: &str,
    title: &str,
    width: i32,
    height: i32,
    contain: bool,
) -> gtk::Picture {
    let key = (file.to_owned(), width, height, contain);
    if let Some(texture) = TEXTURES.with(|c| c.borrow_mut().get(&key).cloned()) {
        return picture_for_texture(&texture, title, width, height, contain);
    }
    if let Some(texture) =
        LIVE_TEXTURES.with(|textures| textures.borrow().get(&key, gtk::glib::WeakRef::upgrade))
    {
        return picture_for_texture(&texture, title, width, height, contain);
    }
    let source = if let Some(pixels) = crate::assets::pixels(file) {
        gtk::gdk_pixbuf::Pixbuf::from_mut_slice(
            pixels.data,
            gtk::gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            pixels.width,
            pixels.height,
            pixels.width * 4,
        )
    } else {
        let picture = gtk::Picture::new();
        picture.set_size_request(width, height);
        picture.add_css_class("portrait-placeholder");
        crate::home::accessible_label(&picture, &format!("Image unavailable: {title}"));
        PENDING.with(|p| {
            p.borrow_mut().push((
                picture.downgrade(),
                file.into(),
                title.into(),
                width,
                height,
                contain,
            ))
        });
        return picture;
    };
    let scale = if contain {
        (width as f64 / source.width() as f64).min(height as f64 / source.height() as f64)
    } else {
        (width as f64 / source.width() as f64).max(height as f64 / source.height() as f64)
    };
    let scaled = source
        .scale_simple(
            (source.width() as f64 * scale).ceil() as i32,
            (source.height() as f64 * scale).ceil() as i32,
            gtk::gdk_pixbuf::InterpType::Bilinear,
        )
        .expect("scaled artwork");
    let pixels = if contain {
        scaled
    } else {
        scaled
            .new_subpixbuf(
                (scaled.width() - width) / 2,
                (scaled.height() - height) / 2,
                width,
                height,
            )
            .copy()
            .expect("cropped artwork")
    };
    let texture = gtk::gdk::Texture::for_pixbuf(&pixels);
    LIVE_TEXTURES.with(|textures| {
        textures
            .borrow_mut()
            .insert(key.clone(), texture.downgrade())
    });
    let bytes = (texture.width() as usize)
        .saturating_mul(texture.height() as usize)
        .saturating_mul(4);
    TEXTURES.with(|c| c.borrow_mut().insert(key, texture.clone(), bytes));
    picture_for_texture(&texture, title, width, height, contain)
}
fn picture_for_texture(
    texture: &gtk::gdk::Texture,
    title: &str,
    width: i32,
    height: i32,
    contain: bool,
) -> gtk::Picture {
    let picture = gtk::Picture::for_paintable(texture);
    picture.set_content_fit(if contain {
        gtk::ContentFit::Contain
    } else {
        gtk::ContentFit::Cover
    });
    picture.set_size_request(width, height);
    picture.set_can_shrink(true);
    picture.set_halign(gtk::Align::Start);
    picture.set_valign(gtk::Align::Start);
    picture.add_css_class("artwork");
    picture.set_overflow(gtk::Overflow::Hidden);
    crate::home::accessible_label(&picture, title);
    picture
}
pub fn view(item: &Item, width: i32, progress: Option<u8>, announce: bool) -> gtk::Widget {
    view_context(item, width, width * 3 / 2, progress, announce, None)
}

fn artwork(item: &Item) -> gtk::Overlay {
    let overlay = gtk::Overlay::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["artwork"])
        .build();
    let hash = item.id.encode_utf16().fold(0u32, |hash, c| {
        hash.wrapping_mul(31).wrapping_add(u32::from(c))
    });
    overlay.add_css_class(&format!("tint-{}", hash % 7));
    overlay
}

pub fn resume_card(item: &Item, progress: Option<u8>) -> gtk::Overlay {
    let overlay = artwork(item);
    overlay.set_vexpand(false);
    let column = crate::home::column(4);
    column.set_width_request(158);
    column.set_height_request(126);
    column.set_margin_top(18);
    column.set_margin_bottom(18);
    column.set_margin_start(16);
    column.set_margin_end(118);
    let episode = (item.kind == Kind::Episode)
        .then(|| crate::presentation::episode_labels(&item.meta, false));
    let title = episode
        .as_ref()
        .map(|labels| labels.primary.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(&item.title);
    let title = crate::home::label(title, "resume-title");
    title.set_halign(gtk::Align::Fill);
    title.set_max_width_chars(1);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.set_lines(2);
    column.append(&title);
    if let Some(episode) = episode {
        column.append(&crate::home::label(&episode.number, "resume-meta"));
    } else if item.year != 0 {
        column.append(&crate::home::label(&item.year.to_string(), "resume-meta"));
    }
    if let Some(value) = progress.or(item.progress) {
        let text = crate::home::label(&format!("{value}% complete"), "resume-meta");
        text.set_valign(gtk::Align::End);
        text.set_vexpand(true);
        column.append(&text);
        let bar = gtk::DrawingArea::builder()
            .content_height(5)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .margin_top(2)
            .build();
        bar.set_draw_func(move |_, cr, width, height| {
            cr.set_source_rgba(0., 0., 0., 0.56);
            let _ = cr.paint();
            cr.set_source_rgb(1., 121. / 255., 91. / 255.);
            cr.rectangle(
                0.,
                0.,
                f64::from(width) * f64::from(value) / 100.,
                f64::from(height),
            );
            let _ = cr.fill();
        });
        column.append(&bar);
    }
    overlay.set_child(Some(&column));
    if let Some(art) = &item.art {
        let cover = picture(crate::catalog::text(art, "file"), &item.title, 108, 162);
        cover.remove_css_class("portrait-placeholder");
        cover.remove_css_class("artwork");
        cover.set_halign(gtk::Align::End);
        cover.set_valign(gtk::Align::Fill);
        overlay.add_overlay(&cover);
    }
    watched(&overlay, item);
    overlay
}
pub fn view_context(
    item: &Item,
    width: i32,
    height: i32,
    progress: Option<u8>,
    announce: bool,
    heading: Option<String>,
) -> gtk::Widget {
    let overlay = artwork(item);
    let poster_title = if item.kind == Kind::Episode {
        format!("{}, {}", heading.clone().unwrap_or_else(|| crate::presentation::episode_labels(&item.meta, false).heading()), item.title)
    } else {
        item.title.clone()
    };
    let art = &item.art;
    let frame = gtk::DrawingArea::builder()
        .content_width(width)
        .content_height(height)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    overlay.set_child(Some(&frame));
    let fallback = gtk::Label::builder()
        .label(
            heading
                .as_deref()
                .filter(|name| !name.is_empty())
                .unwrap_or(&item.title),
        )
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .lines(if height < width { 3 } else { 5 })
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .justify(gtk::Justification::Center)
        .valign(gtk::Align::Center)
        .margin_start(14)
        .margin_end(14)
        .css_classes(["poster-type"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .can_target(false)
        .build();
    overlay.add_overlay(&fallback);
    if let Some(art) = art {
        let title = if item.kind == Kind::Episode {
            poster_title.as_str()
        } else {
            crate::catalog::text(art, "label")
        };
        let image = picture(crate::catalog::text(art, "file"), title, width, height);
        image.remove_css_class("portrait-placeholder");
        fallback.set_visible(image.paintable().is_none());
        image.connect_paintable_notify(move |image| {
            fallback.set_visible(image.paintable().is_none())
        });
        overlay.add_overlay(&image);
    }
    if let Some(value) = progress {
        let bar = gtk::DrawingArea::builder()
            .content_height(progress::HEIGHT)
            .valign(gtk::Align::End)
            .margin_bottom(9)
            .margin_start(10)
            .margin_end(10)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .can_target(false)
            .css_classes(["poster-progress"])
            .build();
        bar.set_draw_func(move |_, cr, width, height| {
            progress::paint(cr, f64::from(width), f64::from(height), Some(value));
        });
        overlay.add_overlay(&bar);
    }
    if announce {
        let image_state = match (item.kind, art.is_some()) {
            (Kind::Episode, true) => "episode image",
            (Kind::Episode, false) => "no episode image",
            (_, true) => "poster",
            (_, false) => "no poster",
        };
        crate::home::accessible_label(
            &overlay,
            &format!("{poster_title}, {image_state}{}", {
                let state = item.playback_accessibility(progress);
                if state.is_empty() {
                    state
                } else {
                    format!(", {state}")
                }
            }),
        );
    }
    watched(&overlay, item);
    overlay.upcast()
}
fn watched(overlay: &gtk::Overlay, item: &Item) {
    if item.is_watched() {
        let badge = gtk::DrawingArea::builder()
            .content_width(26)
            .content_height(26)
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_top(8)
            .margin_end(8)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .can_target(false)
            .build();
        badge.set_draw_func(|_, cr, _, _| {
            cr.set_source_rgba(22. / 255., 37. / 255., 31. / 255., 0.93);
            cr.arc(13., 13., 13., 0., std::f64::consts::TAU);
            let _ = cr.fill();
            cr.set_source_rgb(227. / 255., 244. / 255., 233. / 255.);
            cr.set_line_width(2.);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.set_line_join(cairo::LineJoin::Round);
            cr.move_to(7.5, 13.3);
            cr.line_to(11.4, 17.2);
            cr.line_to(19., 9.1);
            let _ = cr.stroke();
        });
        overlay.add_overlay(&badge);
    }
}
