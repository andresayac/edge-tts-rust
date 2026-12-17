use crate::Boundary;

/// Writes boundaries as SRT subtitles, one cue per boundary.
pub fn to_srt(cues: &[Boundary]) -> String {
    cues.iter()
        .enumerate()
        .map(|(i, cue)| {
            format!(
                "{}\n{} --> {}\n{}\n",
                i + 1,
                subtitle_time(cue.offset, ','),
                subtitle_time(cue.offset + cue.duration, ','),
                cue.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Writes boundaries as WebVTT subtitles, one cue per boundary.
pub fn to_vtt(cues: &[Boundary]) -> String {
    let blocks = cues
        .iter()
        .map(|cue| {
            format!(
                "{} --> {}\n{}\n",
                subtitle_time(cue.offset, '.'),
                subtitle_time(cue.offset + cue.duration, '.'),
                cue.text
            )
        })
        .collect::<Vec<_>>();
    format!("WEBVTT\n\n{}", blocks.join("\n"))
}

/// Returns the sentences, or the words when there are none.
pub(crate) fn cues<'a>(sentences: &'a [Boundary], words: &'a [Boundary]) -> &'a [Boundary] {
    if sentences.is_empty() {
        words
    } else {
        sentences
    }
}

/// Formats 100-nanosecond ticks as hh:mm:ss plus milliseconds.
fn subtitle_time(ticks: u64, separator: char) -> String {
    let ms = (ticks + 5000) / 10_000;
    format!(
        "{:02}:{:02}:{:02}{separator}{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BoundaryKind;

    fn cue(offset: u64, duration: u64, text: &str) -> Boundary {
        Boundary {
            kind: BoundaryKind::Sentence,
            offset,
            duration,
            text: text.into(),
        }
    }

    #[test]
    fn writes_subtitles() {
        let cues = [
            cue(500_000, 19_625_000, "Hello, world."),
            cue(0, 36_000_000_000, "long"),
        ];
        assert_eq!(
            to_srt(&cues),
            "1\n00:00:00,050 --> 00:00:02,013\nHello, world.\n\n\
             2\n00:00:00,000 --> 01:00:00,000\nlong\n"
        );
        assert_eq!(
            to_vtt(&cues),
            "WEBVTT\n\n00:00:00.050 --> 00:00:02.013\nHello, world.\n\n\
             00:00:00.000 --> 01:00:00.000\nlong\n"
        );
    }
}
