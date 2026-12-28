//! One GStreamer pipeline, its GTK picture, and what it can and does play.
use gst::prelude::*;
use gtk::prelude::*;
use screenroom_client_core as core;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

/// Software decoders are held to what a small PC can keep up with.
const SOFTWARE_LIMIT: (u32, u32) = (1920, 1080);

const AUDIO: [(&str, &str); 10] = [
    ("aac", "audio/mpeg,mpegversion=4"),
    ("ac3", "audio/x-ac3"),
    ("eac3", "audio/x-eac3"),
    ("dts", "audio/x-dts"),
    ("truehd", "audio/x-true-hd"),
    ("flac", "audio/x-flac"),
    ("alac", "audio/x-alac"),
    ("opus", "audio/x-opus"),
    ("vorbis", "audio/x-vorbis"),
    ("mp3", "audio/mpeg,mpegversion=1,layer=3"),
];

/// Read-ahead that rides out a slow or interrupted server, even at disc bitrates.
const READ_AHEAD: gst::ClockTime = gst::ClockTime::from_seconds(20);
const READ_AHEAD_BYTES: i32 = 128 * 1024 * 1024;

/// Whether to keep waiting at this buffer level: play resumes with about five seconds in hand
/// and pauses again only when about two are left.
pub fn waits(waiting: bool, percent: i32) -> bool {
    percent < if waiting { 25 } else { 10 }
}

pub fn has(name: &str) -> bool {
    gst::ElementFactory::find(name).is_some()
}

pub fn init() -> Result<(), gtk::glib::Error> {
    gst::init()?;
    // Media URLs carry bearer capabilities, which native logging would print.
    gst::log::set_active(false);
    Ok(())
}

fn is_hardware(factory: &gst::ElementFactory) -> bool {
    factory
        .metadata("klass")
        .is_some_and(|klass| klass.contains("Hardware"))
}

/// The decoder automatic selection takes first, confirmed by opening its device.
fn decoder(caps: &str) -> Option<gst::ElementFactory> {
    let caps = caps.parse::<gst::Caps>().ok()?;
    let kind = gst::ElementFactoryType::DECODER;
    let mut found: Vec<_> = gst::ElementFactory::factories_with_type(kind, gst::Rank::MARGINAL)
        .into_iter()
        .filter(|factory| factory.can_sink_any_caps(&caps))
        .collect();
    found.sort_by_key(|factory| std::cmp::Reverse(factory.rank()));
    found.into_iter().find(|factory| {
        factory.create().build().is_ok_and(|element| {
            let ready = element.set_state(gst::State::Ready).is_ok();
            let _ = element.set_state(gst::State::Null);
            ready
        })
    })
}

fn largest(structure: &gst::StructureRef, field: &str) -> Option<u32> {
    structure
        .get::<gst::IntRange<i32>>(field)
        .map(|range| range.max())
        .or_else(|_| structure.get::<i32>(field))
        .ok()
        .and_then(|value| value.try_into().ok())
}

fn video_support(codec: &str, caps: &str) -> Option<core::PlaybackVideoSupport> {
    let factory = decoder(caps)?;
    let template = |direction| {
        factory
            .static_pad_templates()
            .iter()
            .filter(|template| template.direction() == direction)
            .map(|template| template.caps())
            .collect::<Vec<_>>()
    };
    let (mut width, mut height) = (0, 0);
    for caps in template(gst::PadDirection::Sink) {
        for structure in caps.iter() {
            width = width.max(largest(structure, "width").unwrap_or(0));
            height = height.max(largest(structure, "height").unwrap_or(0));
        }
    }
    let hardware = is_hardware(&factory);
    if !hardware || width == 0 || height == 0 {
        (width, height) = SOFTWARE_LIMIT;
    }
    let deep = codec != "h264"
        && template(gst::PadDirection::Src).iter().any(|caps| {
            caps.to_string()
                .contains(if hardware { "P010" } else { "10LE" })
        });
    Some(core::PlaybackVideoSupport {
        codec: codec.into(),
        max_width: width.min(8192),
        max_height: height.min(8192),
        max_bit_depth: if deep { 10 } else { 8 },
    })
}

/// Colour-managed frames reach GTK from these versions; older ones show HDR washed out.
fn shows_hdr() -> bool {
    let gtk = (gtk::major_version(), gtk::minor_version()) >= (4, 16);
    let sink = gst::Registry::get()
        .find_plugin("gtk4")
        .and_then(|plugin| {
            let version = plugin.version();
            let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
            Some((parts.next()??, parts.next()??))
        })
        .is_some_and(|version| version >= (0, 14));
    gtk && sink
}

pub fn capabilities() -> core::PlaybackClientCapabilities {
    static FOUND: OnceLock<core::PlaybackClientCapabilities> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut video = Vec::new();
            for (codec, caps, parser) in [
                (
                    "h264",
                    "video/x-h264,profile=high,stream-format=avc,alignment=au",
                    Some("h264parse"),
                ),
                (
                    "hevc",
                    "video/x-h265,profile=main,stream-format=hvc1,alignment=au",
                    Some("h265parse"),
                ),
                ("av1", "video/x-av1", Some("av1parse")),
                ("vp9", "video/x-vp9", None),
            ] {
                if parser.is_none_or(has) {
                    video.extend(video_support(codec, caps));
                }
            }
            let mut audio_codecs: Vec<String> = AUDIO
                .into_iter()
                .filter(|(_, caps)| decoder(caps).is_some())
                .map(|(name, _)| name.into())
                .collect();
            audio_codecs.extend(["pcm_s16le".into(), "pcm_s24le".into()]);
            let mut containers = Vec::new();
            if has("qtdemux") {
                containers.push("mp4".into());
            }
            if has("matroskademux") {
                containers.extend(["mkv".into(), "webm".into()]);
            }
            let hls = has("hlsdemux2") && has("tsdemux") && has("h264parse") && has("aacparse");
            core::PlaybackClientCapabilities {
                mp4: has("qtdemux"),
                h264: video.iter().any(|support| support.codec == "h264"),
                aac: audio_codecs.iter().any(|codec| codec == "aac"),
                native_hls: hls,
                mse_hls: false,
                webvtt: has("subparse"),
                native: (!video.is_empty()).then_some(core::PlaybackNativeSupport {
                    video,
                    audio_codecs,
                    containers,
                    hdr: shows_hdr(),
                }),
            }
        })
        .clone()
}

#[derive(Default)]
struct Shared {
    decoder: Option<gst::Element>,
    /// Frames each element says it skipped to keep up.
    skipped: HashMap<String, u64>,
    /// The kind and id of every stream in the media, its separate subtitles included.
    streams: Vec<(gst::StreamType, String)>,
    /// The streams last asked for.
    asked: Vec<String>,
    audio: usize,
    subtitles: bool,
}

/// The first picture, one sound track, and only subtitles that were added to the media:
/// left alone, GStreamer prefers the ones inside it.
fn wanted(streams: &[(gst::StreamType, String)], audio: usize, subtitles: bool) -> Vec<String> {
    let of = |kind| {
        streams
            .iter()
            .filter(move |(found, _)| found.contains(kind))
            .map(|(_, id)| id)
    };
    let source = |id: &str| id.split('/').next().unwrap_or_default().to_owned();
    let own: Vec<_> = of(gst::StreamType::VIDEO)
        .chain(of(gst::StreamType::AUDIO))
        .map(|id| source(id))
        .collect();
    let text = of(gst::StreamType::TEXT).find(|id| subtitles && !own.contains(&source(id)));
    // Separate HLS renditions can arrive in partial collections. A video-only
    // selection would explicitly turn off the audio selected by playbin.
    let Some(video) = of(gst::StreamType::VIDEO).next() else {
        return Vec::new();
    };
    let Some(sound) = of(gst::StreamType::AUDIO)
        .nth(audio)
        .or_else(|| of(gst::StreamType::AUDIO).next())
    else {
        return Vec::new();
    };
    [video, sound].into_iter().chain(text).cloned().collect()
}

/// Text and the stream time it ends at, in milliseconds.
type Caption = Option<(String, u64)>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Numbers {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub deep: bool,
    pub hdr: bool,
    pub decoder: String,
    pub hardware: bool,
    /// Where decoded frames live on their way to GTK, such as DMABuf.
    pub memory: String,
    pub source_rate: f64,
    pub shown: u64,
    pub dropped: u64,
}
impl Numbers {
    pub fn line(&self) -> String {
        let depth = match (self.deep, self.hdr) {
            (_, true) => " HDR",
            (true, _) => " 10-bit",
            _ => "",
        };
        format!(
            "{} {} × {}{depth} · {} ({}) · {} dropped",
            self.codec,
            self.width,
            self.height,
            if self.decoder.is_empty() {
                "no decoder"
            } else {
                &self.decoder
            },
            if self.hardware {
                "hardware"
            } else {
                "software"
            },
            self.dropped
        )
    }
}

pub struct Media {
    pub pipeline: gst::Element,
    pub paintable: gtk::gdk::Paintable,
    /// The picture, handed to the compositor without a redraw when it allows that.
    pub video: gtk::GraphicsOffload,
    pub captions: gtk::Label,
    sink: gst::Element,
    shared: Arc<Mutex<Shared>>,
    caption: Arc<Mutex<Caption>>,
    caption_end: Cell<u64>,
    caption_text: RefCell<String>,
    shown: Rc<Cell<u64>>,
}

impl Media {
    /// `Err` names the missing GStreamer element.
    pub fn new() -> Result<Self, &'static str> {
        let make = |name: &'static str| gst::ElementFactory::make(name).build().map_err(|_| name);
        let sink = make("gtk4paintablesink")?;
        let paintable = sink.property::<gtk::gdk::Paintable>("paintable");
        let pipeline = make("playbin3")?;
        let bin = pipeline.downcast_ref::<gst::Bin>().ok_or("playbin3")?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let elements = Arc::clone(&shared);
        bin.connect_deep_element_added(move |_, _, element| {
            let Some(factory) = element.factory() else {
                return;
            };
            if factory.name() == "souphttpsrc" {
                element.set_property("automatic-redirect", false);
                element.set_property("proxy", "");
                // Longer than the gateway waits for a slow conversion.
                element.set_property("timeout", 40_u32);
                element.set_property("user-agent", "Screenroom Linux");
            }
            let klass = factory.metadata("klass").unwrap_or_default();
            if klass.contains("Decoder") && klass.contains("Video") {
                elements.lock().unwrap().decoder = Some(element.clone());
            }
        });
        pipeline.set_property("video-sink", &sink);
        // Keep HDMI passthrough from bypassing decoding and the player volume.
        let audio =
            gst::parse::bin_from_description("audioconvert ! audioresample ! autoaudiosink", true)
                .map_err(|_| "autoaudiosink")?;
        pipeline.set_property("audio-sink", &audio);
        pipeline.set_property("buffer-duration", READ_AHEAD.nseconds() as i64);
        pipeline.set_property("buffer-size", READ_AHEAD_BYTES);

        // GStreamer cannot draw text on frames that stay on the GPU, so GTK draws it.
        let caption = Arc::new(Mutex::new(None));
        let text = make("fakesink")?;
        text.set_property("sync", true);
        text.set_property("signal-handoffs", true);
        let latest = Arc::clone(&caption);
        text.connect("handoff", false, move |values| {
            let buffer = values.get(1)?.get::<gst::Buffer>().ok()?;
            let bytes = buffer.map_readable().ok()?;
            let text = std::str::from_utf8(&bytes).ok()?.trim_end_matches('\0');
            let start = buffer.pts()?.mseconds();
            let length = buffer.duration().map_or(4_000, |time| time.mseconds());
            *latest.lock().unwrap() = Some((text.trim().into(), start.saturating_add(length)));
            None
        });
        pipeline.set_property("text-sink", &text);

        let picture = gtk::Picture::for_paintable(&paintable);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.set_can_shrink(true);
        picture.set_content_fit(gtk::ContentFit::Contain);
        let shown = Rc::new(Cell::new(0));
        let fresh = Rc::new(Cell::new(false));
        let arrived = Rc::clone(&fresh);
        paintable.connect_invalidate_contents(move |frame| {
            arrived.set(frame.intrinsic_width() > 0);
        });
        let painted = Rc::clone(&shown);
        let clock = RefCell::new(None::<(gtk::gdk::FrameClock, gtk::glib::SignalHandlerId)>);
        let clock = Rc::new(clock);
        let held = Rc::clone(&clock);
        picture.connect_realize(move |picture| {
            let Some(clock) = picture.frame_clock() else {
                return;
            };
            let (painted, fresh) = (Rc::clone(&painted), Rc::clone(&fresh));
            let handler = clock.connect_after_paint(move |_| {
                if fresh.replace(false) {
                    painted.set(painted.get() + 1);
                }
            });
            held.replace(Some((clock, handler)));
        });
        picture.connect_unrealize(move |_| {
            if let Some((frames, handler)) = clock.take() {
                frames.disconnect(handler);
            }
        });
        let video = gtk::GraphicsOffload::new(Some(&picture));
        video.set_hexpand(true);
        video.set_vexpand(true);
        let captions = gtk::Label::builder()
            .css_classes(["captions"])
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .justify(gtk::Justification::Center)
            .wrap(true)
            .can_target(false)
            .visible(false)
            .build();
        Ok(Self {
            pipeline,
            paintable,
            video,
            captions,
            sink,
            shared,
            caption,
            caption_end: Cell::new(0),
            caption_text: RefCell::default(),
            shown,
        })
    }

    /// Prepares paused playback. The caller has already set the state to Null.
    pub fn load(&self, uri: &str, subtitles: Option<&str>) -> Result<(), gst::StateChangeError> {
        self.clear_caption();
        {
            let mut shared = self.shared.lock().unwrap();
            shared.decoder = None;
            shared.skipped.clear();
            shared.streams.clear();
            shared.asked.clear();
            shared.audio = 0;
            shared.subtitles = subtitles.is_some();
        }
        self.pipeline.set_property("uri", uri);
        self.pipeline.set_property_from_str(
            "flags",
            if subtitles.is_some() {
                "video+audio+soft-volume+text"
            } else {
                "video+audio+soft-volume"
            },
        );
        self.pipeline.set_property("suburi", subtitles);
        self.pipeline.set_state(gst::State::Paused).map(|_| ())
    }

    pub fn unload(&self) {
        let _ = self.pipeline.set_state(gst::State::Null);
        self.pipeline.set_property("uri", Option::<&str>::None);
        self.pipeline.set_property("suburi", Option::<&str>::None);
        self.clear_caption();
    }

    fn clear_caption(&self) {
        self.caption.lock().unwrap().take();
        self.caption_end.set(0);
        self.captions.set_visible(false);
    }

    /// Shows due captions and removes ended ones; called from the interface timer.
    pub fn refresh_captions(&self) {
        let next = self.caption.lock().unwrap().take();
        if let Some((text, end)) = next {
            self.caption_end.set(end);
            if *self.caption_text.borrow() != text {
                if gtk::pango::parse_markup(&text, '\0').is_ok() {
                    self.captions.set_markup(&text);
                } else {
                    self.captions.set_text(&text);
                }
                self.caption_text.replace(text.clone());
            }
            self.captions.set_visible(!text.is_empty());
        } else if self.captions.is_visible()
            && self.position().is_some_and(|now| {
                // A backward seek leaves the old caption ahead of the new position.
                now >= self.caption_end.get() || now + 60_000 < self.caption_end.get()
            })
        {
            self.captions.set_visible(false);
        }
    }

    pub fn seek(&self, position_ms: u64) -> Result<(), ()> {
        self.seek_with(position_ms, gst::SeekFlags::ACCURATE)
    }

    pub fn preview(&self, position_ms: u64) -> Result<(), ()> {
        self.seek_with(
            position_ms,
            gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_NEAREST,
        )
    }

    fn seek_with(&self, position_ms: u64, flags: gst::SeekFlags) -> Result<(), ()> {
        if position_ms > gst::ClockTime::MAX.mseconds() {
            return Err(());
        }
        self.clear_caption();
        self.pipeline
            .seek_simple(
                gst::SeekFlags::FLUSH | flags,
                gst::ClockTime::from_mseconds(position_ms),
            )
            .map_err(|_| ())
    }

    pub fn position(&self) -> Option<u64> {
        self.pipeline
            .query_position::<gst::ClockTime>()
            .map(|time| time.mseconds())
    }

    pub fn duration(&self) -> Option<u64> {
        self.pipeline
            .query_duration::<gst::ClockTime>()
            .map(|time| time.mseconds())
    }

    pub fn audio_streams(&self) -> usize {
        let shared = self.shared.lock().unwrap();
        let streams = shared.streams.iter();
        streams
            .filter(|(kind, _)| kind.contains(gst::StreamType::AUDIO))
            .count()
    }

    pub fn select_audio(&self, index: usize) {
        self.shared.lock().unwrap().audio = index;
        self.select();
    }

    fn select(&self) {
        let mut shared = self.shared.lock().unwrap();
        let ids = wanted(&shared.streams, shared.audio, shared.subtitles);
        if ids.is_empty() || ids == shared.asked {
            return;
        }
        shared.asked = ids.clone();
        drop(shared);
        let ids: Vec<_> = ids.iter().map(String::as_str).collect();
        self.pipeline
            .send_event(gst::event::SelectStreams::new(ids.iter().copied()));
    }

    /// Follows the streams on offer, and what elements report about frames skipped to keep up.
    pub fn note(&self, message: &gst::MessageRef) {
        if let gst::MessageView::StreamCollection(found) = message.view()
            && message
                .src()
                .and_then(|source| source.downcast_ref::<gst::Element>())
                .and_then(|source| source.factory())
                .is_some_and(|factory| factory.name() == "decodebin3")
        {
            self.shared.lock().unwrap().streams = found
                .stream_collection()
                .iter()
                .filter_map(|stream| Some((stream.stream_type(), stream.stream_id()?.into())))
                .collect();
            self.select();
        }
        if let gst::MessageView::Qos(qos) = message.view()
            && let (_, gst::GenericFormattedValue::Buffers(Some(dropped))) = qos.stats()
            && let Some(source) = message.src()
            && source != self.sink.upcast_ref::<gst::Object>()
        {
            self.shared
                .lock()
                .unwrap()
                .skipped
                .insert(source.name().into(), u64::from(dropped));
        }
    }

    pub fn numbers(&self) -> Numbers {
        let mut numbers = Numbers {
            shown: self.shown.get(),
            ..Default::default()
        };
        let shared = self.shared.lock().unwrap();
        if let Some(decoder) = &shared.decoder {
            if let Some(factory) = decoder.factory() {
                numbers.decoder = factory.name().into();
                numbers.hardware = is_hardware(&factory);
            }
            numbers.codec = decoder
                .static_pad("sink")
                .and_then(|pad| pad.current_caps())
                .and_then(|caps| caps.structure(0).map(|s| codec_name(s.name()).into()))
                .unwrap_or_default();
        }
        let skipped: u64 = shared.skipped.values().sum();
        drop(shared);
        if let Some(caps) = self
            .sink
            .static_pad("sink")
            .and_then(|pad| pad.current_caps())
        {
            if let Some(structure) = caps.structure(0) {
                numbers.width = largest(structure, "width").unwrap_or(0);
                numbers.height = largest(structure, "height").unwrap_or(0);
                numbers.source_rate = structure
                    .get::<gst::Fraction>("framerate")
                    .map_or(0.0, |rate| {
                        f64::from(rate.numer()) / f64::from(rate.denom())
                    });
                let text = |field| structure.get::<String>(field).unwrap_or_default();
                numbers.deep =
                    text("drm-format").starts_with("P010") || text("format").contains("10");
                let colour = text("colorimetry");
                numbers.hdr = colour.contains("bt2100") || colour.contains("2020-10");
                numbers.hdr &= numbers.deep;
            }
            numbers.memory = caps
                .features(0)
                .filter(|features| !features.is_any())
                .and_then(|features| features.iter().next().map(|name| name.to_string()))
                .map_or_else(
                    || "system".into(),
                    |name| match name.strip_prefix("memory:") {
                        Some("SystemMemory") => "system".into(),
                        Some(name) => name.into(),
                        None => "system".into(),
                    },
                );
        }
        let (rendered, late) = self
            .sink
            .property::<Option<gst::Structure>>("stats")
            .map_or((0, 0), |stats| {
                (
                    stats.get::<u64>("rendered").unwrap_or(0),
                    stats.get::<u64>("dropped").unwrap_or(0),
                )
            });
        // The newest frame may still be waiting for the next screen refresh.
        let replaced = rendered.saturating_sub(self.shown.get()).saturating_sub(2);
        numbers.dropped = skipped + late + replaced;
        numbers
    }
}

fn codec_name(caps: &str) -> &'static str {
    match caps {
        "video/x-h264" => "H.264",
        "video/x-h265" => "HEVC",
        "video/x-av1" => "AV1",
        "video/x-vp9" => "VP9",
        _ => "Video",
    }
}

pub fn elapsed_rate(shown: u64, time: Duration) -> f64 {
    if time.is_zero() {
        0.0
    } else {
        shown as f64 / time.as_secs_f64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_decoders_that_open_are_advertised() {
        if init().is_err() {
            return;
        }
        let found = capabilities();
        let Some(native) = found.native else { return };
        for video in &native.video {
            assert!((8..=16).contains(&video.max_bit_depth), "{video:?}");
            assert!((1..=8192).contains(&video.max_width), "{video:?}");
        }
        assert_eq!(
            found.h264,
            native.video.iter().any(|video| video.codec == "h264")
        );
        assert!(decoder("video/x-no-such-codec").is_none());
    }

    #[test]
    fn the_diagnostics_line_names_what_plays() {
        let numbers = Numbers {
            codec: "HEVC".into(),
            width: 3840,
            height: 2160,
            deep: true,
            decoder: "vah265dec".into(),
            hardware: true,
            dropped: 3,
            ..Default::default()
        };
        assert_eq!(
            numbers.line(),
            "HEVC 3840 × 2160 10-bit · vah265dec (hardware) · 3 dropped"
        );
    }

    #[test]
    fn chosen_subtitles_win_over_those_inside_the_media() {
        let streams = [
            (gst::StreamType::VIDEO, "film/1".to_owned()),
            (gst::StreamType::AUDIO, "film/2".into()),
            (gst::StreamType::AUDIO, "film/3".into()),
            (gst::StreamType::TEXT, "film/4".into()),
            (gst::StreamType::TEXT, "added".into()),
        ];
        assert_eq!(wanted(&streams, 1, true), ["film/1", "film/3", "added"]);
        assert_eq!(wanted(&streams, 0, false), ["film/1", "film/2"]);
        assert_eq!(wanted(&streams, 4, false), ["film/1", "film/2"]);
        assert!(wanted(&streams[..1], 0, false).is_empty());
        assert!(wanted(&streams[1..], 0, true).is_empty());
        assert_eq!(wanted(&streams[..4], 0, true), ["film/1", "film/2"]);
        assert!(wanted(&[], 0, true).is_empty());
    }

    #[test]
    fn waiting_ends_early_and_starts_late() {
        assert!(waits(true, 24));
        assert!(!waits(true, 25));
        assert!(!waits(false, 10));
        assert!(waits(false, 9));
    }

    #[test]
    fn frame_rate_is_shown_frames_over_playing_time() {
        assert_eq!(elapsed_rate(48, Duration::from_secs(2)), 24.0);
        assert_eq!(elapsed_rate(48, Duration::ZERO), 0.0);
    }
}
