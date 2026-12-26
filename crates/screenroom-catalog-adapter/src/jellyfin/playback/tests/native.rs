use super::*;

fn support(hdr: bool) -> NativeSupport {
    NativeSupport::new(
        ["h264", "hevc", "av1", "vp9"]
            .into_iter()
            .map(|codec| {
                VideoSupport::new(codec, 4096, 2304, if codec == "h264" { 8 } else { 10 }).unwrap()
            })
            .collect(),
        ["aac", "eac3", "bogus&x=1"],
        ["mp4", "mkv", "exe"],
        hdr,
    )
}
fn native_caps(hdr: bool) -> ClientCapabilities {
    ClientCapabilities {
        native: Some(support(hdr)),
        ..caps()
    }
}
fn film(container: &str, video: Value) -> Value {
    let mut stream = json!({"Type":"Video","Index":0,"Codec":"hevc","Width":3840,"Height":2160,
        "BitDepth":10,"PixelFormat":"yuv420p10le","VideoRange":"SDR","VideoRangeType":"SDR"});
    for (key, value) in video.as_object().unwrap() {
        stream[key] = value.clone();
    }
    json!({"Id":"source","Protocol":"File","Container":container,"Path":format!("/private/film.{container}"),
        "SupportsDirectPlay":true,"SupportsDirectStream":true,"SupportsTranscoding":true,
        "DefaultAudioStreamIndex":1,
        "MediaStreams":[stream,{"Type":"Audio","Index":1,"Codec":"eac3","Channels":6},
            {"Type":"Audio","Index":2,"Codec":"dts","Channels":6}]})
}
fn hls(mut source: Value, codecs: &str, reasons: &str) -> Value {
    source["SupportsDirectPlay"] = json!(false);
    source["TranscodingUrl"] = json!(format!(
        "/videos/item/master.m3u8?MediaSourceId=source&PlaySessionId=play&VideoCodec={codecs}&AudioCodec=aac&TranscodeReasons={reasons}"
    ));
    source
}
fn item(source: &Value) -> String {
    json!({"Id":"item","Type":"Movie","MediaSources":[source]}).to_string()
}
async fn negotiate(
    discovered: Value,
    answered: Value,
    capabilities: ClientCapabilities,
    quality: Option<Quality>,
) -> (Result<NegotiatedPlayback>, Value) {
    let (p, requests, task) = provider(
        vec![reply(item(&discovered)), reply(negotiation(answered))],
        1000,
    )
    .await;
    let result = p
        .negotiate(
            &auth(),
            NegotiationRequest {
                item_id: "item",
                capabilities,
                position: Milliseconds::ZERO,
                selection: None,
                quality,
            },
        )
        .await;
    task.await.unwrap();
    let request = requests.lock().unwrap()[1].clone();
    let body = request.split_once("\r\n\r\n").unwrap().1;
    (result, serde_json::from_str(body).unwrap())
}

#[tokio::test]
async fn original_4k_hevc_plays_directly_from_its_own_container() {
    for (container, mime) in [("mkv", "video/x-matroska"), ("mp4", "video/mp4")] {
        let source = film(container, json!({}));
        let (result, body) = negotiate(
            source.clone(),
            source,
            native_caps(false),
            Some(Quality::Auto),
        )
        .await;
        let result = result.unwrap();
        assert_eq!(result.method, PlaybackMethod::DirectPlay);
        assert_eq!(result.mime_type, mime);
        assert_eq!(result.source_size, Some((3840, 2160)));
        assert!(
            result
                .resource
                .url
                .path()
                .ends_with(&format!("/stream.{container}"))
        );
        assert_eq!(result.resource.kind(), ResourceKind::DirectMedia);
        assert_eq!(body["EnableDirectPlay"], true);
        assert!(body["MaxStreamingBitrate"].as_u64().unwrap() > 100_000_000);
        assert!(!body.to_string().contains("bogus"));
    }
}

#[tokio::test]
async fn older_clients_and_unasked_qualities_keep_the_conservative_request() {
    let (result, body) = negotiate(source(), source(), caps(), None).await;
    let result = result.unwrap();
    assert_eq!(result.method, PlaybackMethod::DirectPlay);
    assert_eq!(result.quality, None);
    assert_eq!(body["DeviceProfile"], caps().device_profile());
    assert_eq!(body["MaxStreamingBitrate"], 20_000_000);
}

#[tokio::test]
async fn unsupported_video_is_converted_instead_of_sent() {
    for change in [
        json!({"BitDepth":12}),
        json!({"Width":7680,"Height":4320}),
        json!({"Codec":"mpeg2video"}),
        json!({"PixelFormat":"yuv444p10le"}),
        json!({"IsInterlaced":true}),
        json!({"VideoRange":"HDR","VideoRangeType":"HDR10"}),
        json!({"VideoRange":"HDR","VideoRangeType":"DOVI"}),
        json!({"Width":null}),
    ] {
        let source = film("mkv", change.clone());
        let (result, body) = negotiate(
            source.clone(),
            hls(source, "h264", ""),
            native_caps(false),
            Some(Quality::Auto),
        )
        .await;
        assert_eq!(
            result.unwrap().method,
            PlaybackMethod::Transcode,
            "{change}"
        );
        assert_eq!(body["EnableDirectPlay"], false);
        assert_eq!(body["AllowVideoStreamCopy"], false);
        assert_eq!(body["DeviceProfile"]["DirectPlayProfiles"], json!([]));
    }
}

#[tokio::test]
async fn hdr_is_direct_only_for_a_client_that_can_show_it() {
    let source = film("mkv", json!({"VideoRange":"HDR","VideoRangeType":"HDR10"}));
    let (result, _) = negotiate(
        source.clone(),
        source,
        native_caps(true),
        Some(Quality::Original),
    )
    .await;
    assert_eq!(result.unwrap().method, PlaybackMethod::DirectPlay);
}

#[tokio::test]
async fn fixed_qualities_convert_to_the_asked_size() {
    for (quality, height, bitrate) in [
        (Quality::UltraHd, "2160", 40_000_000),
        (Quality::FullHd, "1080", 20_000_000),
        (Quality::Hd, "720", 8_000_000),
    ] {
        let source = film("mkv", json!({}));
        let (result, body) = negotiate(
            source.clone(),
            hls(source, "h264", "ContainerBitrateExceedsLimit"),
            native_caps(false),
            Some(quality),
        )
        .await;
        let result = result.unwrap();
        assert_eq!(result.method, PlaybackMethod::Transcode);
        assert_eq!(result.quality, Some(quality));
        assert_eq!(body["MaxStreamingBitrate"], bitrate);
        assert!(
            body["DeviceProfile"]["CodecProfiles"][0]["Conditions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["Property"] == "Height" && c["Value"] == height)
        );
    }
}

#[tokio::test]
async fn an_undecodable_soundtrack_copies_the_video() {
    let mut source = film("mkv", json!({}));
    source["DefaultAudioStreamIndex"] = json!(2);
    let (result, body) = negotiate(
        source.clone(),
        hls(source, "hevc,h264", "AudioCodecNotSupported"),
        native_caps(false),
        Some(Quality::Auto),
    )
    .await;
    assert_eq!(result.unwrap().method, PlaybackMethod::DirectStream);
    assert_eq!(body["AllowVideoStreamCopy"], true);
    assert_eq!(
        body["DeviceProfile"]["TranscodingProfiles"][0]["VideoCodec"],
        "hevc,h264"
    );
}

#[tokio::test]
async fn a_forced_conversion_never_repeats_the_original() {
    let source = film("mkv", json!({}));
    let (p, requests, task) = provider(
        vec![
            reply(item(&source)),
            reply(negotiation(hls(source, "h264", ""))),
        ],
        1000,
    )
    .await;
    let result = p
        .compatible_transcode(
            &auth(),
            NegotiationRequest {
                item_id: "item",
                capabilities: native_caps(false),
                position: Milliseconds::parse_decimal("120000").unwrap(),
                selection: None,
                quality: Some(Quality::Original),
            },
            NegotiationBudget::default().reserve_compatible().unwrap(),
        )
        .await
        .unwrap();
    task.await.unwrap();
    assert_eq!(result.method, PlaybackMethod::Transcode);
    assert_eq!(result.start_position.decimal(), "120000");
    assert!(requests.lock().unwrap()[1].contains("\"EnableDirectPlay\":false"));
}

#[test]
fn only_the_three_planned_containers_are_direct_media() {
    let admin = LiveJellyfin::from_api_key(
        super::super::super::ConnectionConfig {
            source_key: "test".into(),
            base_url: "http://127.0.0.1:9/jellyfin/".into(),
            timeout_ms: 100,
            max_response_bytes: 1024,
        },
        ApiKey::new("test-owned-admin-key".into()).unwrap(),
    )
    .unwrap();
    let adapter = test_adapter(&admin, 100);
    let base = adapter.base_directory().unwrap();
    for name in ["stream.mkv", "stream.webm", "stream.mp4"] {
        assert_eq!(
            adapter
                .resource(&scope(), &base, &format!("Videos/item/{name}"), 0)
                .unwrap()
                .kind(),
            ResourceKind::DirectMedia
        );
    }
    for path in ["Videos/item/stream.avi", "Videos/item/source/stream.mkv"] {
        assert!(adapter.resource(&scope(), &base, path, 0).is_err());
    }
}
