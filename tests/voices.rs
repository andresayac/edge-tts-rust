mod common;

use std::time::Duration;

use common::{Fake, start};
use edge_tts::{Error, TRUSTED_CLIENT_TOKEN};

const RAW_VOICES: &str = r#"[
 {"Name":"Microsoft Server Speech Text to Speech Voice (en-US, AriaNeural)","ShortName":"en-US-AriaNeural","Gender":"Female","Locale":"en-US","FriendlyName":"Microsoft Aria Online (Natural) - English (United States)","VoiceTag":{"ContentCategories":["News","Novel"],"VoicePersonalities":["Positive","Confident"]}},
 {"Name":"Microsoft Server Speech Text to Speech Voice (es-CO, GonzaloNeural)","ShortName":"es-CO-GonzaloNeural","Gender":"Male","Locale":"es-CO"}
]"#;

// NOTE: produced by normalizeVoices of the Node package for RAW_VOICES.
const NORMALIZED_VOICES: &str = r#"[{"Name":"en-US-AriaNeural","DisplayName":"Aria","LocalName":"Aria","ShortName":"en-US-AriaNeural","Gender":"Female","Locale":"en-US","LocaleName":"en-US","SecondaryLocaleList":[],"VoiceType":"Neural","VoiceTag":{"TailoredScenarios":["News","Novel"],"VoicePersonalities":["Positive","Confident"]},"FriendlyName":"Aria (Neural) - en-US"},{"Name":"es-CO-GonzaloNeural","DisplayName":"Gonzalo","LocalName":"Gonzalo","ShortName":"es-CO-GonzaloNeural","Gender":"Male","Locale":"es-CO","LocaleName":"es-CO","SecondaryLocaleList":[],"VoiceType":"Neural","VoiceTag":{"TailoredScenarios":[],"VoicePersonalities":[]},"FriendlyName":"Gonzalo (Neural) - es-CO"}]"#;

fn serving(body: &str) -> Fake {
    Fake {
        voice_body: body.into(),
        ..Fake::default()
    }
}

#[tokio::test]
async fn normalizes_the_voices_like_the_node_package() {
    let service = start(serving(RAW_VOICES)).await;
    let voices = service.client().voices().await.unwrap();
    assert_eq!(serde_json::to_string(&voices).unwrap(), NORMALIZED_VOICES);

    let request = &service.voice_requests()[0];
    assert_eq!(request.query["TrustedClientToken"], TRUSTED_CLIENT_TOKEN);
    assert_eq!(
        request.query["Ocp-Apim-Subscription-Key"],
        TRUSTED_CLIENT_TOKEN
    );
    assert!(!request.query["Sec-MS-GEC"].is_empty());
    assert_eq!(request.headers["accept-encoding"], "identity");
    assert!(
        request.headers.contains_key("sec-ch-ua"),
        "{:?}",
        request.headers
    );
}

#[tokio::test]
async fn accepts_a_voice_list_wrapped_in_an_object() {
    for body in [
        format!(r#"{{"voices":{RAW_VOICES}}}"#),
        format!(r#"{{"Voices":{RAW_VOICES}}}"#),
    ] {
        let service = start(serving(&body)).await;
        assert_eq!(service.client().voices().await.unwrap().len(), 2);
    }
}

#[tokio::test]
async fn filters_voices_by_language_and_gender() {
    let service = start(serving(RAW_VOICES)).await;
    let tts = service.client();
    let spanish = tts.voices_by_language("es").await.unwrap();
    assert_eq!(spanish.len(), 1);
    assert_eq!(spanish[0].short_name, "es-CO-GonzaloNeural");
    let female = tts.voices_by_gender("Female").await.unwrap();
    assert_eq!(female.len(), 1);
    assert_eq!(female[0].short_name, "en-US-AriaNeural");
}

#[tokio::test]
async fn reports_a_failed_voice_list_request() {
    let service = start(Fake {
        voice_status: Some(500),
        ..Fake::default()
    })
    .await;
    let err = service.client().voices().await.unwrap_err();
    assert!(matches!(err, Error::VoiceList { status: 500 }), "{err:?}");
    assert_eq!(err.to_string(), "voice list request failed with status 500");
}

#[tokio::test]
async fn reports_an_invalid_voice_list() {
    let service = start(serving("not json")).await;
    let err = service.client().voices().await.unwrap_err();
    assert!(
        err.to_string().starts_with("invalid voice list JSON"),
        "{err}"
    );
}

#[tokio::test]
async fn caches_the_voice_list() {
    let service = start(serving(RAW_VOICES)).await;

    let cached = service.client();
    cached.voices().await.unwrap();
    cached.voices_by_language("es").await.unwrap();
    assert_eq!(
        cached.voices().await.unwrap()[1].short_name,
        "es-CO-GonzaloNeural"
    );

    let uncached = service.builder().voices_cache_ttl(Duration::ZERO).build();
    uncached.voices().await.unwrap();
    uncached.voices().await.unwrap();
    assert_eq!(
        service.voice_requests().len(),
        3,
        "want 1 cached and 2 uncached"
    );
}
