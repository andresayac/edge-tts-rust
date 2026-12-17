//! Changes the clock that every client shares, so it runs in a process of its own.

mod common;

use std::{
    collections::HashMap,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use common::{Fake, start};
use edge_tts::{SynthesisOptions, TRUSTED_CLIENT_TOKEN};
use sha2::{Digest, Sha256};

const HOUR: Duration = Duration::from_secs(3600);

fn sec_ms_gec(t: SystemTime) -> String {
    let mut ticks = t.duration_since(UNIX_EPOCH).unwrap().as_secs() + 11_644_473_600;
    ticks -= ticks % 300;
    let digest = Sha256::digest(format!("{}{TRUSTED_CLIENT_TOKEN}", ticks * 10_000_000));
    digest.iter().map(|b| format!("{b:02X}")).collect()
}

fn signed_an_hour_ahead(query: &HashMap<String, String>) -> bool {
    query["Sec-MS-GEC"] == sec_ms_gec(SystemTime::now() + HOUR)
}

#[tokio::test]
async fn corrects_the_clock_from_a_refusal() {
    // NOTE: the service is an hour ahead and only takes signatures for its own time.
    let fake = Fake {
        ahead: HOUR,
        accept: Some(signed_an_hour_ahead),
        ..Fake::default()
    };
    let service = start(fake).await;
    let mut tts = service.client();
    tts.synthesize("hi", "en-US-AriaNeural", SynthesisOptions::default())
        .await
        .unwrap();
    assert_eq!(service.connections(), 1);
    assert_eq!(tts.audio().unwrap().len(), 736);
}
