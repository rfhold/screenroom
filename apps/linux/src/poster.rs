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
pub fn reset() {
    TEXTURES.with(|cache| {
        cache.replace(crate::cache::Cache::new(
            crate::cache::TEXTURE_ENTRIES,
            crate::cache::TEXTURE_BYTES,
        ))
    });
    LIVE_TEXTURES.with(|index| index.replace(Default::default()));
    PENDING.with_borrow_mut(Vec::clear);
}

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

/// Pixels per logical unit on the sharpest connected screen.
fn density() -> f64 {
    let Some(display) = gtk::gdk::Display::default() else {
        return 1.;
    };
    display
        .monitors()
        .iter::<gtk::gdk::Monitor>()
        .flatten()
        .map(|monitor| monitor.scale())
        .fold(1., f64::max)
}
/// The GPU samples cleanly down to about half size; only smaller pictures are resized here.
fn texture(
    pixels: crate::assets::Pixels,
    scale: f64,
    shape: Option<(i32, i32)>,
) -> gtk::gdk::Texture {
    let (width, height) = (pixels.width, pixels.height);
    if scale < 0.55 {
        let source = gtk::gdk_pixbuf::Pixbuf::from_mut_slice(
            pixels.data,
            gtk::gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            width,
            height,
            width * 4,
        );
        let size = |length: i32| ((f64::from(length) * scale).ceil() as i32).max(1);
        let scaled = source
            .scale_simple(
                size(width),
                size(height),
                gtk::gdk_pixbuf::InterpType::Bilinear,
            )
            .expect("scaled artwork");
        let (wide, tall) = shape.map_or((scaled.width(), scaled.height()), |(across, down)| {
            (across.min(scaled.width()), down.min(scaled.height()))
        });
        let cropped = scaled.new_subpixbuf(
            (scaled.width() - wide) / 2,
            (scaled.height() - tall) / 2,
            wide,
            tall,
        );
        return gtk::gdk::Texture::for_pixbuf(&cropped);
    }
    // Every picture gets its frame's shape by leaving out rows and column ends.
    let (wide, tall) = shape.map_or((width, height), |(across, down)| {
        let size =
            |length: i32, whole: i32| ((f64::from(length) / scale).round() as i32).clamp(1, whole);
        (size(across, width), size(down, height))
    });
    let stride = width as usize * 4;
    let start = (height - tall) as usize / 2 * stride + (width - wide) as usize / 2 * 4;
    let end = start + (tall as usize - 1) * stride + wide as usize * 4;
    let bytes = gtk::glib::Bytes::from_owned(pixels.data);
    gtk::gdk::MemoryTexture::new(
        wide,
        tall,
        gtk::gdk::MemoryFormat::R8g8b8a8,
        &gtk::glib::Bytes::from_bytes(&bytes, start..end),
        stride,
    )
    .upcast()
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
    // Logical sizes are up to three times smaller than what the screen shows.
    let density = density();
    let (across, down) = (
        (f64::from(width) * density).ceil() as i32,
        (f64::from(height) * density).ceil() as i32,
    );
    let key = (file.to_owned(), across, down, contain);
    if let Some(texture) = TEXTURES.with(|c| c.borrow_mut().get(&key).cloned()) {
        return picture_for_texture(&texture, title, width, height, contain);
    }
    if let Some(texture) =
        LIVE_TEXTURES.with(|textures| textures.borrow().get(&key, gtk::glib::WeakRef::upgrade))
    {
        return picture_for_texture(&texture, title, width, height, contain);
    }
    let source = if let Some(pixels) = crate::assets::pixels(file) {
        pixels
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
    let ratios = (
        f64::from(across) / f64::from(source.width),
        f64::from(down) / f64::from(source.height),
    );
    let scale = if contain {
        ratios.0.min(ratios.1)
    } else {
        ratios.0.max(ratios.1)
    };
    let shape = (!contain).then_some((across, down));
    let texture = texture(source, scale, shape);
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

fn artwork() -> gtk::Overlay {
    gtk::Overlay::builder()
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["artwork"])
        .build()
}

thread_local! {
    static ZOOM: std::cell::Cell<i32> = const { std::cell::Cell::new(100) };
}

/// Card size in percent for a page this wide. A TV's page is under 1500.
fn zoom(width: f64) -> i32 {
    match width {
        w if w >= 2100. => 155,
        w if w >= 1500. => 125,
        _ => 100,
    }
}

/// Picks the card size for the page, and says whether it changed.
pub fn fit(width: f64) -> bool {
    let zoom = zoom(width);
    width > 0. && ZOOM.replace(zoom) != zoom
}

/// A TV length at the current card size.
pub fn sized(length: i32) -> i32 {
    length * ZOOM.get() / 100
}

pub fn resume_card(item: &Item, progress: Option<u8>) -> gtk::Overlay {
    let overlay = artwork();
    overlay.set_vexpand(false);
    let column = crate::home::column(4);
    column.set_width_request(sized(158));
    column.set_height_request(sized(162) - 36);
    column.set_margin_top(18);
    column.set_margin_bottom(18);
    column.set_margin_start(16);
    column.set_margin_end(sized(108) + 10);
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
        let bar = crate::dots::Level::new(f64::from(value) / 100.);
        bar.set_margin_top(4);
        column.append(&bar);
    }
    overlay.set_child(Some(&column));
    if let Some(art) = &item.art {
        let cover = picture(
            crate::catalog::text(art, "file"),
            &item.title,
            sized(108),
            sized(162),
        );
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
    let overlay = artwork();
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
    frame.add_css_class("poster-placeholder");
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
    if let Some(watched) = item.watched {
        let started = item.progress.is_some_and(|p| (1..100).contains(&p));
        let badge = gtk::DrawingArea::builder()
            .content_width(42)
            .content_height(20)
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_top(8)
            .margin_end(8)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .can_target(false)
            .build();
        badge.set_draw_func(move |_, cr, _, _| {
            cr.set_source_rgba(0.02, 0.025, 0.03, 0.88);
            cr.set_line_width(20.);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.move_to(10., 10.);
            cr.line_to(32., 10.);
            let _ = cr.stroke();
            cr.set_line_width(1.3);
            for n in 0..3 {
                let active = !watched && started && n == 0;
                if active {
                    cr.set_source_rgb(1., 0.52, 0.36);
                } else {
                    cr.set_source_rgb(0.98, 0.96, 0.92);
                }
                cr.arc(11. + 10. * n as f64, 10., 2.8, 0., std::f64::consts::TAU);
                let _ = if watched || active {
                    cr.fill()
                } else {
                    cr.stroke()
                };
            }
        });
        overlay.add_overlay(&badge);
    }
}
