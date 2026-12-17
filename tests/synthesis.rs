mod common;

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use common::{Fake, RECORDED_WORDS, recorded_audio, recording, start, temp_dir, texts};
use edge_tts::{
    AudioInfo, Boundary, BoundaryKind, EdgeTTS, Error, SEC_MS_GEC_VERSION, SynthesisOptions,
    TRUSTED_CLIENT_TOKEN, WEBM_24KHZ_16BIT_MONO_OPUS,
};

const RECORDED_SRT: &str = "1\n00:00:00,050 --> 00:00:02,013\nHello, world.\n\n\
                            2\n00:00:02,013 --> 00:00:03,913\nIs this a test?\n\n\
                            3\n00:00:03,913 --> 00:00:05,400\nYes!\n";

fn options() -> SynthesisOptions {
    SynthesisOptions::default()
}

#[tokio::test]
async fn synthesize_keeps_the_audio_of_every_binary_frame() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    tts.synthesize(&recording().text, "en-US-AriaNeural", options())
        .await
        .unwrap();
    assert_eq!(tts.audio().unwrap(), recorded_audio(&service.frames));
}

#[tokio::test]
async fn synthesize_collects_the_word_boundaries() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    tts.synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    let words = tts.word_boundaries();
    assert_eq!(texts(words), RECORDED_WORDS);
    let first = Boundary {
        kind: BoundaryKind::Word,
        offset: 500_000,
        duration: 4_500_000,
        text: "Hello".into(),
    };
    assert_eq!(words[0], first);
    assert_eq!(words[0].start(), Duration::from_millis(50));
    assert_eq!(words[0].end(), Duration::from_millis(500));
}

#[tokio::test]
async fn connects_with_the_token_the_signature_and_edge_headers() {
    let service = start(Fake::default()).await;
    service
        .client()
        .synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    let c = service.connection(0);
    assert_eq!(c.query["Ocp-Apim-Subscription-Key"], TRUSTED_CLIENT_TOKEN);
    let gec = &c.query["Sec-MS-GEC"];
    assert!(
        gec.len() == 64
            && gec
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase())
    );
    assert_eq!(c.query["Sec-MS-GEC-Version"], SEC_MS_GEC_VERSION);
    assert!(!c.query["ConnectionId"].is_empty());
    assert!(c.headers["user-agent"].contains("Edg/"), "{:?}", c.headers);
    assert!(c.headers["origin"].starts_with("chrome-extension://"));
}

#[tokio::test]
async fn sends_the_config_then_the_escaped_ssml_with_the_prosody() {
    let service = start(Fake::default()).await;
    let prosody = SynthesisOptions::new()
        .pitch("+5Hz")
        .rate(10)
        .volume("-20%");
    service
        .client()
        .synthesize(r#"a < b & "c""#, "es-CO-SalomeNeural", prosody)
        .await
        .unwrap();
    let messages = service.connection(0).messages;
    let (config, ssml) = (&messages[0], &messages[1]);
    for want in [
        "Path:speech.config",
        r#""outputFormat":"audio-24khz-48kbitrate-mono-mp3""#,
        r#""sentenceBoundaryEnabled":true"#,
    ] {
        assert!(config.contains(want), "config lacks {want}:\n{config}");
    }
    for want in [
        "Path:ssml",
        r#"<voice name="es-CO-SalomeNeural">"#,
        r#"<prosody pitch="+5Hz" rate="+10%" volume="-20%">"#,
        "a &lt; b &amp; &quot;c&quot;",
    ] {
        assert!(ssml.contains(want), "ssml lacks {want}:\n{ssml}");
    }
}

#[tokio::test]
async fn passes_the_output_format_and_names_the_file_after_it() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    let webm = SynthesisOptions::new().output_format(WEBM_24KHZ_16BIT_MONO_OPUS);
    tts.synthesize("hi", "en-US-AriaNeural", webm)
        .await
        .unwrap();
    assert!(
        service.connection(0).messages[0]
            .contains(r#""outputFormat":"webm-24khz-16bit-mono-opus""#)
    );

    let base = temp_dir("output-format").join("out");
    let path = tts.to_file(&base).unwrap();
    assert_eq!(path, base.with_extension("webm"));
    assert_eq!(
        std::fs::read(path).unwrap(),
        recorded_audio(&service.frames)
    );
}

#[tokio::test]
async fn exports_base64_and_audio_info() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    tts.synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    assert_eq!(
        tts.to_base64().unwrap(),
        STANDARD.encode(recorded_audio(&service.frames))
    );
    // NOTE: 736 bytes at 48 kbit/s.
    let want = AudioInfo {
        size: 736,
        format: "mp3".into(),
        estimated_duration: Duration::from_nanos(122_666_666),
    };
    assert_eq!(tts.audio_info().unwrap(), want);
}

#[tokio::test]
async fn starts_from_scratch_on_every_synthesis() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    for _ in 0..2 {
        tts.synthesize("hi", "en-US-AriaNeural", options())
            .await
            .unwrap();
    }
    assert_eq!(tts.audio().unwrap().len(), 736);
    assert_eq!(tts.word_boundaries().len(), RECORDED_WORDS.len());
}

#[tokio::test]
async fn streams_the_same_audio() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    let mut streamed = Vec::new();
    let mut stream = tts.synthesize_stream("hi", "en-US-AriaNeural", options());
    while let Some(chunk) = stream.next().await {
        streamed.extend(chunk.unwrap());
    }
    drop(stream);
    assert_eq!(streamed, recorded_audio(&service.frames));
    assert_eq!(tts.audio().unwrap().len(), 736);
    assert_eq!(texts(tts.word_boundaries()), RECORDED_WORDS);
}

#[tokio::test]
async fn dropping_the_stream_stops_it() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    let mut stream = tts.synthesize_stream("hi", "en-US-AriaNeural", options());
    assert!(stream.next().await.unwrap().is_ok());
    drop(stream);
    tts.synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    assert_eq!(tts.audio().unwrap().len(), 736);
}

#[tokio::test]
async fn rejects_when_the_handshake_is_refused() {
    let service = start(Fake {
        handshake_status: Some(500),
        ..Fake::default()
    })
    .await;
    let err = service
        .client()
        .synthesize("hi", "v", options())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Handshake { status: 500 }), "{err:?}");
    assert_eq!(
        err.to_string(),
        "the service refused the connection (HTTP 500)"
    );
}

#[tokio::test]
async fn rejects_an_invalid_pitch_rate_or_volume_without_connecting() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    let cases = [
        ("invalid pitch", SynthesisOptions::new().pitch("loud")),
        ("invalid rate", SynthesisOptions::new().rate("fast")),
        ("invalid volume", SynthesisOptions::new().volume("500%")),
    ];
    for (want, options) in cases {
        let err = tts.synthesize("hi", "v", options).await.unwrap_err();
        assert!(matches!(err, Error::InvalidOption(_)), "{err:?}");
        assert!(err.to_string().contains(want), "{err}");
    }
    assert_eq!(service.connections(), 0);
}

#[tokio::test]
async fn reports_the_voice_that_cannot_read_the_text() {
    let mut frames: Vec<_> = recording()
        .frames
        .into_iter()
        .filter(|f| f.text.is_some())
        .collect();
    // NOTE: one empty audio frame, as the service sends for an unreadable text.
    let empty = common::Frame {
        text: None,
        binary: STANDARD.encode(b"\x00\x0cPath:audio\r\n"),
    };
    frames.insert(0, empty);
    let service = start(Fake {
        frames: Some(frames),
        ..Fake::default()
    })
    .await;
    let err = service
        .client()
        .synthesize("这是一个测试", "en-US-AriaNeural", options())
        .await;
    assert!(matches!(err, Err(Error::EmptyAudio)), "{err:?}");
}

#[tokio::test]
async fn rejects_an_empty_text_without_connecting() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    for text in ["", "  \n\t "] {
        let err = tts.synthesize(text, "en-US-AriaNeural", options()).await;
        assert!(matches!(err, Err(Error::EmptyText)), "{err:?}");
    }
    assert!(matches!(
        tts.generate("", "v", options()).await,
        Err(Error::EmptyText)
    ));
    assert_eq!(service.connections(), 0);
}

#[tokio::test]
async fn reports_the_reason_the_service_gives_for_refusing() {
    let reason = "Unsupported voice xx-XX-NobodyNeural.";
    let service = start(Fake {
        close: Some((1007, reason)),
        ..Fake::default()
    })
    .await;
    let err = service
        .client()
        .synthesize("hi", "xx-XX-NobodyNeural", options())
        .await
        .unwrap_err();
    assert!(
        matches!(&err, Error::Refused { code: 1007, reason: r } if r == reason),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        "the service refused the request: Unsupported voice xx-XX-NobodyNeural."
    );
}

#[tokio::test]
async fn treats_a_normal_close_as_the_end() {
    let frames = recording()
        .frames
        .into_iter()
        .filter(|f| {
            !f.text
                .as_deref()
                .unwrap_or_default()
                .contains("Path:turn.end")
        })
        .collect();
    let fake = Fake {
        frames: Some(frames),
        end_with_close: true,
        ..Fake::default()
    };
    let service = start(fake).await;
    let mut tts = service.client();
    tts.synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    assert_eq!(tts.audio().unwrap().len(), 736);
}

#[tokio::test]
async fn reports_a_connection_that_drops() {
    let service = start(Fake {
        drop: true,
        ..Fake::default()
    })
    .await;
    let err = service
        .client()
        .synthesize("hi", "en-US-AriaNeural", options())
        .await;
    assert!(matches!(err, Err(Error::Closed)), "{err:?}");
}

#[tokio::test]
async fn times_out_when_the_service_is_silent() {
    let service = start(Fake {
        silent: true,
        ..Fake::default()
    })
    .await;
    let mut tts = service
        .builder()
        .timeout(Duration::from_millis(100))
        .build();
    let err = tts
        .synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Timeout(_)), "{err:?}");
    assert_eq!(err.to_string(), "no response from the service for 100ms");
}

#[tokio::test]
async fn stops_when_the_call_is_dropped() {
    let service = start(Fake {
        silent: true,
        ..Fake::default()
    })
    .await;
    let mut tts = service.client();
    let call = tts.synthesize("hi", "en-US-AriaNeural", options());
    assert!(
        tokio::time::timeout(Duration::from_millis(100), call)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn errors_before_any_synthesis() {
    let tts = EdgeTTS::new();
    assert!(matches!(tts.audio(), Err(Error::NoAudio)));
    assert!(matches!(tts.to_file("never"), Err(Error::NoAudio)));
    let path = temp_dir("no-metadata").join("m.json");
    assert!(matches!(tts.save_metadata(path), Err(Error::NoMetadata)));
}

#[tokio::test]
async fn saves_the_metadata_as_json() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    tts.synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    let path = temp_dir("metadata").join("meta.json");
    tts.save_metadata(&path).unwrap();
    let json = std::fs::read_to_string(path).unwrap();
    assert!(
        json.starts_with(
            "[\n    {\n        \"type\": \"WordBoundary\",\n        \"offset\": 500000,\n        \
             \"duration\": 4500000,\n        \"text\": \"Hello\"\n    },"
        ),
        "{json}"
    );
    let saved: Vec<Boundary> = serde_json::from_str(&json).unwrap();
    assert_eq!(saved, tts.word_boundaries());
}

#[tokio::test]
async fn collects_the_sentence_boundaries_and_writes_subtitles() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    tts.synthesize(&recording().text, "en-US-AriaNeural", options())
        .await
        .unwrap();
    assert_eq!(
        texts(tts.sentence_boundaries()),
        ["Hello, world.", "Is this a test?", "Yes!"]
    );
    assert_eq!(texts(tts.word_boundaries()), RECORDED_WORDS);
    assert_eq!(tts.to_srt(), RECORDED_SRT);
    assert!(
        tts.to_vtt()
            .starts_with("WEBVTT\n\n00:00:00.050 --> 00:00:02.013\nHello, world.\n")
    );
}

#[tokio::test]
async fn generate_returns_everything_without_touching_the_client() {
    let service = start(Fake::default()).await;
    let tts = service.client();
    let webm = SynthesisOptions::new().output_format(WEBM_24KHZ_16BIT_MONO_OPUS);
    let result = tts
        .generate(&recording().text, "en-US-AriaNeural", webm)
        .await
        .unwrap();
    assert_eq!(result.audio, recorded_audio(&service.frames));
    assert_eq!(result.format, "webm");
    assert_eq!(result.output_format, WEBM_24KHZ_16BIT_MONO_OPUS);
    assert_eq!(result.sentence_boundaries.len(), 3);
    assert_eq!(texts(&result.word_boundaries), RECORDED_WORDS);
    assert_eq!(result.to_srt(), RECORDED_SRT);
    assert_eq!(result.duration, Duration::from_nanos(122_666_666));

    let path = result.to_file(temp_dir("generate").join("gen")).unwrap();
    assert!(path.ends_with("gen.webm"), "{path:?}");
    assert!(matches!(tts.audio(), Err(Error::NoAudio)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn generate_runs_concurrently() {
    let service = start(Fake::default()).await;
    let tts = Arc::new(service.client());
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let tts = tts.clone();
            tokio::spawn(async move { tts.generate("hi", "en-US-AriaNeural", options()).await })
        })
        .collect();
    for task in tasks {
        assert_eq!(task.await.unwrap().unwrap().audio.len(), 736);
    }
    assert_eq!(service.connections(), 8);
}

#[tokio::test]
async fn does_not_repeat_the_extension_of_the_file() {
    let service = start(Fake::default()).await;
    let mut tts = service.client();
    tts.synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    let want = temp_dir("extension").join("speech.mp3");
    assert_eq!(tts.to_file(&want).unwrap(), want);
    assert!(want.exists());
}

#[tokio::test]
async fn uses_the_client_options() {
    let service = start(Fake::default()).await;
    let mut tts = EdgeTTS::builder()
        .wss_url(&service.ws_url)
        .sec_ms_gec_version("1-999.0.0.0")
        .header("X-Test", "yes")
        .header("User-Agent", "custom")
        .timeout(Duration::from_secs(5))
        .build();
    tts.synthesize("hi", "en-US-AriaNeural", options())
        .await
        .unwrap();
    let c = service.connection(0);
    assert_eq!(c.query["Sec-MS-GEC-Version"], "1-999.0.0.0");
    assert_eq!(c.headers["x-test"], "yes");
    assert_eq!(c.headers["user-agent"], "custom");
}

#[tokio::test]
async fn rejects_an_invalid_header_without_connecting() {
    let service = start(Fake::default()).await;
    let mut tts = service.builder().header("Bad Header", "x").build();
    let err = tts.synthesize("hi", "en-US-AriaNeural", options()).await;
    assert!(matches!(err, Err(Error::InvalidOption(_))), "{err:?}");
    assert_eq!(service.connections(), 0);
}
