//! Text to speech with the online text-to-speech service of Microsoft Edge,
//! without Edge, Windows or an API key.
//!
//! ```no_run
//! use edge_tts::{EdgeTTS, SynthesisOptions};
//!
//! # async fn run() -> edge_tts::Result<()> {
//! let mut tts = EdgeTTS::new();
//! tts.synthesize("Hello, world!", "en-US-AriaNeural", SynthesisOptions::default()).await?;
//! let path = tts.to_file("hello")?; // hello.mp3
//! # Ok(())
//! # }
//! ```
//!
//! [`EdgeTTS::generate`] returns the audio, the word and sentence boundaries
//! and the duration in a [`SynthesisResult`], and can run from many tasks at
//! once. [`EdgeTTS::synthesize_stream`] yields the audio as it arrives.

mod client;
mod constants;
mod error;
mod protocol;
mod session;
mod subtitles;
mod types;
mod voices;

pub use client::{AudioStream, EdgeTTS, EdgeTTSBuilder};
pub use constants::{
    AUDIO_24KHZ_48KBITRATE_MONO_MP3, AUDIO_24KHZ_96KBITRATE_MONO_MP3, BASE_URL,
    CHROMIUM_FULL_VERSION, CHROMIUM_MAJOR_VERSION, DEFAULT_VOICE, SEC_MS_GEC_VERSION,
    TRUSTED_CLIENT_TOKEN, VOICES_URL, WEBM_24KHZ_16BIT_MONO_OPUS, WSS_URL,
};
pub use error::{Error, Result};
pub use subtitles::{to_srt, to_vtt};
pub use types::{AudioInfo, Boundary, BoundaryKind, SynthesisOptions, SynthesisResult};
pub use voices::{Voice, VoiceTag};
