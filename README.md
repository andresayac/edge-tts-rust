# Edge TTS for Rust

[![Crates.io](https://img.shields.io/crates/v/edge-tts.svg)](https://crates.io/crates/edge-tts)
[![Docs.rs](https://docs.rs/edge-tts/badge.svg)](https://docs.rs/edge-tts)

**edge-tts** turns text into natural-sounding speech with the online text-to-speech service of Microsoft Edge, without Edge, Windows or an API key.

## Available in four languages

The same library for the Edge text-to-speech service, in Node.js, PHP, Go and Rust:

| Language | Install | Repository |
| --- | --- | --- |
| Node.js and browsers | `npm install @andresaya/edge-tts` | [andresayac/edge-tts](https://github.com/andresayac/edge-tts) |
| PHP | `composer require afaya/edge-tts` | [andresayac/edge-tts-php](https://github.com/andresayac/edge-tts-php) |
| Go | `go get github.com/andresayac/edge-tts-go` | [andresayac/edge-tts-go](https://github.com/andresayac/edge-tts-go) |
| **Rust** (this one) | `cargo add edge-tts` | [andresayac/edge-tts-rust](https://github.com/andresayac/edge-tts-rust) |

## Features

- **Text-to-speech** with more than 300 neural voices in over 100 locales.
- **Streaming**: get the audio as it arrives.
- **Word and sentence boundaries**: know when each word and sentence is spoken.
- **Subtitles**: SRT or WebVTT, one cue per sentence.
- **Voice filtering** by language and gender, with the list cached for 10 minutes.
- **Pitch, rate and volume** control.
- **Configurable**: override the endpoint, headers and timeout without waiting for a release.
- **Async** on Tokio; `generate` and `voices` can run from many tasks at once.
- **Typed errors**: one `Error` enum, with the reason the service gives when it refuses a request.
- **Command-line tool** included.

## Installation

```bash
cargo add edge-tts
cargo add tokio --features macros,rt-multi-thread
```

Requires Rust 1.88 or later and a Tokio runtime. TLS goes through rustls with the certificates of the operating system.

## Quick start

```rust
use edge_tts::{EdgeTTS, SynthesisOptions};

#[tokio::main]
async fn main() -> edge_tts::Result<()> {
    let mut tts = EdgeTTS::new();

    tts.synthesize("Hello, world!", "en-US-AriaNeural", SynthesisOptions::default())
        .await?;

    let path = tts.to_file("hello")?; // the extension comes from the format
    println!("saved {}", path.display()); // saved hello.mp3
    Ok(())
}
```

## Command-line interface

```bash
cargo install edge-tts
```

```bash
# Synthesize text to hello.mp3
edge-tts synthesize -t "Hello, world!" -o hello

# Read the text from a file, with another voice and prosody, and write subtitles too
edge-tts synthesize -f story.txt -v es-CO-SalomeNeural -r +10% -p -5Hz -o story --subtitles story.srt

# Read from stdin, WebM/Opus output, WebVTT subtitles
cat story.txt | edge-tts synthesize -f - --format webm-24khz-16bit-mono-opus -o story --subtitles story.vtt

# List the voices, optionally filtered
edge-tts voice-list
edge-tts voice-list --locale es-CO --gender female
```

| Option | Description | Default |
| --- | --- | --- |
| `-t, --text` | Text to convert to audio | |
| `-f, --file` | Input file (text), or `-` for stdin | |
| `-v, --voice` | Voice to use | `en-US-AriaNeural` |
| `-r, --rate` | Rate of speech | `0%` |
| `-l, --volume` | Volume of speech | `0%` |
| `-p, --pitch` | Pitch of speech | `0Hz` |
| `-o, --output` | Output file name; the extension is added when missing | `output_<timestamp>` |
| `--format` | Output format | `audio-24khz-48kbitrate-mono-mp3` |
| `--subtitles` | Write subtitles: `.srt`, or `.vtt` for WebVTT | |

## API

### Configuration

Every option is optional. The defaults come from the constants of the crate, so when Microsoft changes the service you can set the new values yourself instead of waiting for a release.

```rust
use std::time::Duration;
use edge_tts::EdgeTTS;

let tts = EdgeTTS::builder()
    .wss_url("wss://api.msedgeservices.com/tts/cognitiveservices/websocket/v1")
    .voices_url("https://speech.platform.bing.com/consumer/speech/synthesize/readaloud/voices/list")
    .sec_ms_gec_version("1-159.0.4402.55")
    .header("User-Agent", "...")                   // added to the default headers, or replacing one
    .timeout(Duration::from_secs(30))              // without data from the service
    .voices_cache_ttl(Duration::from_secs(600))    // zero fetches the voice list every time
    .build();
```

`timeout` is how long the service may stay silent. To bound a whole call, wrap it in `tokio::time::timeout`; dropping a call closes its connection.

The defaults match Edge 159. Edge 159 reads the voice list from `https://api.msedgeservices.com/tts/cognitiveservices/voices/list`, and since 0.1.1 `voices_url` can point there too. The default stays on `speech.platform.bing.com` because the new list describes the voices differently: other `VoiceTag` values, often empty, and names such as "Andrew Multilingual" instead of "AndrewMultilingual".

### Voices

```rust
let voices = tts.voices().await?;                       // every voice
let english = tts.voices_by_language("en").await?;      // en-US, en-GB, en-IN...
let american = tts.voices_by_language("en-US").await?;
let female = tts.voices_by_gender("Female").await?;

for v in &voices {
    println!("{} {}", v.short_name, v.friendly_name); // en-US-AriaNeural Aria (Neural) - en-US
}
```

Each `Voice` has `name`, `short_name`, `display_name`, `local_name`, `gender`, `locale`, `locale_name`, `secondary_locale_list`, `voice_type`, `voice_tag` and `friendly_name`. It serializes with serde to the same JSON as the Node.js package.

### Synthesis

```rust
use edge_tts::{SynthesisOptions, AUDIO_24KHZ_96KBITRATE_MONO_MP3};

let options = SynthesisOptions::new()
    .rate("+50%")      // -100% and up
    .volume("-10%")    // -100% to +100%
    .pitch("+20Hz")    // -100Hz to +100Hz
    .output_format(AUDIO_24KHZ_96KBITRATE_MONO_MP3);

tts.synthesize("Hello, world!", "en-US-AriaNeural", options).await?;
```

Every option is optional. A number works too: `.rate(50)` is `+50%` and `.pitch(-5)` is `-5Hz`. An empty voice means `edge_tts::DEFAULT_VOICE`.

#### Output formats

| Constant | Format | Extension |
| --- | --- | --- |
| `AUDIO_24KHZ_48KBITRATE_MONO_MP3` (default) | `audio-24khz-48kbitrate-mono-mp3` | `.mp3` |
| `AUDIO_24KHZ_96KBITRATE_MONO_MP3` | `audio-24khz-96kbitrate-mono-mp3` | `.mp3` |
| `WEBM_24KHZ_16BIT_MONO_OPUS` | `webm-24khz-16bit-mono-opus` | `.webm` |

These are the only formats the service accepts. It refuses the other Azure formats (WAV, PCM, OGG, 48 kHz MP3...) with "Unsupported Edge output format".

#### Matching the voice to the text

Voices are locale specific. A voice can only read text written in the script of its own language, so passing Chinese, Cyrillic, Arabic or Devanagari text to an English voice returns no audio. `synthesize` then returns `Error::EmptyAudio`:

```rust
let err = tts.synthesize("这是一个测试", "en-US-AriaNeural", Default::default()).await;
assert!(matches!(err, Err(edge_tts::Error::EmptyAudio)));

tts.synthesize("这是一个测试", "zh-CN-XiaoxiaoNeural", Default::default()).await?; // works
```

### Streaming

`synthesize_stream` returns the audio as it arrives, so you can start playing or sending it before the synthesis ends:

```rust
let mut stream = tts.synthesize_stream("Long text to stream...", "en-US-AriaNeural", Default::default());
while let Some(chunk) = stream.next().await {
    let chunk = chunk?;
    // write it to a file, a socket, a player...
}
```

`AudioStream` also implements `futures::Stream`. Dropping it closes the connection.

### Everything in one result

`generate` returns the audio, the boundaries and the duration in a `SynthesisResult`, and leaves the client as it was. It takes `&self`, so many tasks can share one client in an `Arc`:

```rust
let r = tts.generate("¿Cómo estás? ¡Qué bien!", "es-CO-SalomeNeural", Default::default()).await?;

r.audio                // Vec<u8>
r.format               // "mp3"
r.output_format        // "audio-24khz-48kbitrate-mono-mp3"
r.word_boundaries
r.sentence_boundaries
r.duration             // estimated

let path = r.to_file("greeting")?; // greeting.mp3
let srt = r.to_srt();              // or r.to_vtt()
```

### Getting the audio

After `synthesize` (or a full `synthesize_stream`):

```rust
let audio = tts.audio()?;                // &[u8]
let encoded = tts.to_base64()?;          // String
let path = tts.to_file("out/audio")?;    // out/audio.mp3
let path = tts.to_file("out/audio.mp3")?; // out/audio.mp3, the extension is not repeated
let info = tts.audio_info()?;            // AudioInfo { size: 46944, format: "mp3", estimated_duration: 3.912s }
let d = tts.duration()?;                 // estimated from the size and bitrate
let ext = tts.extension();               // "mp3"
```

### Word and sentence boundaries

```rust
for w in tts.word_boundaries() {
    println!("{:?}  {}", w.start(), w.text);
}
// 45.458ms  Hola
// 613.625ms  cómo
// ...

tts.sentence_boundaries(); // the same, one per sentence
tts.save_metadata("words.json")?;
```

`offset` and `duration` are in 100-nanosecond units, as the service sends them; `start()` and `end()` return them as `Duration`.

The service leaves the opening punctuation out of its sentences, so "¿Cómo estás?" comes back as "Cómo estás?". The library puts it back from your text: ¿ ¡ « " ' “ ‘ ( [.

### Subtitles

```rust
std::fs::write("speech.srt", tts.to_srt())?; // one cue per sentence
std::fs::write("speech.vtt", tts.to_vtt())?;

edge_tts::to_srt(tts.word_boundaries()); // one cue per word
```

```
1
00:00:00,050 --> 00:00:01,600
¿Cómo estás?

2
00:00:01,600 --> 00:00:02,950
¡Qué bien!
```

### Errors

Every call returns `edge_tts::Result<T>`, whose error is the `Error` enum:

| Variant | When |
| --- | --- |
| `EmptyText` | An empty text; nothing is sent |
| `InvalidOption` | An invalid pitch, rate, volume, header or URL; nothing is sent |
| `NoAudio` | Asking for audio before a synthesis |
| `EmptyAudio` | The voice cannot read the text |
| `NoMetadata` | `save_metadata` without word boundaries |
| `Handshake { status }` | The service refused the connection |
| `Refused { code, reason }` | The service refused the request, such as "Unsupported voice xx-XX-NobodyNeural." |
| `Closed` | The connection dropped |
| `Timeout` | The service sent nothing for the configured time |
| `VoiceList { status }` | The voice list request failed |
| `Protocol`, `Network`, `Io` | Unreadable data, network or TLS errors, file errors |

A machine whose clock is off by more than a few minutes is refused by the service. The client then corrects its clock from the response and tries once more.

### Concurrency

`synthesize` and `synthesize_stream` keep the audio of the last synthesis in the client, so they take `&mut self`. `generate` and `voices` take `&self`: share one client in an `Arc` and call `generate` from as many tasks as you need.

## Examples

- [`examples/basic.rs`](examples/basic.rs): synthesize to a file and list voices.
- [`examples/stream.rs`](examples/stream.rs): stream the audio to a file.
- [`examples/subtitles.rs`](examples/subtitles.rs): generate the audio and its subtitles in one call.

```bash
cargo run --example basic
```

## Tests

```bash
cargo test
```

The tests replay a recorded session against a local server, so they need no network.

## License

GPL-3.0. See [LICENSE](LICENSE).
