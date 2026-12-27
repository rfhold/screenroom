//! Plays one title or file for a set time and prints how it went.
use crate::{media, media::Media, playback, playback::Player};
use adw::prelude::*;
use gst::prelude::*;
use gtk::glib;
use screenroom_client_core as core;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

const USAGE: &str = "Usage: screenroom-linux --measure <title | item id | file> \
[--quality auto|original|4k|1080p|720p] [--seconds 1-600] [--at seconds] [--sound]";
/// Longer than a server needs to start a conversion.
const START_LIMIT: Duration = Duration::from_secs(60);
/// Frames before this are start-up, not steady playback.
const WARM_UP: Duration = Duration::from_secs(2);
const STEP: Duration = Duration::from_millis(100);

#[derive(Debug, PartialEq)]
pub struct Options {
    target: String,
    quality: core::PlaybackQuality,
    seconds: u64,
    at: u64,
    sound: bool,
}

/// `None` when the app should start normally.
pub fn options(arguments: impl IntoIterator<Item = String>) -> Option<Result<Options, String>> {
    let mut arguments = arguments.into_iter().peekable();
    arguments.next_if(|first| first == "--measure")?;
    Some(parse(arguments))
}

fn parse(mut arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    use core::PlaybackQuality as Quality;
    let target = arguments
        .next()
        .filter(|target| !target.is_empty() && !target.starts_with("--"))
        .ok_or(USAGE)?;
    let mut options = Options {
        target,
        quality: Quality::Auto,
        seconds: 20,
        at: 0,
        sound: false,
    };
    while let Some(name) = arguments.next() {
        if name == "--sound" {
            options.sound = true;
            continue;
        }
        let value = arguments.next().ok_or(USAGE)?;
        let number = value.parse::<u64>().ok();
        match name.as_str() {
            "--quality" => {
                options.quality = match value.to_ascii_lowercase().as_str() {
                    "auto" => Quality::Auto,
                    "original" => Quality::Original,
                    "4k" | "2160p" => Quality::UltraHd,
                    "1080p" => Quality::FullHd,
                    "720p" => Quality::Hd,
                    _ => return Err(USAGE.into()),
                }
            }
            "--seconds" => {
                options.seconds = number
                    .filter(|value| (1..=600).contains(value))
                    .ok_or(USAGE)?
            }
            "--at" => options.at = number.filter(|value| *value < 86_400).ok_or(USAGE)?,
            _ => return Err(USAGE.into()),
        }
    }
    Ok(options)
}

/// Frame counts over the part of playback that is measured.
#[derive(Default)]
struct Sampler {
    playing: Duration,
    /// Time after the start spent without a moving picture.
    waiting: Duration,
    first: Option<(u64, u64, Instant)>,
}
impl Sampler {
    /// `true` once the asked time has been played.
    fn step(&mut self, numbers: &media::Numbers, playing: bool, seconds: u64) -> bool {
        if !playing {
            if self.first.is_some() {
                self.waiting += STEP;
            }
            return self.over(seconds);
        }
        self.playing += STEP;
        if self.playing < WARM_UP {
            return false;
        }
        self.first
            .get_or_insert((numbers.shown, numbers.dropped, Instant::now()));
        self.over(seconds)
    }
    fn over(&self, seconds: u64) -> bool {
        self.first
            .is_some_and(|(_, _, since)| since.elapsed() >= Duration::from_secs(seconds))
    }
}

fn report(mode: &str, numbers: &media::Numbers, sampler: &Sampler) -> String {
    let (shown, dropped, since) =
        sampler
            .first
            .unwrap_or((numbers.shown, numbers.dropped, Instant::now()));
    let time = since.elapsed();
    let (shown, dropped) = (
        numbers.shown.saturating_sub(shown),
        numbers.dropped.saturating_sub(dropped),
    );
    let rate = media::elapsed_rate(shown, time);
    let kind = if numbers.hardware {
        "hardware"
    } else {
        "software"
    };
    let source_rate = if numbers.source_rate > 0.0 {
        format!("{:.2}", numbers.source_rate)
    } else {
        "unknown".into()
    };
    format!(
        "Mode:        {mode}\n\
         Codec:       {}{}\n\
         Resolution:  {} × {}\n\
         Decoder:     {} ({kind})\n\
         Memory:      {}\n\
         Frame rate:  {rate:.2} shown, {source_rate} in the file\n\
         Dropped:     {dropped} of {} frames\n\
         Waiting:     {:.1} of {:.1} s\n{}",
        numbers.codec,
        match (numbers.hdr, numbers.deep) {
            (true, _) => ", HDR",
            (_, true) => ", 10-bit",
            _ => "",
        },
        numbers.width,
        numbers.height,
        numbers.decoder,
        numbers.memory,
        shown + dropped,
        sampler.waiting.as_secs_f64(),
        time.as_secs_f64(),
        serde_json::json!({
            "mode": mode, "codec": numbers.codec, "width": numbers.width, "height": numbers.height,
            "ten_bit": numbers.deep, "hdr": numbers.hdr, "decoder": numbers.decoder,
            "hardware": numbers.hardware, "memory": numbers.memory,
            "source_rate": numbers.source_rate, "frame_rate": (rate * 100.0).round() / 100.0,
            "shown": shown, "dropped": dropped,
            "waiting": (sampler.waiting.as_secs_f64() * 10.0).round() / 10.0, "seconds": (time.as_secs_f64() * 10.0).round() / 10.0,
        })
    )
}

pub fn run(options: Options) -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("tv.screenroom")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let code = Rc::new(Cell::new(1_u8));
    let options = Rc::new(options);
    let result = Rc::clone(&code);
    app.connect_activate(move |app| {
        crate::load_theme();
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Screenroom measurement")
            .default_width(1280)
            .default_height(720)
            .build();
        // The session must be closed before the process ends.
        let hold = app.hold();
        let (options, result) = (Rc::clone(&options), Rc::clone(&result));
        let shown = window.clone();
        glib::MainContext::default().spawn_local(async move {
            let outcome = if std::path::Path::new(&options.target).is_file() {
                file(&shown, &options).await
            } else {
                title(&shown, &options).await
            };
            match outcome {
                Ok(text) => {
                    println!("{text}");
                    result.set(0);
                }
                Err(message) => eprintln!("{message}"),
            }
            shown.close();
            drop(hold);
        });
        window.present();
    });
    app.run_with_args::<&str>(&[]);
    glib::ExitCode::from(code.get())
}

async fn file(window: &adw::ApplicationWindow, options: &Options) -> Result<String, String> {
    media::init().map_err(|_| "GStreamer could not start.")?;
    let media = Media::new().map_err(|name| format!("Missing GStreamer element: {name}"))?;
    let path = std::path::absolute(&options.target).map_err(|_| "The file can’t be read.")?;
    let uri = glib::filename_to_uri(path, None).map_err(|_| "The file can’t be read.")?;
    let stage = gtk::Overlay::new();
    stage.add_css_class("native-player");
    stage.set_child(Some(&media.video));
    window.set_content(Some(&stage));
    window.fullscreen();
    media.pipeline.set_property("mute", !options.sound);
    let bus = media
        .pipeline
        .bus()
        .ok_or("GStreamer has no message bus.")?;
    media
        .load(&uri, None)
        .map_err(|_| "The file can’t be opened.")?;
    let started = Instant::now();
    let mut ready = false;
    let mut sampler = Sampler::default();
    let outcome = loop {
        glib::timeout_future(STEP).await;
        let mut end = None;
        while let Some(message) = bus.pop() {
            media.note(&message);
            match message.view() {
                gst::MessageView::Error(error) => {
                    end = Some(Err(format!("Playback failed: {}", error.error())));
                }
                gst::MessageView::Eos(_) => end = Some(Ok(())),
                gst::MessageView::AsyncDone(_) if !ready => {
                    ready = true;
                    if options.at > 0 {
                        let _ = media.seek(options.at * 1000);
                    }
                    let _ = media.pipeline.set_state(gst::State::Playing);
                }
                _ => {}
            }
        }
        let numbers = media.numbers();
        let playing = ready && numbers.shown > 0;
        if sampler.step(&numbers, playing, options.seconds) {
            end.get_or_insert(Ok(()));
        }
        if !playing && started.elapsed() > START_LIMIT {
            end = Some(Err("No picture appeared in time.".into()));
        }
        if let Some(end) = end {
            break end.map(|()| report("Local file", &numbers, &sampler));
        }
    };
    media.unload();
    outcome
}

/// Finds one title by id or by its exact name.
async fn find(target: String) -> Result<(String, String), String> {
    let client = crate::backend::catalog_client().map_err(|_| "The server isn’t configured.")?;
    let scope = core::SourceLibraryScope::default();
    if uuid::Uuid::parse_str(&target).is_ok() {
        let item = client
            .get_item(target, scope)
            .await
            .map_err(|_| "The title wasn’t found.")?;
        return Ok((item.id, item.title));
    }
    let page = client
        .search(core::SearchRequest {
            query: target.clone(),
            types: Some(core::SearchTypes {
                movie: true,
                series: false,
                episode: true,
            }),
            methods: Some(core::SearchMethods {
                title_only: true,
                text: true,
                fuzzy: false,
                semantic: false,
            }),
            page: Some(core::Page {
                size: 20,
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .map_err(|_| "The title search failed.")?;
    let wanted = target.to_lowercase();
    // A near match would play, and mark progress on, something nobody asked for.
    page.items
        .into_iter()
        .find(|item| item.title.to_lowercase() == wanted)
        .map(|item| (item.id, item.title))
        .ok_or_else(|| "No title has exactly that name.".into())
}

async fn title(window: &adw::ApplicationWindow, options: &Options) -> Result<String, String> {
    let search = crate::backend::runtime().spawn(find(options.target.clone()));
    let (id, name) = search.await.map_err(|_| "The title search failed.")??;
    println!("Title:       {name}");
    let client = crate::backend::client().map_err(|_| "The server isn’t configured.")?;
    let pages = gtk::Stack::new();
    pages.add_named(
        &gtk::Box::new(gtk::Orientation::Vertical, 0),
        Some("catalog"),
    );
    window.set_content(Some(&pages));
    playback::set_quality(options.quality.clone());
    let closing = Rc::new(RefCell::new(Vec::<String>::new()));
    let messages = Rc::clone(&closing);
    let player = Player::open(
        window.upcast_ref(),
        &pages,
        client,
        id,
        &name,
        core::SourceLibraryScope::default(),
        playback::Start {
            beginning: true,
            ..Default::default()
        },
        move |message| messages.borrow_mut().push(message.into()),
    )?;
    player.media().pipeline.set_property("mute", !options.sound);
    let started = Instant::now();
    let mut sampler = Sampler::default();
    let mut moved = options.at == 0;
    let outcome = loop {
        glib::timeout_future(STEP).await;
        if !closing.borrow().is_empty() {
            break Err("Playback ended before the measurement did.".into());
        }
        if let Some(message) = player.failure().filter(|_| started.elapsed() > STEP * 5) {
            break Err(message);
        }
        let numbers = player.media().numbers();
        if !moved && player.playing() && player.media().duration().is_some() {
            moved = true;
            player.seek_to((options.at * 1000) as f64);
        }
        let playing = moved && player.playing() && numbers.shown > 0;
        if sampler.step(&numbers, playing, options.seconds) {
            break Ok(report(&player.mode(), &numbers, &sampler));
        }
        if sampler.first.is_none() && started.elapsed() > START_LIMIT {
            break Err("No picture appeared in time.".into());
        }
    };
    player.close("player_exit");
    // The last message arrives when the server has confirmed the end of the session.
    let ending = Instant::now();
    while closing.borrow().len() < 2 && ending.elapsed() < Duration::from_secs(10) {
        glib::timeout_future(STEP).await;
    }
    if closing.borrow().len() < 2 {
        eprintln!("The server did not confirm that the session closed.");
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &[&str]) -> Option<Result<Options, String>> {
        options(text.iter().map(|part| part.to_string()))
    }

    #[test]
    fn normal_starts_are_left_alone() {
        assert_eq!(read(&[]), None);
        assert_eq!(read(&["--gapplication-service"]), None);
    }

    #[test]
    fn a_measurement_names_its_title_quality_and_time() {
        let found = read(&[
            "--measure",
            "Some title",
            "--quality",
            "1080p",
            "--seconds",
            "5",
            "--at",
            "60",
        ]);
        assert_eq!(
            found,
            Some(Ok(Options {
                target: "Some title".into(),
                quality: core::PlaybackQuality::FullHd,
                seconds: 5,
                at: 60,
                sound: false,
            }))
        );
    }

    #[test]
    fn unclear_measurements_are_refused() {
        for wrong in [
            &["--measure"][..],
            &["--measure", "--quality"],
            &["--measure", "x", "--quality", "8k"],
            &["--measure", "x", "--seconds", "0"],
            &["--measure", "x", "--seconds"],
            &["--measure", "x", "--what", "1"],
        ] {
            assert!(matches!(read(wrong), Some(Err(_))), "{wrong:?}");
        }
    }
}
