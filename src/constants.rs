/// The token Edge sends to the read aloud service.
pub const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";

pub const BASE_URL: &str = "https://speech.platform.bing.com/consumer/speech/synthesize/readaloud";
// NOTE: the token goes as Ocp-Apim-Subscription-Key here; Edge user agents only.
pub const WSS_URL: &str = "wss://api.msedgeservices.com/tts/cognitiveservices/websocket/v1";
pub const VOICES_URL: &str =
    "https://speech.platform.bing.com/consumer/speech/synthesize/readaloud/voices/list";

pub const CHROMIUM_FULL_VERSION: &str = "155.0.0.0";
pub const CHROMIUM_MAJOR_VERSION: &str = "155";
pub const SEC_MS_GEC_VERSION: &str = "1-155.0.4283.45";

/// The voice used when a synthesis gets an empty voice.
pub const DEFAULT_VOICE: &str = "en-US-AnaNeural";

/// MP3 at 48 kbit/s, the default output format.
pub const AUDIO_24KHZ_48KBITRATE_MONO_MP3: &str = "audio-24khz-48kbitrate-mono-mp3";
/// MP3 at 96 kbit/s.
pub const AUDIO_24KHZ_96KBITRATE_MONO_MP3: &str = "audio-24khz-96kbitrate-mono-mp3";
/// Opus in a WebM container.
pub const WEBM_24KHZ_16BIT_MONO_OPUS: &str = "webm-24khz-16bit-mono-opus";

pub(crate) type Headers = Vec<(&'static str, String)>;

fn base_headers() -> Headers {
    vec![
        (
            "User-Agent",
            format!(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/{CHROMIUM_FULL_VERSION} Safari/537.36 Edg/{CHROMIUM_FULL_VERSION}"
            ),
        ),
        ("Accept-Encoding", "gzip, deflate, br, zstd".into()),
        ("Accept-Language", "en-US,en;q=0.9".into()),
        ("Cookie", format!("MUID={}", crate::protocol::token32())),
    ]
}

pub(crate) fn wss_headers() -> Headers {
    let mut h = base_headers();
    h.extend([
        ("Pragma", "no-cache".into()),
        ("Cache-Control", "no-cache".into()),
        (
            "Origin",
            "chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold".into(),
        ),
    ]);
    h
}

pub(crate) fn voice_headers() -> Headers {
    let mut h = base_headers();
    h.retain(|(name, _)| *name != "Accept-Encoding");
    h.extend([
        (
            "Sec-CH-UA",
            format!(
                "\"Microsoft Edge\";v=\"{CHROMIUM_MAJOR_VERSION}\", \
                 \"Chromium\";v=\"{CHROMIUM_MAJOR_VERSION}\", \"Not(A:Brand\";v=\"24\""
            ),
        ),
        ("Sec-CH-UA-Mobile", "?0".into()),
        ("Sec-CH-UA-Platform", "\"Windows\"".into()),
        ("Accept", "*/*".into()),
        ("Sec-Fetch-Site", "none".into()),
        ("Sec-Fetch-Mode", "cors".into()),
        ("Sec-Fetch-Dest", "empty".into()),
        // NOTE: plain JSON; the body is read as it comes, without decompression.
        ("Accept-Encoding", "identity".into()),
    ]);
    h
}
