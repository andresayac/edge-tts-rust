use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicI64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{Boundary, BoundaryKind, Error, Result, TRUSTED_CLIENT_TOKEN};

const WINDOWS_EPOCH_OFFSET: u64 = 11_644_473_600;

// NOTE: shared by every client, like the Node package; the signature only holds for five minutes.
static CLOCK_SKEW_MS: AtomicI64 = AtomicI64::new(0);

pub(crate) fn now() -> SystemTime {
    let skew = CLOCK_SKEW_MS.load(Ordering::Relaxed);
    let local = SystemTime::now();
    if skew >= 0 {
        local + Duration::from_millis(skew as u64)
    } else {
        local - Duration::from_millis(skew.unsigned_abs())
    }
}

/// Sets the clock skew from the Date header of a response and reports whether it could be read.
pub(crate) fn adjust_clock(date: Option<&str>) -> bool {
    let Some(server) = date.and_then(|d| httpdate::parse_http_date(d).ok()) else {
        return false;
    };
    let skew = match server.duration_since(SystemTime::now()) {
        Ok(ahead) => ahead.as_millis() as i64,
        Err(behind) => -(behind.duration().as_millis() as i64),
    };
    CLOCK_SKEW_MS.store(skew, Ordering::Relaxed);
    true
}

fn unix_seconds(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(crate) fn sec_ms_gec(t: SystemTime) -> String {
    let mut ticks = unix_seconds(t) + WINDOWS_EPOCH_OFFSET;
    ticks -= ticks % 300;
    let digest = Sha256::digest(format!("{}{TRUSTED_CLIENT_TOKEN}", ticks * 10_000_000));
    digest.iter().map(|b| format!("{b:02X}")).collect()
}

pub(crate) fn random_hex() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn token32() -> String {
    random_hex().to_uppercase()
}

fn timestamp() -> String {
    format_timestamp(now())
}

fn format_timestamp(t: SystemTime) -> String {
    const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let secs = unix_seconds(t);
    let days = secs / 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{} {} {day:02} {year} {:02}:{:02}:{:02} GMT+0000 (Coordinated Universal Time)",
        WEEKDAYS[(days % 7) as usize],
        MONTHS[month as usize - 1],
        secs / 3600 % 24,
        secs / 60 % 60,
        secs % 60,
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn is_number(s: &str, max_integer_digits: usize) -> bool {
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let (integer, fraction) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    digits(integer) && integer.len() <= max_integer_digits && fraction.is_none_or(digits)
}

fn signed(value: f64, unit: &str) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    let sign = if value >= 0.0 { "+" } else { "" };
    format!("{sign}{value}{unit}")
}

pub(crate) fn format_pitch(pitch: &str) -> Result<String> {
    let pitch = pitch.trim();
    if pitch.is_empty() {
        return Ok("+0Hz".into());
    }
    if is_number(pitch, usize::MAX) {
        return Ok(signed(pitch.parse().unwrap_or(0.0), "Hz"));
    }
    match pitch.strip_suffix("Hz") {
        Some(hz) if is_number(hz, 3) => Ok(pitch.into()),
        _ => Err(Error::InvalidOption(format!(
            "invalid pitch {pitch:?}: expected a value from \"-100Hz\" to \"+100Hz\" or a number"
        ))),
    }
}

pub(crate) fn format_rate(rate: &str) -> Result<String> {
    percent(rate).map(|v| signed(v, "%")).ok_or_else(|| {
        Error::InvalidOption(format!(
            "invalid rate {rate:?}: expected a percentage such as \"+10%\" or \"-25%\""
        ))
    })
}

pub(crate) fn format_volume(volume: &str) -> Result<String> {
    percent(volume)
        .filter(|v| (-100.0..=100.0).contains(v))
        .map(|v| signed(v, "%"))
        .ok_or_else(|| {
            Error::InvalidOption(format!(
                "invalid volume {volume:?}: expected a value from -100% to +100%"
            ))
        })
}

fn percent(s: &str) -> Option<f64> {
    let s = s.trim();
    let s = s.strip_suffix('%').unwrap_or(s);
    if s.is_empty() {
        return Some(0.0);
    }
    is_number(s, usize::MAX).then(|| s.parse().ok()).flatten()
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // NOTE: the service closes the connection without audio on a control character.
            c if c < ' ' && !matches!(c, '\t' | '\n' | '\r') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn build_ssml(text: &str, voice: &str, pitch: &str, rate: &str, volume: &str) -> String {
    format!(
        "<speak version=\"1.0\" xmlns=\"http://www.w3.org/2001/10/synthesis\" \
         xmlns:mstts=\"https://www.w3.org/2001/mstts\" xml:lang=\"en-US\">\
         <voice name=\"{}\"><prosody pitch=\"{pitch}\" rate=\"{rate}\" volume=\"{volume}\">{}\
         </prosody></voice></speak>",
        xml_escape(voice),
        xml_escape(text),
    )
}

pub(crate) fn speech_config_message(format: &str) -> String {
    let format = serde_json::to_string(format).unwrap_or_default();
    format!(
        "X-Timestamp:{}\r\nContent-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n\
         {{\"context\":{{\"synthesis\":{{\"audio\":{{\"metadataoptions\":{{\
         \"sentenceBoundaryEnabled\":true,\"wordBoundaryEnabled\":true}},\"outputFormat\":{format}}}}}}}}}",
        timestamp(),
    )
}

pub(crate) fn ssml_message(request_id: &str, ssml: &str) -> String {
    format!(
        "X-RequestId:{request_id}\r\nContent-Type:application/ssml+xml\r\nX-Timestamp:{}\r\nPath:ssml\r\n\r\n{ssml}",
        timestamp(),
    )
}

/// Splits a text frame into its Path header and its body.
pub(crate) fn parse_text_frame(data: &str) -> (&str, &str) {
    let (head, body) = data.split_once("\r\n\r\n").unwrap_or((data, ""));
    (header_path(head), body)
}

/// Splits a binary frame, which starts with the length of its headers as a
/// big-endian u16, into its Path header and its payload.
pub(crate) fn parse_binary_frame(data: &[u8]) -> Result<(&str, &[u8])> {
    let [high, low, rest @ ..] = data else {
        return Err(Error::Protocol("binary frame too short".into()));
    };
    let n = usize::from(u16::from_be_bytes([*high, *low]));
    if rest.len() < n {
        return Err(Error::Protocol(
            "binary frame headers longer than the frame".into(),
        ));
    }
    let head = std::str::from_utf8(&rest[..n]).unwrap_or_default();
    Ok((header_path(head), &rest[n..]))
}

fn header_path(head: &str) -> &str {
    head.split("\r\n")
        .find_map(|line| match line.split_once(':') {
            Some(("Path", value)) => Some(value.trim()),
            _ => None,
        })
        .unwrap_or_default()
}

#[derive(Deserialize)]
struct Metadata {
    #[serde(rename = "Metadata", default)]
    items: Vec<MetadataItem>,
}

#[derive(Deserialize)]
struct MetadataItem {
    #[serde(rename = "Type", default)]
    kind: String,
    #[serde(rename = "Data", default)]
    data: MetadataData,
}

#[derive(Deserialize, Default)]
struct MetadataData {
    #[serde(rename = "Offset", default)]
    offset: u64,
    #[serde(rename = "Duration", default)]
    duration: u64,
    #[serde(rename = "text", default)]
    text: MetadataText,
}

#[derive(Deserialize, Default)]
struct MetadataText {
    #[serde(rename = "Text", default)]
    text: String,
}

/// Returns the word and sentence boundaries of an audio.metadata message.
pub(crate) fn parse_boundaries(body: &str) -> Vec<Boundary> {
    let Ok(metadata) = serde_json::from_str::<Metadata>(body) else {
        return Vec::new();
    };
    metadata
        .items
        .into_iter()
        .filter_map(|item| {
            let kind = match item.kind.as_str() {
                "WordBoundary" => BoundaryKind::Word,
                "SentenceBoundary" => BoundaryKind::Sentence,
                _ => return None,
            };
            Some(Boundary {
                kind,
                offset: item.data.offset,
                duration: item.data.duration,
                text: item.data.text.text,
            })
        })
        .collect()
}

const OPENING_PUNCTUATION: [&str; 9] = ["¿", "¡", "«", "\"", "'", "“", "‘", "(", "["];

/// Puts back the opening punctuation the service drops from sentence
/// boundaries, such as the ¿ of "¿Cómo estás?". It takes the sentences in
/// order and finds each one in the source text.
pub(crate) struct SentenceRestorer {
    source: String,
    cursor: usize,
}

impl SentenceRestorer {
    pub(crate) fn new(source: &str) -> Self {
        Self {
            source: source.to_owned(),
            cursor: 0,
        }
    }

    pub(crate) fn restore(&mut self, text: String) -> String {
        if text.is_empty() {
            return text;
        }
        let Some(found) = self.source[self.cursor..].find(&text) else {
            return text;
        };
        let index = self.cursor + found;
        let mut start = index;
        let mut moved = true;
        while moved {
            moved = false;
            for mark in OPENING_PUNCTUATION {
                if start >= self.cursor + mark.len() && self.source[..start].ends_with(mark) {
                    start -= mark.len();
                    moved = true;
                }
            }
        }
        self.cursor = index + text.len();
        self.source[start..self.cursor].to_owned()
    }
}

/// Files a boundary in words or sentences, restoring the punctuation of sentences.
pub(crate) fn collect(
    boundary: Boundary,
    restorer: &mut SentenceRestorer,
    words: &mut Vec<Boundary>,
    sentences: &mut Vec<Boundary>,
) {
    match boundary.kind {
        BoundaryKind::Word => words.push(boundary),
        BoundaryKind::Sentence => sentences.push(Boundary {
            text: restorer.restore(boundary.text),
            ..boundary
        }),
    }
}

/// Returns path plus ".ext", unless path already ends with it.
pub(crate) fn file_path(path: &Path, ext: &str) -> PathBuf {
    let suffix = format!(".{ext}").to_lowercase();
    if path
        .as_os_str()
        .to_string_lossy()
        .to_lowercase()
        .ends_with(&suffix)
    {
        return path.to_path_buf();
    }
    let mut with = path.as_os_str().to_owned();
    with.push(format!(".{ext}"));
    PathBuf::from(with)
}

/// Returns the file extension of an output format, such as "mp3".
pub(crate) fn extension(format: &str) -> &'static str {
    let has = |s: &str| format.contains(s);
    match () {
        _ if has("mp3") => "mp3",
        _ if has("opus") && has("webm") => "webm",
        _ if has("opus") && has("ogg") => "ogg",
        _ if has("wav") || has("riff") => "wav",
        _ if has("pcm") && has("raw") => "pcm",
        _ if has("alaw") => "alaw",
        _ if has("mulaw") => "mulaw",
        _ if has("truesilk") => "silk",
        _ if has("g722") => "g722",
        _ if has("amr") => "amr",
        _ => "audio",
    }
}

/// Estimates the length of `size` bytes of audio from the bitrate of the
/// format. MP3 is constant bitrate; formats without one (opus) assume 48 kbit/s.
pub(crate) fn estimate_duration(size: usize, format: &str) -> Duration {
    let kbps = format
        .find("kbitrate")
        .map(|end| {
            let digits = format[..end]
                .bytes()
                .rev()
                .take_while(u8::is_ascii_digit)
                .count();
            &format[end - digits..end]
        })
        .and_then(|digits| digits.parse::<u64>().ok())
        .filter(|&kbps| kbps > 0)
        .unwrap_or(48);
    Duration::from_nanos(size as u64 * 8 * 1_000_000 / kbps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn sec_ms_gec_matches_the_node_package() {
        // 2026-01-01 00:04:59 UTC, in the window that starts at 134116992000000000.
        let t = at(1_767_225_899);
        assert_eq!(
            sec_ms_gec(t),
            "42D1947403FD94975436C65DBFCA8003073F9CB5C3F1CE25AF8961A11D7C3DFE"
        );
        assert_eq!(sec_ms_gec(t), sec_ms_gec(t - Duration::from_secs(240)));
        assert_ne!(sec_ms_gec(t), sec_ms_gec(t + Duration::from_secs(1)));
    }

    #[test]
    fn formats_the_timestamp_like_javascript() {
        assert_eq!(
            format_timestamp(at(1_767_225_899)),
            "Thu Jan 01 2026 00:04:59 GMT+0000 (Coordinated Universal Time)"
        );
        assert_eq!(
            format_timestamp(at(951_782_400)),
            "Tue Feb 29 2000 00:00:00 GMT+0000 (Coordinated Universal Time)"
        );
    }

    type Format = fn(&str) -> Result<String>;

    #[test]
    fn formats_the_prosody() {
        let cases: [(Format, &str, &str); 13] = [
            (format_pitch, "", "+0Hz"),
            (format_pitch, "5", "+5Hz"),
            (format_pitch, "-5", "-5Hz"),
            (format_pitch, "+10Hz", "+10Hz"),
            (format_pitch, "-2.5Hz", "-2.5Hz"),
            (format_pitch, "-0", "+0Hz"),
            (format_rate, "", "+0%"),
            (format_rate, "50%", "+50%"),
            (format_rate, "-25%", "-25%"),
            (format_rate, "10", "+10%"),
            (format_volume, "", "+0%"),
            (format_volume, "90%", "+90%"),
            (format_volume, "-100", "-100%"),
        ];
        for (format, input, want) in cases {
            assert_eq!(format(input).unwrap(), want, "input {input:?}");
        }
        let bad: [(Format, &str); 8] = [
            (format_pitch, "loud"),
            (format_pitch, "10%"),
            (format_pitch, "1e3"),
            (format_rate, "fast"),
            (format_rate, "NaN"),
            (format_volume, "101%"),
            (format_volume, "-101"),
            (format_volume, "quiet"),
        ];
        for (format, input) in bad {
            assert!(format(input).is_err(), "input {input:?} was accepted");
        }
    }

    #[test]
    fn builds_ssml_without_characters_xml_cannot_hold() {
        let ssml = build_ssml("a\x0bb\x00c 'd' <e>", "x\"y", "+0Hz", "+0%", "+0%");
        assert!(ssml.contains("<voice name=\"x&quot;y\">"), "{ssml}");
        assert!(ssml.contains("a b c &apos;d&apos; &lt;e&gt;"), "{ssml}");
    }

    #[test]
    fn parses_binary_frames() {
        let head = b"X-RequestId:1\r\nPath:audio\r\n";
        let mut data = vec![0, head.len() as u8];
        data.extend_from_slice(head);
        data.extend_from_slice(&[1, 2, 3]);
        let (path, body) = parse_binary_frame(&data).unwrap();
        assert_eq!((path, body), ("audio", &[1u8, 2, 3][..]));
        assert!(parse_binary_frame(&[0, 9, b'x']).is_err());
        assert!(parse_binary_frame(&[0]).is_err());
    }

    #[test]
    fn parses_text_frames() {
        let (path, body) = parse_text_frame("X-RequestId:1\r\nPath:turn.end\r\n\r\n{}");
        assert_eq!((path, body), ("turn.end", "{}"));
    }

    #[test]
    fn names_the_file_after_the_format() {
        let cases = [
            ("audio-24khz-48kbitrate-mono-mp3", "mp3"),
            ("webm-24khz-16bit-mono-opus", "webm"),
            ("ogg-24khz-16bit-mono-opus", "ogg"),
            ("riff-24khz-16bit-mono-pcm", "wav"),
            ("raw-24khz-16bit-mono-pcm", "pcm"),
            ("raw-8khz-8bit-mono-alaw", "alaw"),
            ("raw-8khz-8bit-mono-mulaw", "mulaw"),
            ("raw-16khz-16bit-mono-truesilk", "silk"),
            ("g722-16khz-64kbps", "g722"),
            ("amr-wb-16000hz", "amr"),
            ("something-else", "audio"),
        ];
        for (format, want) in cases {
            assert_eq!(extension(format), want, "format {format}");
        }
    }

    #[test]
    fn builds_file_paths() {
        let cases = [
            ("out", "out.mp3"),
            ("out.mp3", "out.mp3"),
            ("OUT.MP3", "OUT.MP3"),
            ("out.webm", "out.webm.mp3"),
        ];
        for (input, want) in cases {
            assert_eq!(file_path(Path::new(input), "mp3"), PathBuf::from(want));
        }
    }

    #[test]
    fn estimates_the_duration_from_the_bitrate() {
        let ms = |size, format| estimate_duration(size, format).as_millis();
        assert_eq!(ms(6000, "audio-24khz-48kbitrate-mono-mp3"), 1000);
        assert_eq!(ms(12000, "audio-24khz-96kbitrate-mono-mp3"), 1000);
        assert_eq!(ms(6000, "webm-24khz-16bit-mono-opus"), 1000);
    }

    #[test]
    fn puts_back_the_opening_punctuation_the_service_drops() {
        let mut restorer =
            SentenceRestorer::new("¿Cómo estás? ¡Qué bien! Dijo: «hola». (Nota) Normal.");
        let got: Vec<String> = [
            "Cómo estás?",
            "Qué bien!",
            "Dijo: «hola».",
            "Nota)",
            "Normal.",
            "not in source",
        ]
        .into_iter()
        .map(|s| restorer.restore(s.to_owned()))
        .collect();
        assert_eq!(
            got,
            [
                "¿Cómo estás?",
                "¡Qué bien!",
                "Dijo: «hola».",
                "(Nota)",
                "Normal.",
                "not in source"
            ]
        );
    }
}
