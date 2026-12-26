use super::negotiation::{SourceDto, StreamDto};
use super::*;

/// HTTP range containers a native demuxer reads without a remux.
const CONTAINERS: [(&str, &str); 3] = [
    ("mp4", "video/mp4"),
    ("mkv", "video/x-matroska"),
    ("webm", "video/webm"),
];
const VIDEO_CODECS: [&str; 4] = ["h264", "hevc", "av1", "vp9"];
const AUDIO_CODECS: [&str; 12] = [
    "aac",
    "ac3",
    "eac3",
    "dts",
    "truehd",
    "flac",
    "alac",
    "opus",
    "vorbis",
    "mp3",
    "pcm_s16le",
    "pcm_s24le",
];
/// Above any disc bitrate, so the original file is never refused for its size alone.
const ORIGINAL_BITRATE: u32 = 400_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Auto,
    Original,
    UltraHd,
    FullHd,
    Hd,
}
impl Quality {
    fn fixed(self) -> bool {
        matches!(self, Self::UltraHd | Self::FullHd | Self::Hd)
    }
    fn limits(self) -> Conversion {
        let (width, height, bitrate, level) = match self {
            Self::Original | Self::UltraHd => (3840, 2160, 40_000_000, 52),
            Self::Auto | Self::FullHd => (1920, 1080, 20_000_000, 42),
            Self::Hd => (1280, 720, 8_000_000, 41),
        };
        Conversion {
            width,
            height,
            bitrate,
            level,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoSupport {
    codec: &'static str,
    max_width: u32,
    max_height: u32,
    max_bit_depth: u32,
}
impl VideoSupport {
    /// `None` for a codec this server cannot reason about.
    pub fn new(codec: &str, max_width: u32, max_height: u32, max_bit_depth: u32) -> Option<Self> {
        VIDEO_CODECS
            .into_iter()
            .find(|known| *known == codec)
            .filter(|_| max_width > 0 && max_height > 0 && max_bit_depth >= 8)
            .map(|codec| Self {
                codec,
                max_width,
                max_height,
                max_bit_depth,
            })
    }
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeSupport {
    video: Vec<VideoSupport>,
    audio: Vec<&'static str>,
    containers: Vec<&'static str>,
    hdr: bool,
}
impl NativeSupport {
    /// Unknown audio and container names are dropped, never echoed to the provider.
    pub fn new<'a>(
        video: Vec<VideoSupport>,
        audio: impl IntoIterator<Item = &'a str>,
        containers: impl IntoIterator<Item = &'a str>,
        hdr: bool,
    ) -> Self {
        let mut known_audio: Vec<_> = audio
            .into_iter()
            .filter_map(|name| AUDIO_CODECS.into_iter().find(|known| *known == name))
            .collect();
        known_audio.sort_unstable();
        known_audio.dedup();
        let mut known_containers: Vec<_> = containers
            .into_iter()
            .filter_map(|name| CONTAINERS.into_iter().find(|(known, _)| *known == name))
            .map(|(known, _)| known)
            .collect();
        known_containers.sort_unstable();
        known_containers.dedup();
        Self {
            video,
            audio: known_audio,
            containers: known_containers,
            hdr,
        }
    }
    fn plays_video(&self, source: &SourceDto) -> bool {
        let mut streams = source.streams("Video");
        let (Some(stream), None) = (streams.next(), streams.next()) else {
            return false;
        };
        let Some(support) = self
            .video
            .iter()
            .find(|support| stream.codec.as_deref() == Some(support.codec))
        else {
            return false;
        };
        let (Some(width), Some(height)) = (stream.width, stream.height) else {
            return false;
        };
        width <= support.max_width
            && height <= support.max_height
            && stream.bit_depth.unwrap_or(8) <= support.max_bit_depth
            && !stream.is_interlaced
            && stream
                .pixel_format
                .as_deref()
                .is_none_or(|format| format.starts_with("yuv420p") || format == "yuvj420p")
            && match stream.range() {
                Range::Standard => true,
                Range::High => self.hdr,
                Range::Unsupported => false,
            }
    }
    fn container(&self, source: &SourceDto) -> Option<(&'static str, &'static str)> {
        let names = source.container.as_deref()?.to_ascii_lowercase();
        let extension = source
            .path
            .as_deref()
            .and_then(|path| path.rsplit(['/', '\\']).next())
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, extension)| extension.to_ascii_lowercase());
        CONTAINERS.into_iter().find(|(container, _)| {
            self.containers.contains(container)
                && names.split(',').any(|name| name == *container)
                && extension.as_deref().is_none_or(|e| e == *container)
        })
    }
    /// The player selects embedded audio itself, so any decodable choice stays direct.
    fn plays_audio(&self, source: &SourceDto, selected: Option<i32>) -> bool {
        let selected = selected.or(source.default_audio_stream_index);
        source
            .streams("Audio")
            .filter(|stream| selected.is_none_or(|index| stream.index == index))
            .all(|stream| {
                stream
                    .codec
                    .as_deref()
                    .is_some_and(|codec| self.audio.contains(&codec))
            })
            && source.streams("Audio").all(|stream| !stream.is_external)
    }
    fn conversion(&self, quality: Quality) -> Option<Conversion> {
        let h264 = self.video.iter().find(|video| video.codec == "h264")?;
        let wanted = quality.limits();
        Some(Conversion {
            width: wanted.width.min(h264.max_width),
            height: wanted.height.min(h264.max_height),
            ..wanted
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Range {
    Standard,
    High,
    Unsupported,
}
impl StreamDto {
    pub(super) fn range(&self) -> Range {
        match (
            self.video_range_type.as_deref(),
            self.video_range.as_deref(),
        ) {
            // The base layer is ordinary SDR or HDR10 video that any decoder shows correctly.
            (Some("SDR" | "DOVIWithSDR"), _) => Range::Standard,
            (
                Some(
                    "HDR10"
                    | "HDR10Plus"
                    | "HLG"
                    | "DOVIWithHDR10"
                    | "DOVIWithHDR10Plus"
                    | "DOVIWithHLG"
                    | "DOVIWithEL"
                    | "DOVIWithELHDR10Plus",
                ),
                _,
            ) => Range::High,
            (None | Some("Unknown"), Some("SDR")) => Range::Standard,
            (None | Some("Unknown"), None | Some("Unknown"))
                if self.bit_depth.is_none_or(|depth| depth <= 8) =>
            {
                Range::Standard
            }
            _ => Range::Unsupported,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Conversion {
    width: u32,
    height: u32,
    bitrate: u32,
    level: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Plan {
    /// The original file by HTTP range.
    Direct {
        extension: &'static str,
        mime_type: &'static str,
        fallback: Conversion,
    },
    /// The original video in HLS; only audio or the container changes.
    Copy {
        fallback: Conversion,
    },
    Convert(Conversion),
}
impl Plan {
    /// `None` keeps the conservative negotiation used before native support existed.
    pub(super) fn choose(
        native: Option<&NativeSupport>,
        quality: Option<Quality>,
        source: &SourceDto,
        audio: Option<i32>,
        convert: bool,
    ) -> Option<Self> {
        let wanted = quality.unwrap_or(Quality::Auto);
        let Some(native) = native else {
            // Without confirmed limits, stay within the conservative level and size.
            return wanted.fixed().then(|| {
                let limits = wanted.limits();
                Self::Convert(if wanted == Quality::Hd {
                    limits
                } else {
                    Conversion {
                        level: 41,
                        ..Quality::FullHd.limits()
                    }
                })
            });
        };
        let fallback = native
            .conversion(wanted)
            .unwrap_or_else(|| Quality::Auto.limits());
        if convert || wanted.fixed() || !native.plays_video(source) {
            return Some(Self::Convert(fallback));
        }
        if let Some((extension, mime_type)) = native
            .container(source)
            .filter(|_| native.plays_audio(source, audio))
        {
            return Some(Self::Direct {
                extension,
                mime_type,
                fallback,
            });
        }
        let copyable = source.streams("Video").all(|stream| {
            matches!(stream.codec.as_deref(), Some("h264" | "hevc"))
                // Rewritten playlists admit SDR renditions only.
                && stream.range() == Range::Standard
        });
        Some(if copyable {
            Self::Copy { fallback }
        } else {
            Self::Convert(fallback)
        })
    }
    pub(super) fn rank(self) -> u8 {
        match self {
            Self::Direct { .. } => 0,
            Self::Copy { .. } => 1,
            Self::Convert(_) => 2,
        }
    }
    pub(super) fn converts(self) -> bool {
        matches!(self, Self::Convert(_))
    }
    pub(super) fn bitrate(self) -> u32 {
        match self {
            Self::Convert(limits) => limits.bitrate,
            _ => ORIGINAL_BITRATE,
        }
    }
    fn limits(self) -> Conversion {
        match self {
            Self::Direct { fallback, .. } | Self::Copy { fallback } => fallback,
            Self::Convert(limits) => limits,
        }
    }
    pub(super) fn device_profile(
        self,
        native: Option<&NativeSupport>,
        source: &SourceDto,
        webvtt: bool,
    ) -> Value {
        let limits = self.limits();
        let condition = |property: &str, value: String| json!({"Condition":"LessThanEqual","Property":property,"Value":value,"IsRequired":false});
        let size = || {
            vec![
                condition("Width", limits.width.to_string()),
                condition("Height", limits.height.to_string()),
            ]
        };
        let codec = source
            .streams("Video")
            .next()
            .and_then(|stream| stream.codec.as_deref());
        let copies_hevc = !self.converts()
            && codec == Some("hevc")
            && source
                .streams("Video")
                .all(|stream| stream.range() == Range::Standard);
        let mut direct = Vec::new();
        let mut codecs = Vec::new();
        if let (Self::Direct { extension, .. }, Some(native)) = (self, native) {
            direct.push(json!({"Container":extension,"Type":"Video",
                "VideoCodec":native.video.iter().map(|v| v.codec).collect::<Vec<_>>().join(","),
                "AudioCodec":native.audio.join(",")}));
        }
        // An original H.264 file keeps its confirmed limits; a conversion gets the asked size.
        let mut h264 = vec![
            condition("VideoBitDepth", "8".into()),
            condition("VideoLevel", limits.level.to_string()),
            json!({"Condition":"Equals","Property":"IsInterlaced","Value":"false","IsRequired":false}),
        ];
        if self.converts() {
            h264.extend(size());
        }
        codecs.push(json!({"Type":"Video","Codec":"h264","Conditions":h264}));
        let mut conditions = size();
        conditions.push(condition("VideoBitrate", limits.bitrate.to_string()));
        let mut subtitles: Vec<_> = ["ass", "ssa", "pgssub", "dvdsub", "dvbsub"]
            .into_iter()
            .map(|format| json!({"Format":format,"Method":"Encode"}))
            .collect();
        if webvtt {
            subtitles.push(json!({"Format":"vtt","Method":"External"}));
        }
        json!({"Name":"Screenroom native","MaxStreamingBitrate":self.bitrate(),
            "DirectPlayProfiles":direct,
            "TranscodingProfiles":[{"Container":"ts","Type":"Video",
                "VideoCodec":if copies_hevc { "hevc,h264" } else { "h264" },"AudioCodec":"aac",
                "Protocol":"hls","Context":"Streaming","MaxAudioChannels":"2","MinSegments":2,
                "BreakOnNonKeyFrames":false,"CopyTimestamps":false,"Conditions":conditions}],
            "CodecProfiles":codecs,"SubtitleProfiles":subtitles})
    }
    /// Classifies what the provider agreed to, never more than was planned.
    pub(super) fn method(self, source: &SourceDto, planned: &SourceDto) -> Option<PlaybackMethod> {
        if matches!(self, Self::Direct { .. }) && source.supports_direct_play {
            return Some(PlaybackMethod::DirectPlay);
        }
        if !source.supports_transcoding {
            return None;
        }
        let query = source.transcoding_url.as_deref()?.split_once('?')?.1;
        let mut parsed = Url::parse("http://localhost/").ok()?;
        parsed.set_query(Some(query));
        let value = |name: &str| {
            parsed
                .query_pairs()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.into_owned())
        };
        let codecs = value("VideoCodec")?;
        let original = planned
            .streams("Video")
            .next()
            .and_then(|stream| stream.codec.as_deref());
        let first = codecs.split(',').next();
        let video_changes = value("TranscodeReasons").is_some_and(|reasons| {
            reasons.split(',').any(|reason| {
                reason.starts_with("Video")
                    || matches!(
                        reason,
                        "ContainerBitrateExceedsLimit"
                            | "InterlacedVideoNotSupported"
                            | "AnamorphicVideoNotSupported"
                            | "RefFramesNotSupported"
                    )
            })
        });
        if codecs == "copy" && !self.converts()
            || (!self.converts() && first.is_some() && first == original && !video_changes)
        {
            Some(PlaybackMethod::DirectStream)
        } else if codecs.split(',').any(|codec| codec == "h264") {
            Some(PlaybackMethod::Transcode)
        } else {
            None
        }
    }
}
