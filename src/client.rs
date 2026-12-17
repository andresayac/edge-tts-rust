use std::{
    fmt,
    future::poll_fn,
    path::{Path, PathBuf},
    pin::Pin,
    task::{Context, Poll},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{Stream, stream};
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::http::HeaderMap;

use crate::{
    AUDIO_24KHZ_48KBITRATE_MONO_MP3, AudioInfo, Boundary, Error, Result, SEC_MS_GEC_VERSION,
    SynthesisOptions, SynthesisResult, TRUSTED_CLIENT_TOKEN, VOICES_URL, Voice, WSS_URL,
    constants::voice_headers,
    protocol::{
        SentenceRestorer, adjust_clock, collect, estimate_duration, extension, now, sec_ms_gec,
    },
    session::{Event, Session, apply_headers},
    subtitles::{cues, to_srt, to_vtt},
    types::write_audio,
    voices::{decode_voices, normalize_voices},
};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_VOICES_CACHE_TTL: Duration = Duration::from_secs(600);

/// Synthesizes speech with the Edge text-to-speech service and keeps the
/// result of its last synthesis.
///
/// [`synthesize`](Self::synthesize) and [`synthesize_stream`](Self::synthesize_stream)
/// keep the audio and the boundaries in the client, so they take `&mut self`.
/// [`generate`](Self::generate) returns them in a [`SynthesisResult`] instead
/// and, like [`voices`](Self::voices), takes `&self`: share one client, in an
/// `Arc`, between as many tasks as you need.
pub struct EdgeTTS {
    audio: Vec<u8>,
    format: String,
    words: Vec<Boundary>,
    sentences: Vec<Boundary>,

    pub(crate) wss_url: String,
    voices_url: String,
    pub(crate) sec_ms_gec_version: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) timeout: Duration,
    voices_cache_ttl: Duration,
    http: Result<reqwest::Client, String>,
    voices_cache: Mutex<Option<(Vec<Voice>, Instant)>>,
}

/// Configures an [`EdgeTTS`]. The defaults come from the constants of the
/// crate, so when Microsoft changes the service the new values can be set
/// without waiting for a release.
#[derive(Clone, Debug)]
pub struct EdgeTTSBuilder {
    wss_url: String,
    voices_url: String,
    sec_ms_gec_version: String,
    headers: Vec<(String, String)>,
    timeout: Duration,
    voices_cache_ttl: Duration,
}

impl Default for EdgeTTSBuilder {
    fn default() -> Self {
        Self {
            wss_url: WSS_URL.into(),
            voices_url: VOICES_URL.into(),
            sec_ms_gec_version: SEC_MS_GEC_VERSION.into(),
            headers: Vec::new(),
            timeout: DEFAULT_TIMEOUT,
            voices_cache_ttl: DEFAULT_VOICES_CACHE_TTL,
        }
    }
}

impl EdgeTTSBuilder {
    /// The WebSocket endpoint of the synthesis.
    pub fn wss_url(mut self, url: impl Into<String>) -> Self {
        self.wss_url = url.into();
        self
    }

    /// The URL of the voice list.
    pub fn voices_url(mut self, url: impl Into<String>) -> Self {
        self.voices_url = url.into();
        self
    }

    /// The Sec-MS-GEC-Version sent with every request.
    pub fn sec_ms_gec_version(mut self, version: impl Into<String>) -> Self {
        self.sec_ms_gec_version = version.into();
        self
    }

    /// Adds a header to every request, or replaces a default one such as User-Agent.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// How long to wait without data from the service before giving up. The
    /// default is 30 seconds. To bound a whole call, wrap it in
    /// `tokio::time::timeout`.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// How long [`EdgeTTS::voices`] reuses the voice list. The default is 10
    /// minutes; zero fetches it every time.
    pub fn voices_cache_ttl(mut self, ttl: Duration) -> Self {
        self.voices_cache_ttl = ttl;
        self
    }

    pub fn build(self) -> EdgeTTS {
        let http = reqwest::Client::builder()
            .timeout(self.timeout)
            .build()
            .map_err(|err| err.to_string());
        EdgeTTS {
            audio: Vec::new(),
            format: AUDIO_24KHZ_48KBITRATE_MONO_MP3.into(),
            words: Vec::new(),
            sentences: Vec::new(),
            wss_url: self.wss_url,
            voices_url: self.voices_url,
            sec_ms_gec_version: self.sec_ms_gec_version,
            headers: self.headers,
            timeout: self.timeout,
            voices_cache_ttl: self.voices_cache_ttl,
            http,
            voices_cache: Mutex::new(None),
        }
    }
}

impl Default for EdgeTTS {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for EdgeTTS {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EdgeTTS")
            .field("audio", &format_args!("{} bytes", self.audio.len()))
            .field("format", &self.format)
            .field("wss_url", &self.wss_url)
            .field("voices_url", &self.voices_url)
            .field("sec_ms_gec_version", &self.sec_ms_gec_version)
            .field("headers", &self.headers)
            .field("timeout", &self.timeout)
            .field("voices_cache_ttl", &self.voices_cache_ttl)
            .finish_non_exhaustive()
    }
}

/// The audio of [`EdgeTTS::synthesize_stream`], chunk by chunk as it arrives.
///
/// Dropping it closes the connection.
#[must_use = "streams do nothing unless polled"]
pub struct AudioStream<'a> {
    inner: Pin<Box<dyn Stream<Item = Result<Vec<u8>>> + Send + 'a>>,
}

impl AudioStream<'_> {
    /// The next chunk of audio, or `None` when the synthesis is over.
    pub async fn next(&mut self) -> Option<Result<Vec<u8>>> {
        poll_fn(|cx| self.inner.as_mut().poll_next(cx)).await
    }
}

impl Stream for AudioStream<'_> {
    type Item = Result<Vec<u8>>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.inner.as_mut().poll_next(cx)
    }
}

impl fmt::Debug for AudioStream<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioStream").finish_non_exhaustive()
    }
}

struct StreamState<'a> {
    tts: &'a mut EdgeTTS,
    text: &'a str,
    voice: &'a str,
    options: SynthesisOptions,
    session: Option<Session>,
    restorer: SentenceRestorer,
}

impl EdgeTTS {
    /// A client with the default configuration.
    pub fn new() -> Self {
        EdgeTTSBuilder::default().build()
    }

    /// Configures a client:
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// let tts = edge_tts::EdgeTTS::builder()
    ///     .header("User-Agent", "...")
    ///     .timeout(Duration::from_secs(10))
    ///     .build();
    /// ```
    pub fn builder() -> EdgeTTSBuilder {
        EdgeTTSBuilder::default()
    }

    /// Speaks `text` with `voice` and keeps the audio and the boundaries,
    /// which [`audio`](Self::audio), [`to_file`](Self::to_file),
    /// [`word_boundaries`](Self::word_boundaries) and [`to_srt`](Self::to_srt)
    /// then return. An empty voice means [`DEFAULT_VOICE`](crate::DEFAULT_VOICE).
    pub async fn synthesize(
        &mut self,
        text: &str,
        voice: &str,
        options: SynthesisOptions,
    ) -> Result<()> {
        let mut stream = self.synthesize_stream(text, voice, options);
        while let Some(chunk) = stream.next().await {
            chunk?;
        }
        Ok(())
    }

    /// Speaks `text` with `voice` and returns the audio as it arrives:
    ///
    /// ```no_run
    /// # async fn run() -> edge_tts::Result<()> {
    /// # let mut tts = edge_tts::EdgeTTS::new();
    /// let mut stream = tts.synthesize_stream("Hello!", "en-US-AriaNeural", Default::default());
    /// while let Some(chunk) = stream.next().await {
    ///     let chunk = chunk?;
    ///     // play it, write it, send it...
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// The audio and the boundaries are also kept, as with
    /// [`synthesize`](Self::synthesize). Dropping the stream closes the connection.
    pub fn synthesize_stream<'a>(
        &'a mut self,
        text: &'a str,
        voice: &'a str,
        options: SynthesisOptions,
    ) -> AudioStream<'a> {
        self.audio.clear();
        self.words.clear();
        self.sentences.clear();
        let state = StreamState {
            tts: self,
            text,
            voice,
            options,
            session: None,
            restorer: SentenceRestorer::new(text),
        };
        let stream = stream::try_unfold(state, |mut state| async move {
            if state.session.is_none() {
                let session =
                    Session::open(state.tts, state.text, state.voice, &state.options).await?;
                state.tts.format = state.options.format().to_owned();
                state.session = Some(session);
            }
            let Some(session) = state.session.as_mut() else {
                return Ok(None);
            };
            loop {
                match session.next().await? {
                    Event::Audio(chunk) => {
                        state.tts.audio.extend_from_slice(&chunk);
                        return Ok(Some((chunk, state)));
                    }
                    Event::Boundary(boundary) => collect(
                        boundary,
                        &mut state.restorer,
                        &mut state.tts.words,
                        &mut state.tts.sentences,
                    ),
                    Event::End => return Ok(None),
                }
            }
        });
        AudioStream {
            inner: Box::pin(stream),
        }
    }

    /// Speaks `text` with `voice` and returns the audio, the boundaries and
    /// the duration, without changing what the client keeps.
    pub async fn generate(
        &self,
        text: &str,
        voice: &str,
        options: SynthesisOptions,
    ) -> Result<SynthesisResult> {
        let mut session = Session::open(self, text, voice, &options).await?;
        let mut restorer = SentenceRestorer::new(text);
        let (mut audio, mut words, mut sentences) = (Vec::new(), Vec::new(), Vec::new());
        loop {
            match session.next().await? {
                Event::Audio(chunk) => audio.extend_from_slice(&chunk),
                Event::Boundary(b) => collect(b, &mut restorer, &mut words, &mut sentences),
                Event::End => break,
            }
        }
        let format = options.format();
        Ok(SynthesisResult {
            duration: estimate_duration(audio.len(), format),
            format: extension(format).into(),
            output_format: format.into(),
            audio,
            word_boundaries: words,
            sentence_boundaries: sentences,
        })
    }

    /// The audio of the last synthesis.
    pub fn audio(&self) -> Result<&[u8]> {
        if self.audio.is_empty() {
            return Err(Error::NoAudio);
        }
        Ok(&self.audio)
    }

    /// The audio of the last synthesis encoded in base64.
    pub fn to_base64(&self) -> Result<String> {
        self.audio().map(|audio| STANDARD.encode(audio))
    }

    /// The length of the audio, estimated from its size and bitrate. MP3 is
    /// constant bitrate; formats without one (opus) assume 48 kbit/s.
    pub fn duration(&self) -> Result<Duration> {
        self.audio()
            .map(|audio| estimate_duration(audio.len(), &self.format))
    }

    /// The file extension of the output format, such as "mp3".
    pub fn extension(&self) -> &'static str {
        extension(&self.format)
    }

    /// The size, format and estimated duration of the audio.
    pub fn audio_info(&self) -> Result<AudioInfo> {
        Ok(AudioInfo {
            size: self.audio()?.len(),
            format: self.extension().into(),
            estimated_duration: self.duration()?,
        })
    }

    /// Writes the audio to `path`, adding the extension of the output format
    /// unless `path` already ends with it, and returns the path it wrote.
    pub fn to_file(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        write_audio(path.as_ref(), self.extension(), self.audio()?)
    }

    /// When each word of the last synthesis is spoken.
    pub fn word_boundaries(&self) -> &[Boundary] {
        &self.words
    }

    /// When each sentence of the last synthesis is spoken, with the opening
    /// punctuation of the text (¿, ¡, «...) that the service leaves out.
    pub fn sentence_boundaries(&self) -> &[Boundary] {
        &self.sentences
    }

    /// Subtitles of the last synthesis, one cue per sentence.
    pub fn to_srt(&self) -> String {
        to_srt(cues(&self.sentences, &self.words))
    }

    /// WebVTT subtitles of the last synthesis, one cue per sentence.
    pub fn to_vtt(&self) -> String {
        to_vtt(cues(&self.sentences, &self.words))
    }

    /// Writes the word boundaries to `path` as JSON.
    pub fn save_metadata(&self, path: impl AsRef<Path>) -> Result<()> {
        if self.words.is_empty() {
            return Err(Error::NoMetadata);
        }
        let mut json = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut serializer = serde_json::Serializer::with_formatter(&mut json, formatter);
        serde::Serialize::serialize(&self.words, &mut serializer)
            .map_err(|err| Error::Protocol(err.to_string()))?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Every voice of the service. The list is kept for the time set with
    /// [`EdgeTTSBuilder::voices_cache_ttl`], 10 minutes by default.
    pub async fn voices(&self) -> Result<Vec<Voice>> {
        let mut cache = self.voices_cache.lock().await;
        if let Some((voices, expires)) = cache.as_ref()
            && Instant::now() < *expires
        {
            return Ok(voices.clone());
        }
        let voices = self.fetch_voices().await?;
        if !self.voices_cache_ttl.is_zero() {
            *cache = Some((voices.clone(), Instant::now() + self.voices_cache_ttl));
        }
        Ok(voices)
    }

    /// The voices whose locale starts with `locale`, so "en" matches every
    /// English voice and "en-US" only the American ones.
    pub async fn voices_by_language(&self, locale: &str) -> Result<Vec<Voice>> {
        let mut voices = self.voices().await?;
        voices.retain(|v| v.locale.starts_with(locale));
        Ok(voices)
    }

    /// The voices of `gender`, "Male" or "Female".
    pub async fn voices_by_gender(&self, gender: &str) -> Result<Vec<Voice>> {
        let mut voices = self.voices().await?;
        voices.retain(|v| v.gender == gender);
        Ok(voices)
    }

    async fn fetch_voices(&self) -> Result<Vec<Voice>> {
        let http = self
            .http
            .as_ref()
            .map_err(|err| Error::Network(err.clone().into()))?;
        let network = |err: reqwest::Error| {
            if err.is_timeout() {
                Error::Timeout(self.timeout)
            } else {
                Error::Network(Box::new(err))
            }
        };
        let mut retried = false;
        loop {
            // NOTE: api.msedgeservices.com reads Ocp-Apim-Subscription-Key; speech.platform.bing.com ignores it.
            let url = format!(
                "{}?TrustedClientToken={TRUSTED_CLIENT_TOKEN}&Ocp-Apim-Subscription-Key={TRUSTED_CLIENT_TOKEN}\
                 &Sec-MS-GEC={}&Sec-MS-GEC-Version={}",
                self.voices_url,
                sec_ms_gec(now()),
                self.sec_ms_gec_version,
            );
            let mut headers = HeaderMap::new();
            apply_headers(&mut headers, voice_headers(), &self.headers)?;

            let response = http
                .get(&url)
                .headers(headers)
                .send()
                .await
                .map_err(network)?;
            let status = response.status().as_u16();
            let date = response
                .headers()
                .get(reqwest::header::DATE)
                .and_then(|d| d.to_str().ok())
                .map(str::to_owned);
            let body = response.bytes().await.map_err(network)?;

            if status == 403 && !retried && adjust_clock(date.as_deref()) {
                retried = true;
                continue;
            }
            if status != 200 {
                return Err(Error::VoiceList { status });
            }
            let raw = decode_voices(&body)
                .map_err(|err| Error::Protocol(format!("invalid voice list JSON: {err}")))?;
            return Ok(normalize_voices(raw));
        }
    }
}
