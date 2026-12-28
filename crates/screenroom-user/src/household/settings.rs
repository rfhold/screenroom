use screenroom_proto::user::v1::{AccountView, PlaybackDefaults};
use serde_json::{Value, json};
use tonic::Status;

fn language(tag: &str) -> bool {
    if matches!(tag, "" | "auto") {
        return true;
    }
    if tag.len() > 63 || tag.eq_ignore_ascii_case("off") {
        return false;
    }
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    (2..=3).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

pub(super) fn encode(settings: Option<PlaybackDefaults>) -> Result<Value, Status> {
    let s = settings.unwrap_or_default();
    if !language(&s.audio)
        || !(language(&s.subtitles) || s.subtitles == "off")
        || !matches!(s.autoplay.as_str(), "" | "on" | "off")
    {
        return Err(Status::invalid_argument("invalid playback defaults"));
    }
    Ok(
        json!({"audio":s.audio,"subtitles":s.subtitles,"autoplay":s.autoplay,"bitrate_kbps":s.bitrate_kbps}),
    )
}

fn decode(v: Value) -> PlaybackDefaults {
    let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
    PlaybackDefaults {
        audio: text("audio"),
        subtitles: text("subtitles"),
        autoplay: text("autoplay"),
        bitrate_kbps: v["bitrate_kbps"]
            .as_u64()
            .and_then(|b| b.try_into().ok())
            .unwrap_or_default(),
    }
}

pub(super) fn apply(view: &mut AccountView, h: Value, u: Value, d: Value) {
    let h = decode(h);
    let u = decode(u);
    let d = decode(d);
    let mut effective = h.clone();
    for s in [&u, &d] {
        if !s.audio.is_empty() {
            effective.audio.clone_from(&s.audio);
        }
        if !s.subtitles.is_empty() {
            effective.subtitles.clone_from(&s.subtitles);
        }
        if !s.autoplay.is_empty() {
            effective.autoplay.clone_from(&s.autoplay);
        }
        if s.bitrate_kbps > 0 {
            effective.bitrate_kbps = s.bitrate_kbps;
        }
    }
    view.household_defaults = Some(h);
    view.user_defaults = Some(u);
    view.device_defaults = Some(d);
    view.effective = Some(effective);
}
