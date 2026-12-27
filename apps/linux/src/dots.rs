//! Fine-dot drawing: levels, numerals, large icons and loading blocks.
//!
//! Every shape is a cached render node or texture. Only `Activity` and `Loading` animate,
//! and only while they are on screen.
use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

pub const YOU: gdk::RGBA = gdk::RGBA::new(0.980, 0.961, 0.922, 1.0);
pub const SYSTEM: gdk::RGBA = gdk::RGBA::new(0.702, 0.780, 0.902, 1.0);
const CORAL: gdk::RGBA = gdk::RGBA::new(1., 122. / 255., 105. / 255., 1.);
const GREY: gdk::RGBA = gdk::RGBA::new(0.62, 0.65, 0.72, 1.0);

const LOADING_DELAY_US: i64 = 120_000;
const LOADING_FADE_US: f32 = 220_000.0;
const LOADING_SWEEP_US: i64 = 1_400_000;
const ACTIVITY_SWEEP_US: i64 = 1_400_000;

const GLYPHS: [[u8; 7]; 10] = [
    [14, 17, 19, 21, 25, 17, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 2, 4, 8, 31],
    [30, 1, 1, 14, 1, 1, 30],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 30, 1, 1, 17, 14],
    [6, 8, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 8, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 2, 12],
];

fn rect(x: f32, y: f32, width: f32, height: f32) -> graphene::Rect {
    graphene::Rect::new(x, y, width, height)
}

fn faded(color: gdk::RGBA, alpha: f32) -> gdk::RGBA {
    color.with_alpha(color.alpha() * alpha)
}

struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}
impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height * 4],
        }
    }
    /// Premultiplied, with a one-pixel soft edge.
    fn dot(&mut self, x: f32, y: f32, radius: f32, color: gdk::RGBA) {
        let from = |at: f32| (at - radius - 1.0).floor().max(0.0) as usize;
        let to = |at: f32, end: usize| ((at + radius + 1.0).ceil().max(0.0) as usize).min(end);
        for row in from(y)..to(y, self.height) {
            for column in from(x)..to(x, self.width) {
                let distance = (column as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y);
                let alpha = (radius - distance + 0.5).clamp(0.0, 1.0) * color.alpha();
                let at = (row * self.width + column) * 4;
                for (offset, channel) in [color.red(), color.green(), color.blue(), 1.0]
                    .into_iter()
                    .enumerate()
                {
                    let value = (channel * alpha * 255.0).round() as u8;
                    self.pixels[at + offset] = self.pixels[at + offset].max(value);
                }
            }
        }
    }
    fn texture(self) -> gdk::Texture {
        gdk::MemoryTexture::new(
            self.width as i32,
            self.height as i32,
            gdk::MemoryFormat::R8g8b8a8Premultiplied,
            &glib::Bytes::from_owned(self.pixels),
            self.width * 4,
        )
        .upcast()
    }
}

type Key = (String, u32, u32);
thread_local! {
    static TEXTURES: RefCell<HashMap<Key, gdk::Texture>> = RefCell::default();
}

fn cached(key: Key, draw: impl FnOnce() -> Option<gdk::Texture>) -> Option<gdk::Texture> {
    if let Some(texture) = TEXTURES.with_borrow(|textures| textures.get(&key).cloned()) {
        return Some(texture);
    }
    let texture = draw()?;
    TEXTURES.with_borrow_mut(|textures| {
        // Keys come from a fixed set of controls; a scale change is the only way to pile up.
        if textures.len() >= 128 {
            textures.clear();
        }
        textures.insert(key, texture.clone());
    });
    Some(texture)
}

fn scale(widget: &impl IsA<gtk::Widget>) -> f32 {
    widget
        .native()
        .and_then(|native| native.surface())
        .map_or(widget.scale_factor() as f64, |surface| surface.scale())
        .max(1.0) as f32
}

/// One white dot in a square cell, repeated to fill an area.
fn tile(pitch: f32, radius: f32, scale: f32) -> Option<gdk::Texture> {
    let side = (pitch * scale).round().max(1.0);
    cached(
        (
            format!("tile-{:.0}", radius * 100.0),
            side as u32,
            (scale * 100.0) as u32,
        ),
        || {
            let mut canvas = Canvas::new(side as usize, side as usize);
            canvas.dot(side / 2.0, side / 2.0, radius * scale, gdk::RGBA::WHITE);
            Some(canvas.texture())
        },
    )
}

/// Fills an area with dots of one colour.
fn fill(
    snapshot: &gtk::Snapshot,
    area: &graphene::Rect,
    pitch: f32,
    radius: f32,
    scale: f32,
    color: gdk::RGBA,
) {
    if area.width() <= 0.0 || area.height() <= 0.0 {
        return;
    }
    let Some(tile) = tile(pitch, radius, scale) else {
        return;
    };
    snapshot.push_mask(gsk::MaskMode::Alpha);
    let cell = rect(area.x(), area.y(), pitch, pitch);
    snapshot.push_repeat(area, Some(&cell));
    snapshot.append_texture(&tile, &cell);
    snapshot.pop();
    snapshot.pop();
    snapshot.append_color(&color, area);
    snapshot.pop();
}

mod level {
    use super::*;

    #[derive(Default)]
    pub struct Level {
        pub fraction: Cell<f64>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Level {
        const NAME: &'static str = "ScreenroomDotLevel";
        type Type = super::Level;
        type ParentType = gtk::Widget;
        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Meter);
        }
    }
    impl ObjectImpl for Level {}
    impl WidgetImpl for Level {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Vertical => (PITCH as i32, PITCH as i32, -1, -1),
                _ => (PITCH as i32, 120, -1, -1),
            }
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let scale = scale(&*widget);
            let steps = (widget.width() as f32 / PITCH).floor();
            let on = lit(steps as u32, self.fraction.get()) as f32 * PITCH;
            let all = steps * PITCH;
            fill(
                snapshot,
                &rect(0.0, 0.0, on, PITCH),
                PITCH,
                PITCH * 0.36,
                scale,
                faded(SYSTEM, 0.95),
            );
            fill(
                snapshot,
                &rect(on, 0.0, all - on, PITCH),
                PITCH,
                PITCH * 0.28,
                scale,
                faded(GREY, 0.4),
            );
        }
    }
    pub const PITCH: f32 = 5.0;
}

/// Anything started shows a dot and anything unfinished keeps one dark.
fn lit(steps: u32, fraction: f64) -> u32 {
    if fraction <= 0.0 || steps == 0 {
        0
    } else if fraction >= 1.0 {
        steps
    } else {
        ((f64::from(steps) * fraction).round() as u32).clamp(1, (steps - 1).max(1))
    }
}

glib::wrapper! {
    /// How far something has come, as a line of dots.
    pub struct Level(ObjectSubclass<level::Level>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Level {
    pub fn new(fraction: f64) -> Self {
        let level: Self = glib::Object::new();
        level.imp().fraction.set(fraction.clamp(0.0, 1.0));
        level.set_can_target(false);
        level.update_property(&[
            gtk::accessible::Property::ValueMin(0.0),
            gtk::accessible::Property::ValueMax(100.0),
            gtk::accessible::Property::ValueNow((fraction * 100.0).round()),
        ]);
        level
    }
}

mod digits {
    use super::*;

    #[derive(Default)]
    pub struct Digits {
        pub text: RefCell<String>,
        pub height: Cell<f32>,
    }
    impl Digits {
        pub fn columns(&self) -> u32 {
            columns(&self.text.borrow())
        }
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Digits {
        const NAME: &'static str = "ScreenroomDotDigits";
        type Type = super::Digits;
        type ParentType = gtk::Widget;
        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }
    impl ObjectImpl for Digits {}
    impl WidgetImpl for Digits {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let size = match orientation {
                gtk::Orientation::Vertical => self.height.get(),
                _ => self.columns() as f32 * self.height.get() / 7.0,
            }
            .ceil() as i32;
            (size, size, -1, -1)
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let scale = scale(&*self.obj());
            let pitch = self.height.get() / 7.0;
            let mut x = 0.0;
            for letter in self.text.borrow().chars() {
                let width = glyph_width(letter);
                let texture = cached(
                    (
                        format!("digit-{letter}"),
                        (pitch * 100.0) as u32,
                        (scale * 100.0) as u32,
                    ),
                    || Some(glyph(letter, pitch * scale)),
                );
                if let Some(texture) = texture {
                    snapshot
                        .append_texture(&texture, &rect(x, 0.0, width as f32 * pitch, 7.0 * pitch));
                }
                x += (width + 1) as f32 * pitch;
            }
        }
    }
}

fn glyph_width(letter: char) -> u32 {
    if letter.is_ascii_digit() { 5 } else { 1 }
}

fn columns(text: &str) -> u32 {
    text.chars()
        .map(|letter| glyph_width(letter) + 1)
        .sum::<u32>()
        .saturating_sub(1)
}

fn glyph(letter: char, pitch: f32) -> gdk::Texture {
    let width = glyph_width(letter);
    let mut canvas = Canvas::new(
        (width as f32 * pitch).ceil() as usize,
        (7.0 * pitch).ceil() as usize,
    );
    let rows = letter.to_digit(10).map(|digit| GLYPHS[digit as usize]);
    for row in 0..7_u32 {
        for column in 0..width {
            let on = match rows {
                Some(rows) => rows[row as usize] >> (4 - column) & 1 == 1,
                None => matches!(row, 2 | 5),
            };
            if !on {
                continue;
            }
            canvas.dot(
                (column as f32 + 0.5) * pitch,
                (row as f32 + 0.5) * pitch,
                0.405 * pitch,
                YOU,
            );
        }
    }
    canvas.texture()
}

glib::wrapper! {
    /// A clock in dot numerals. Give the same value to assistive technology elsewhere.
    pub struct Digits(ObjectSubclass<digits::Digits>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Digits {
    pub fn new(text: &str, height: f32) -> Self {
        let digits: Self = glib::Object::new();
        digits.imp().height.set(height);
        digits.imp().text.replace(text.into());
        digits.set_can_target(false);
        digits.set_halign(gtk::Align::Start);
        digits.set_valign(gtk::Align::Center);
        digits
    }
    pub fn set_text(&self, text: &str) {
        let imp = self.imp();
        if *imp.text.borrow() == text {
            return;
        }
        let before = imp.columns();
        imp.text.replace(text.into());
        if imp.columns() == before {
            self.queue_draw();
        } else {
            self.queue_resize();
        }
    }
}

fn control(name: &str, pixels: usize) -> Option<Canvas> {
    let mut canvas = Canvas::new(pixels, pixels);
    if name == "play" {
        let scale = pixels as f32 / 104.;
        for i in 0..5 {
            for j in 0..5 - i {
                canvas.dot(
                    (16. + 20. * i as f32) * scale,
                    (52. + 14. * (j as f32 - 2. + i as f32 / 2.)) * scale,
                    6.2 * scale,
                    if i == 4 { CORAL } else { YOU },
                );
            }
        }
        return Some(canvas);
    }
    let skip = matches!(name, "backward" | "forward");
    let error = matches!(name, "error" | "network-error-symbolic");
    let pitch = pixels as f32
        / if skip {
            19.
        } else if error {
            9.
        } else {
            17.
        };
    let mut dot = |x: i32, y: i32| {
        canvas.dot(
            (x as f32 + 0.5) * pitch,
            (y as f32 + 0.5) * pitch,
            if skip { 0.46 } else { 0.405 } * pitch,
            if error { CORAL } else { YOU },
        );
    };
    let mut line = |x: i32, y: i32, u: i32, v: i32| {
        let steps = (x - u).abs().max((y - v).abs()).max(1);
        for i in 0..=steps {
            dot(x + (u - x) * i / steps, y + (v - y) * i / steps);
        }
    };
    match name {
        "backward" | "forward" => {
            let sign = if name == "forward" { -1 } else { 1 };
            for i in 0..=34 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * 0.135;
                dot(
                    9 + sign * (8. * a.cos()).round() as i32,
                    10 + (8. * a.sin()).round() as i32,
                );
            }
            for i in 1..=2 {
                dot(9 + sign * i, 2 - i);
                dot(9 + sign * i, 2 + i);
            }
            for (start, glyph) in [(4, GLYPHS[1]), (10, GLYPHS[0])] {
                for (y, row) in glyph.iter().enumerate() {
                    for x in 0..5 {
                        if row & (16 >> x) != 0 {
                            dot(start + x, 7 + y as i32);
                        }
                    }
                }
            }
        }
        "pause" => {
            for x in [3, 4, 5, 11, 12, 13] {
                line(x, 2, x, 14);
            }
        }
        "back" => {
            line(1, 8, 15, 8);
            line(1, 8, 7, 2);
            line(1, 8, 7, 14);
        }
        "settings" => {
            for y in [3, 8, 13] {
                let x = if y == 8 { 11 } else { 5 };
                line(1, y, x - 3, y);
                line(x + 3, y, 15, y);
                for d in [-1, 1] {
                    line(x - 1, y + d, x + 1, y + d);
                    line(x + d, y - 1, x + d, y + 1);
                }
            }
        }
        "subtitles" => {
            line(0, 2, 16, 2);
            line(0, 14, 16, 14);
            line(0, 2, 0, 14);
            line(16, 2, 16, 14);
            line(3, 8, 6, 8);
            line(9, 8, 13, 8);
            line(4, 11, 12, 11);
        }
        "volume" | "muted" => {
            for x in 1..9 {
                let n = 2.max(x - 2);
                line(x, 8 - n, x, 8 + n);
            }
            if name == "muted" {
                line(11, 6, 15, 10);
                line(11, 10, 15, 6);
            } else {
                for x in [11, 14] {
                    for y in (9 - x)..=(x - 9) {
                        dot(
                            x + 1 - ((y * y) as f32 / (x - 6) as f32).round() as i32,
                            8 + y,
                        );
                    }
                }
            }
        }
        "fullscreen" | "restore" => {
            for x in [1, 15] {
                for y in [2, 14] {
                    let u = x + if x < 8 { 5 } else { -5 };
                    let v = y + if y < 8 { 5 } else { -5 };
                    if name == "restore" {
                        line(u, v, x, v);
                        line(u, v, u, y);
                    } else {
                        line(x, y, u, y);
                        line(x, y, x, v);
                    }
                }
            }
        }
        "search" | "system-search-symbolic" => {
            line(10, 10, 15, 15);
            for i in 0..32 {
                let a = i as f32 * std::f32::consts::TAU / 32.;
                dot(
                    6 + (5. * a.cos()).round() as i32,
                    6 + (5. * a.sin()).round() as i32,
                );
            }
        }
        "go-home-symbolic" => {
            line(1, 8, 8, 1);
            line(8, 1, 15, 8);
            line(3, 7, 3, 15);
            line(13, 7, 13, 15);
            line(3, 15, 6, 15);
            line(10, 15, 13, 15);
            line(6, 15, 6, 10);
            line(10, 15, 10, 10);
            line(6, 10, 10, 10);
        }
        "view-grid-symbolic" => {
            for x in [1, 10] {
                for y in [1, 10] {
                    line(x, y, x + 5, y);
                    line(x, y + 5, x + 5, y + 5);
                    line(x, y, x, y + 5);
                    line(x + 5, y, x + 5, y + 5);
                }
            }
        }
        "error" | "network-error-symbolic" => {
            line(0, 0, 8, 8);
            line(8, 0, 0, 8);
        }
        _ => return None,
    }
    Some(canvas)
}

mod icon {
    use super::*;

    const GRID: usize = 44;

    #[derive(Default)]
    pub struct Icon {
        pub name: RefCell<String>,
        pub size: Cell<i32>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Icon {
        const NAME: &'static str = "ScreenroomDotIcon";
        type Type = super::Icon;
        type ParentType = gtk::Widget;
        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }
    impl ObjectImpl for Icon {}
    impl Icon {
        /// The symbolic icon sampled once per grid cell, redrawn as dots.
        fn draw(&self, pixels: usize) -> Option<gdk::Texture> {
            if let Some(canvas) = control(&self.name.borrow(), pixels) {
                return Some(canvas.texture());
            }
            let widget = self.obj();
            let renderer = widget.native()?.renderer()?;
            let paintable = gtk::IconTheme::for_display(&widget.display()).lookup_icon(
                &self.name.borrow(),
                &[],
                GRID as i32,
                1,
                gtk::TextDirection::None,
                gtk::IconLookupFlags::FORCE_SYMBOLIC,
            );
            let picture = gtk::Snapshot::new();
            paintable.snapshot_symbolic(&picture, GRID as f64, GRID as f64, &[gdk::RGBA::WHITE]);
            let node = picture.to_node()?;
            let sampled =
                renderer.render_texture(&node, Some(&rect(0.0, 0.0, GRID as f32, GRID as f32)));
            let mut downloader = gdk::TextureDownloader::new(&sampled);
            downloader.set_format(gdk::MemoryFormat::R8g8b8a8Premultiplied);
            let (bytes, stride) = downloader.download_bytes();
            let mut canvas = Canvas::new(pixels, pixels);
            let pitch = pixels as f32 / GRID as f32;
            for row in 0..GRID {
                for column in 0..GRID {
                    let alpha = f32::from(bytes[row * stride + column * 4 + 3]) / 255.0;
                    if alpha > 0.08 {
                        canvas.dot(
                            (column as f32 + 0.5) * pitch,
                            (row as f32 + 0.5) * pitch,
                            pitch * 0.38 * alpha.sqrt(),
                            faded(YOU, 0.92 * alpha),
                        );
                    }
                }
            }
            Some(canvas.texture())
        }
    }
    impl WidgetImpl for Icon {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (self.size.get(), self.size.get(), -1, -1)
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let size = self.size.get() as f32;
            let pixels = (size * scale(&*self.obj())).round() as usize;
            let key = (
                format!("icon-{}", self.name.borrow()),
                pixels as u32,
                pixels as u32,
            );
            if let Some(texture) = cached(key, || self.draw(pixels)) {
                snapshot.append_texture(&texture, &rect(0.0, 0.0, size, size));
            }
        }
    }
}

glib::wrapper! {
    /// A large decorative icon made of dots.
    pub struct Icon(ObjectSubclass<icon::Icon>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Icon {
    pub fn change(&self, name: &str) {
        if *self.imp().name.borrow() != name {
            self.imp().name.replace(name.into());
            self.queue_draw();
        }
    }
    pub fn new(name: &str, size: i32) -> Self {
        let icon: Self = glib::Object::new();
        icon.imp().name.replace(name.into());
        icon.imp().size.set(size);
        icon.set_can_target(false);
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        icon
    }
}

mod activity {
    use super::*;

    const DOTS: usize = 18;
    const PITCH: f32 = 7.0;

    #[derive(Default)]
    pub struct Activity {
        time: Cell<i64>,
        tick: RefCell<Option<gtk::TickCallbackId>>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Activity {
        const NAME: &'static str = "ScreenroomDotActivity";
        type Type = super::Activity;
        type ParentType = gtk::Widget;
        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }
    impl ObjectImpl for Activity {}
    impl WidgetImpl for Activity {
        fn map(&self) {
            self.parent_map();
            if !self.obj().settings().is_gtk_enable_animations() {
                self.time.set(ACTIVITY_SWEEP_US / 2);
                return;
            }
            let tick = self.obj().add_tick_callback(|widget, clock| {
                widget.imp().time.set(clock.frame_time());
                widget.queue_draw();
                glib::ControlFlow::Continue
            });
            self.tick.replace(Some(tick));
        }
        // A realized but hidden widget would otherwise keep the frame clock running.
        fn unmap(&self) {
            if let Some(tick) = self.tick.take() {
                tick.remove();
            }
            self.parent_unmap();
        }
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let size = match orientation {
                gtk::Orientation::Vertical => 2 * PITCH as i32,
                _ => PITCH as i32 * DOTS as i32,
            };
            (size, size, -1, -1)
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let phase =
                (self.time.get() % ACTIVITY_SWEEP_US) as f32 / ACTIVITY_SWEEP_US as f32 * 1.6 - 0.3;
            for dot in 0..DOTS {
                let along = dot as f32 / (DOTS - 1) as f32;
                let near = (1.0 - (along - phase).abs() / 0.3).max(0.0);
                for y in [1., 8.] {
                    let bounds = rect(dot as f32 * PITCH + 1., y, 5.0, 5.0);
                    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds, 2.5));
                    snapshot.append_color(&faded(SYSTEM, 0.25 + 0.75 * near), &bounds);
                    snapshot.pop();
                }
            }
        }
    }
}

glib::wrapper! {
    /// The system is working.
    pub struct Activity(ObjectSubclass<activity::Activity>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Activity {
    pub fn status(name: &str) -> gtk::Box {
        let status = gtk::Box::new(gtk::Orientation::Vertical, 0);
        status.set_accessible_role(gtk::AccessibleRole::Status);
        crate::home::accessible_label(&status, name);
        status.append(&Self::new());
        status
    }

    pub fn new() -> Self {
        let activity: Self = glib::Object::new();
        activity.set_can_target(false);
        activity.set_halign(gtk::Align::Center);
        activity
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Shape {
    #[default]
    Shelves,
    Grid,
    Detail,
}

/// Blocks where content will appear, in widget coordinates.
fn blocks(shape: Shape, width: f32) -> Vec<graphene::Rect> {
    let mut found = Vec::new();
    let mut posters = |top: f32| {
        let mut x = 0.0;
        while x + 168.0 <= width.max(168.0) {
            found.push(rect(x, top, 168.0, 252.0));
            found.push(rect(x, top + 264.0, 120.0, 12.0));
            x += 184.0;
        }
    };
    match shape {
        Shape::Grid => {
            posters(0.0);
            posters(308.0);
        }
        Shape::Shelves => {
            posters(36.0);
            posters(372.0);
            found.push(rect(0.0, 0.0, 180.0, 18.0));
            found.push(rect(0.0, 336.0, 140.0, 18.0));
        }
        Shape::Detail => {
            let room = (width - 248.0).max(120.0);
            found.push(rect(0.0, 0.0, 216.0, 324.0));
            found.push(rect(248.0, 0.0, room.min(420.0), 36.0));
            found.push(rect(248.0, 56.0, room.min(220.0), 14.0));
            for line in 0..4 {
                let length = if line == 3 { 0.55 } else { 1.0 };
                found.push(rect(
                    248.0,
                    168.0 + line as f32 * 26.0,
                    room.min(720.0) * length,
                    14.0,
                ));
            }
        }
    }
    found
}

mod loading {
    use super::*;

    const PITCH: f32 = 6.0;

    #[derive(Default)]
    pub struct Loading {
        pub shape: Cell<Shape>,
        first: Cell<i64>,
        time: Cell<i64>,
        tick: RefCell<Option<gtk::TickCallbackId>>,
        /// Width and scale the nodes were built for, the resting picture and its dots.
        nodes: RefCell<Option<(i32, u32, gsk::RenderNode, gsk::RenderNode)>>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Loading {
        const NAME: &'static str = "ScreenroomDotLoading";
        type Type = super::Loading;
        type ParentType = gtk::Widget;
        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }
    impl ObjectImpl for Loading {}
    impl Loading {
        fn animate(&self) {
            let tick = self.obj().add_tick_callback(|widget, clock| {
                let imp = widget.imp();
                let now = clock.frame_time();
                if imp.first.get() == 0 {
                    imp.first.set(now);
                }
                imp.time.set(now);
                if now - imp.first.get() >= LOADING_DELAY_US {
                    widget.queue_draw();
                }
                glib::ControlFlow::Continue
            });
            self.tick.replace(Some(tick));
        }
        fn build(&self, width: i32, scale: f32) -> Option<(gsk::RenderNode, gsk::RenderNode)> {
            let blocks = blocks(self.shape.get(), width as f32);
            let depth = blocks
                .iter()
                .map(|block| block.y() + block.height())
                .fold(1.0, f32::max);
            let (resting, dots) = (gtk::Snapshot::new(), gtk::Snapshot::new());
            for block in &blocks {
                let strength = 1.0 - 0.65 * block.y() / depth;
                let clip = gsk::RoundedRect::from_rect(*block, 6.0);
                resting.push_rounded_clip(&clip);
                resting.append_color(&faded(GREY, 0.15 * strength), block);
                fill(
                    &resting,
                    block,
                    PITCH,
                    PITCH * 0.18,
                    scale,
                    faded(GREY, 0.25 * strength),
                );
                resting.pop();
                fill(
                    &dots,
                    block,
                    PITCH,
                    PITCH * 0.18,
                    scale,
                    gdk::RGBA::WHITE.with_alpha(strength),
                );
            }
            Some((resting.to_node()?, dots.to_node()?))
        }
    }
    impl WidgetImpl for Loading {
        fn map(&self) {
            self.parent_map();
            if self.obj().settings().is_gtk_enable_animations() {
                self.animate();
            } else {
                self.first.set(1);
                self.time.set(LOADING_SWEEP_US / 2);
            }
        }
        fn unmap(&self) {
            if let Some(tick) = self.tick.take() {
                tick.remove();
            }
            self.parent_unmap();
        }
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let height = blocks(self.shape.get(), 400.0)
                .iter()
                .map(|block| block.y() + block.height())
                .fold(0.0, f32::max) as i32;
            match orientation {
                gtk::Orientation::Vertical => (height, height, -1, -1),
                _ => (200, 200, -1, -1),
            }
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let shown = self.time.get() - self.first.get() - LOADING_DELAY_US;
            if self.first.get() == 0 || shown < 0 {
                return;
            }
            let widget = self.obj();
            let (width, height) = (widget.width(), widget.height());
            let scale = scale(&*widget);
            let key = (width, (scale * 100.0) as u32);
            let ready = self
                .nodes
                .borrow()
                .as_ref()
                .is_some_and(|nodes| (nodes.0, nodes.1) == key);
            if !ready {
                self.nodes.replace(
                    self.build(width, scale)
                        .map(|(resting, dots)| (key.0, key.1, resting, dots)),
                );
            }
            let nodes = self.nodes.borrow();
            let Some((_, _, resting, dots)) = nodes.as_ref() else {
                return;
            };
            snapshot.push_opacity(f64::from((shown as f32 / LOADING_FADE_US).min(1.0)));
            snapshot.append_node(resting);
            // One gradient seen through the dots is the whole animation.
            let phase = (self.time.get() % LOADING_SWEEP_US) as f32 / LOADING_SWEEP_US as f32;
            let reach = width as f32 + 0.35 * height as f32;
            let band = 0.22 * reach;
            let middle = phase * (reach + 2.0 * band) - band;
            let clear = faded(SYSTEM, 0.0);
            snapshot.push_mask(gsk::MaskMode::Alpha);
            snapshot.append_node(dots);
            snapshot.pop();
            snapshot.append_linear_gradient(
                &rect(0.0, 0.0, width as f32, height as f32),
                &graphene::Point::new(middle - band, 0.0),
                &graphene::Point::new(middle + band * 0.78, band * 0.62),
                &[
                    gsk::ColorStop::new(0.0, clear),
                    gsk::ColorStop::new(0.5, faded(SYSTEM, 0.6)),
                    gsk::ColorStop::new(1.0, clear),
                ],
            );
            snapshot.pop();
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    /// Shimmering blocks in the shape of the content on its way.
    pub struct Loading(ObjectSubclass<loading::Loading>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Loading {
    pub fn new(shape: Shape) -> Self {
        let loading: Self = glib::Object::new();
        loading.imp().shape.set(shape);
        loading.set_overflow(gtk::Overflow::Hidden);
        loading.set_hexpand(true);
        loading.set_can_target(false);
        loading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_never_hides_a_start_or_claims_an_early_finish() {
        assert_eq!(lit(40, 0.0), 0);
        assert_eq!(lit(40, 0.001), 1);
        assert_eq!(lit(40, 0.5), 20);
        assert_eq!(lit(40, 0.999), 39);
        assert_eq!(lit(40, 1.0), 40);
        assert_eq!(lit(1, 0.5), 1);
        assert_eq!(lit(0, 0.5), 0);
    }

    #[test]
    fn a_clock_is_as_wide_as_its_numerals() {
        assert_eq!(columns(""), 0);
        assert_eq!(columns("0:05"), 19);
        assert_eq!(columns("1:02:03"), 33);
    }
    #[test]
    fn cropped_play_mark_has_five_rows_and_a_single_coral_tip() {
        let mark = control("play", 104).unwrap();
        let pixel = |x: usize, y: usize| {
            let at = 4 * (y * mark.width + x);
            &mark.pixels[at..at + 4]
        };
        for i in 0..5 {
            for j in 0..5 - i {
                let color = pixel(16 + 20 * i, 24 + 7 * i + 14 * j);
                assert_eq!(color[3], 255);
                assert_eq!(color[1] < 150, i == 4);
            }
        }
        assert_eq!(pixel(16, 16)[3], 0);
        assert_eq!(pixel(16, 88)[3], 0);
        assert_eq!(pixel(96, 66)[3], 0);
    }

    #[test]
    fn loading_blocks_stay_inside_a_normal_page() {
        for shape in [Shape::Shelves, Shape::Grid, Shape::Detail] {
            for width in [600.0, 1100.0, 2400.0] {
                for block in blocks(shape, width) {
                    assert!(block.x() + block.width() <= width);
                }
            }
        }
    }

    #[test]
    fn a_dot_is_soft_and_stays_in_its_canvas() {
        let mut canvas = Canvas::new(6, 6);
        canvas.dot(3.0, 3.0, 2.0, gdk::RGBA::WHITE);
        let alpha = |x: usize, y: usize| canvas.pixels[(y * 6 + x) * 4 + 3];
        assert_eq!(alpha(2, 2), 255);
        assert_eq!(alpha(0, 0), 0);
        assert!((1..255).contains(&alpha(1, 1)));
    }
}
