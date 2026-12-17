use std::{
    fmt::Display,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::{
    AUDIO_24KHZ_48KBITRATE_MONO_MP3, Result,
    protocol::file_path,
    subtitles::{cues, to_srt, to_vtt},
};

/// Whether a boundary marks a word or a sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoundaryKind {
    #[serde(rename = "WordBoundary")]
    Word,
    #[serde(rename = "SentenceBoundary")]
    Sentence,
}

/// When a word or a sentence is spoken. `offset` and `duration` are in
/// 100-nanosecond units, as the service sends them.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Boundary {
    #[serde(rename = "type")]
    pub kind: BoundaryKind,
    pub offset: u64,
    pub duration: u64,
    pub text: String,
}

impl Boundary {
    /// When the word or sentence starts, from the beginning of the audio.
    pub fn start(&self) -> Duration {
        Duration::from_nanos(self.offset * 100)
    }

    /// When the word or sentence ends, from the beginning of the audio.
    pub fn end(&self) -> Duration {
        Duration::from_nanos((self.offset + self.duration) * 100)
    }
}

/// How a text is spoken. Every setting is optional:
///
/// ```
/// use edge_tts::{SynthesisOptions, AUDIO_24KHZ_96KBITRATE_MONO_MP3};
///
/// let options = SynthesisOptions::new()
///     .rate("+50%")
///     .volume(-10)
///     .pitch("+20Hz")
///     .output_format(AUDIO_24KHZ_96KBITRATE_MONO_MP3);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SynthesisOptions {
    pub(crate) pitch: String,
    pub(crate) rate: String,
    pub(crate) volume: String,
    pub(crate) output_format: Option<String>,
}

impl SynthesisOptions {
    pub fn new() -> Self {
        Self::default()
    }

    /// The pitch, from "-100Hz" to "+100Hz". A bare number is taken as hertz.
    pub fn pitch(mut self, pitch: impl Display) -> Self {
        self.pitch = pitch.to_string();
        self
    }

    /// The speaking rate, such as "+50%" or "-25%". A bare number is taken as a percentage.
    pub fn rate(mut self, rate: impl Display) -> Self {
        self.rate = rate.to_string();
        self
    }

    /// The volume, from "-100%" to "+100%". A bare number is taken as a percentage.
    pub fn volume(mut self, volume: impl Display) -> Self {
        self.volume = volume.to_string();
        self
    }

    /// The audio format, such as [`AUDIO_24KHZ_96KBITRATE_MONO_MP3`](crate::AUDIO_24KHZ_96KBITRATE_MONO_MP3).
    pub fn output_format(mut self, format: impl Into<String>) -> Self {
        self.output_format = Some(format.into());
        self
    }

    pub(crate) fn format(&self) -> &str {
        self.output_format
            .as_deref()
            .unwrap_or(AUDIO_24KHZ_48KBITRATE_MONO_MP3)
    }
}

/// The size, format and estimated duration of the audio of the last synthesis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioInfo {
    pub size: usize,
    /// The file extension, such as "mp3".
    pub format: String,
    pub estimated_duration: Duration,
}

/// What [`EdgeTTS::generate`](crate::EdgeTTS::generate) returns: the audio of
/// one synthesis with its boundaries, kept apart from the client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SynthesisResult {
    pub audio: Vec<u8>,
    /// The file extension of the output format, such as "mp3".
    pub format: String,
    /// The format the service was asked for, such as "audio-24khz-48kbitrate-mono-mp3".
    pub output_format: String,
    pub word_boundaries: Vec<Boundary>,
    pub sentence_boundaries: Vec<Boundary>,
    /// Estimated from the size and the bitrate.
    pub duration: Duration,
}

impl SynthesisResult {
    /// Writes the audio to `path`, adding the extension of the format unless
    /// `path` already ends with it, and returns the path it wrote.
    pub fn to_file(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        write_audio(path.as_ref(), &self.format, &self.audio)
    }

    /// Subtitles, one cue per sentence.
    pub fn to_srt(&self) -> String {
        to_srt(cues(&self.sentence_boundaries, &self.word_boundaries))
    }

    /// WebVTT subtitles, one cue per sentence.
    pub fn to_vtt(&self) -> String {
        to_vtt(cues(&self.sentence_boundaries, &self.word_boundaries))
    }
}

pub(crate) fn write_audio(path: &Path, ext: &str, audio: &[u8]) -> Result<PathBuf> {
    let path = file_path(path, ext);
    std::fs::write(&path, audio)?;
    Ok(path)
}
