use crate::catalog::{Item, Kind};
use adw::prelude::*;
use gtk::cairo::{self, Context};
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
pub fn needs_artwork(file: &str) -> bool {
    PENDING.with(|pending| {
        pending
            .borrow()
            .iter()
            .any(|(widget, url, ..)| url == file && widget.upgrade().is_some())
    })
}

fn rounded(cr: &Context, w: f64, h: f64) {
    let r = 10.;
    cr.new_sub_path();
    for (x, y, start) in [
        (w - r, r, -90.),
        (w - r, h - r, 0.),
        (r, h - r, 90.),
        (r, r, 180.),
    ] {
        cr.arc(
            x,
            y,
            r,
            f64::to_radians(start),
            f64::to_radians(start + 90.),
        );
    }
    cr.close_path();
    cr.clip();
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
    view_context(item, width, progress, announce, None)
}
pub fn view_context(
    item: &Item,
    width: i32,
    progress: Option<u8>,
    announce: bool,
    heading: Option<String>,
) -> gtk::Widget {
    let overlay = gtk::Overlay::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .build();
    let poster_title = if item.kind == Kind::Episode {
        format!("{}, {}", heading.clone().unwrap_or_else(|| crate::presentation::episode_labels(&item.meta, false).heading()), item.title)
    } else {
        item.title.clone()
    };
    let art = crate::catalog::art_for(&item.id);
    let artwork = artwork_view(item, art.as_ref(), width, progress, heading);
    overlay.set_child(Some(&artwork));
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
    overlay.upcast()
}
fn artwork_view(
    item: &Item,
    art: Option<&serde_json::Value>,
    width: i32,
    progress: Option<u8>,
    heading_override: Option<String>,
) -> gtk::Widget {
    if let Some(art) = art {
        let title = if item.kind == Kind::Episode {
            format!(
                "{}, {}",
                heading_override.clone().unwrap_or_else(|| {
                    crate::presentation::episode_labels(&item.meta, false).heading()
                }),
                item.title
            )
        } else {
            crate::catalog::text(art, "label").into()
        };
        let overlay = gtk::Overlay::new();
        overlay.set_halign(gtk::Align::Start);
        overlay.set_valign(gtk::Align::Start);
        overlay.add_css_class("artwork");
        overlay.set_overflow(gtk::Overflow::Hidden);
        overlay.set_child(Some(&picture(
            crate::catalog::text(art, "file"),
            &title,
            width,
            width * 3 / 2,
        )));
        if let Some(value) = progress {
            let bar = gtk::DrawingArea::builder()
                .content_height(progress::HEIGHT)
                .halign(gtk::Align::Fill)
                .valign(gtk::Align::End)
                .accessible_role(gtk::AccessibleRole::Presentation)
                .can_target(false)
                .build();
            bar.set_draw_func(move |_, cr, width, height| {
                progress::paint(cr, f64::from(width), f64::from(height), Some(value));
            });
            overlay.add_overlay(&bar);
        }
        return overlay.upcast();
    }
    let placeholder = gtk::Overlay::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    let area = gtk::DrawingArea::builder()
        .content_width(width)
        .content_height(width * 3 / 2)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    area.set_draw_func(move |_, cr, width, height| {
        let (w, h) = (width as f64, height as f64);
        rounded(cr, w, h);
        cr.set_source_rgb(0.125, 0.125, 0.125);
        let _ = cr.paint();
        progress::paint(cr, w, h, progress);
    });
    placeholder.set_child(Some(&area));
    placeholder.add_overlay(
        &gtk::Label::builder()
            .label(if item.kind == Kind::Episode {
                "No image"
            } else {
                "No poster"
            })
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["muted"])
            .accessible_role(gtk::AccessibleRole::Presentation)
            .can_target(false)
            .build(),
    );
    placeholder.upcast()
}
