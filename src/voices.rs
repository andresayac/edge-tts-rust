use std::sync::LazyLock;

use regex_lite::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A voice of the service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Voice {
    pub name: String,
    pub display_name: String,
    pub local_name: String,
    pub short_name: String,
    pub gender: String,
    pub locale: String,
    pub locale_name: String,
    pub secondary_locale_list: Vec<String>,
    pub voice_type: String,
    pub voice_tag: VoiceTag,
    pub friendly_name: String,
}

/// What a voice is suited for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct VoiceTag {
    pub tailored_scenarios: Vec<String>,
    pub voice_personalities: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct RawVoice {
    name: Option<String>,
    short_name: Option<String>,
    gender: Option<String>,
    locale: Option<String>,
    locale_name: Option<String>,
    display_name: Option<String>,
    friendly_name: Option<String>,
    voice_type: Option<String>,
    secondary_locale_list: Option<Vec<String>>,
    voice_tag: Option<RawVoiceTag>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct RawVoiceTag {
    tailored_scenarios: Option<Vec<String>>,
    content_categories: Option<Vec<String>>,
    voice_personalities: Option<Vec<String>>,
}

/// Reads either a bare array or an object with a voices array.
pub(crate) fn decode_voices(body: &[u8]) -> Result<Vec<RawVoice>, serde_json::Error> {
    let list = match serde_json::from_slice(body)? {
        list @ Value::Array(_) => list,
        Value::Object(mut object) => object
            .remove("voices")
            .filter(|v| !v.is_null())
            .or_else(|| object.remove("Voices"))
            .unwrap_or(Value::Array(Vec::new())),
        _ => {
            return Err(serde::de::Error::custom("expected an array or an object"));
        }
    };
    serde_json::from_value(list)
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid pattern")
}

static LOCALE_PREFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-z]{2}-[A-Z]{2}-"));
static NEURAL_HD_SUFFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"NeuralHD$"));
static NEURAL_SUFFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"Neural$"));
static NEURAL_HD: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)NeuralHD"));
static MICROSOFT_PREFIX: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^Microsoft\s+"));
static ONLINE_NATURAL: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\s*Online\s*\(Natural\)\s*"));
static ONLINE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\s*Online\s*"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| regex(r"\s+"));

fn first_non_empty<'a>(values: &[&'a str]) -> &'a str {
    values
        .iter()
        .copied()
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

/// Gives every voice the same fields, whatever the service filled in, so
/// that `display_name` reads "Aria" and `friendly_name` "Aria (Neural) - en-US".
pub(crate) fn normalize_voices(raw: Vec<RawVoice>) -> Vec<Voice> {
    raw.into_iter()
        .map(|v| {
            let text = |s: &Option<String>| s.clone().unwrap_or_default();
            let short = text(&v.short_name);
            let name = text(&v.name);

            let base = LOCALE_PREFIX.replace_all(&short, "");
            let base = NEURAL_HD_SUFFIX.replace_all(&base, "");
            let base = NEURAL_SUFFIX.replace_all(&base, "").trim().to_owned();

            let voice_type = match text(&v.voice_type) {
                t if !t.is_empty() => t,
                _ if NEURAL_HD.is_match(&format!("{name} {short}")) => "NeuralHD".into(),
                _ => "Neural".into(),
            };

            let locale = text(&v.locale);
            let locale_name = first_non_empty(&[&text(&v.locale_name), &locale]).to_owned();

            let display = first_non_empty(&[
                &text(&v.display_name),
                &text(&v.friendly_name),
                &base,
                &short,
            ])
            .to_owned();
            let display = MICROSOFT_PREFIX.replace_all(&display, "");
            let display = display.split(" - ").next().unwrap_or_default().trim();
            let display = ONLINE_NATURAL.replace(display, " ");
            let display = ONLINE.replace(&display, " ");
            let display = SPACES.replace_all(&display, " ").trim().to_owned();

            let tag = v.voice_tag.unwrap_or_default();
            let short_name = first_non_empty(&[&short, &name]).to_owned();
            Voice {
                name: short_name.clone(),
                local_name: display.clone(),
                short_name,
                gender: text(&v.gender),
                locale,
                secondary_locale_list: v.secondary_locale_list.unwrap_or_default(),
                voice_tag: VoiceTag {
                    tailored_scenarios: tag
                        .tailored_scenarios
                        .or(tag.content_categories)
                        .unwrap_or_default(),
                    voice_personalities: tag.voice_personalities.unwrap_or_default(),
                },
                friendly_name: format!("{display} ({voice_type}) - {locale_name}"),
                display_name: display,
                locale_name,
                voice_type,
            }
        })
        .collect()
}
