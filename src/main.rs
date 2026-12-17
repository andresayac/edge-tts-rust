use std::{
    collections::HashMap,
    fs,
    io::{self, Read},
    path::Path,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

use edge_tts::{EdgeTTS, SynthesisOptions};

const USAGE: &str = "Usage: edge-tts <command> [options]

Commands:
  synthesize   Synthesize text to audio
  voice-list   List the available voices

Options:
  -V, --version   Print the version
  -h, --help      Print this help

Run \"edge-tts <command> --help\" for the options of a command.
";

const SYNTHESIZE_USAGE: &str = "Usage: edge-tts synthesize [options]

Options:
  -t, --text <text>       Text to convert to audio
  -f, --file <file>       Input file (text), or - to read from stdin
  -v, --voice <voice>     Voice to use (default \"en-US-AriaNeural\")
  -r, --rate <rate>       Rate of speech (default \"0%\")
  -l, --volume <volume>   Volume of speech (default \"0%\")
  -p, --pitch <pitch>     Pitch of speech (default \"0Hz\")
  -o, --output <output>   Output file name; the extension is added when missing (default \"output_<timestamp>\")
  --format <format>       Output format, e.g. audio-24khz-96kbitrate-mono-mp3
  --subtitles <file>      Write subtitles (.srt, or .vtt for WebVTT)
";

const VOICE_LIST_USAGE: &str = "Usage: edge-tts voice-list [options]

Options:
  --locale <locale>   Only voices whose locale starts with this, e.g. es or es-CO
  --gender <gender>   Only Male or Female voices
";

enum Failure {
    Help(&'static str),
    Usage(String, &'static str),
    Error(String),
}

impl<E: std::error::Error> From<E> for Failure {
    fn from(err: E) -> Self {
        Failure::Error(err.to_string())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    let result = match command.as_str() {
        "synthesize" => block_on(synthesize(&args[1..])),
        "voice-list" => block_on(voice_list(&args[1..])),
        "-V" | "--version" | "version" => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "-h" | "--help" | "help" => Err(Failure::Help(USAGE)),
        other => {
            eprint!("Error: unknown command {other:?}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Help(usage)) => {
            print!("{usage}");
            ExitCode::SUCCESS
        }
        Err(Failure::Usage(message, usage)) => {
            eprint!("Error: {message}\n\n{usage}");
            ExitCode::from(2)
        }
        Err(Failure::Error(message)) => {
            eprintln!("Error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn block_on<F: Future<Output = Result<(), Failure>>>(future: F) -> Result<(), Failure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(future)
}

/// Parses `-x value`, `--long value` and `--long=value` for the options in
/// `spec`, given as (short, long) names, and returns the values by long name.
fn parse_options(
    args: &[String],
    spec: &[(&str, &'static str)],
    usage: &'static str,
) -> Result<HashMap<&'static str, String>, Failure> {
    let mut values = HashMap::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "-h" || arg == "--help" {
            return Err(Failure::Help(usage));
        }
        let flag = arg.strip_prefix("--").or_else(|| arg.strip_prefix('-'));
        let Some(flag) = flag.filter(|f| !f.is_empty()) else {
            return Err(Failure::Usage(
                format!("unexpected argument {arg:?}"),
                usage,
            ));
        };
        let (name, inline) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (flag, None),
        };
        let Some(&(_, long)) = spec.iter().find(|(s, l)| name == *s || name == *l) else {
            return Err(Failure::Usage(format!("unknown option {arg:?}"), usage));
        };
        let Some(value) = inline.or_else(|| args.next().cloned()) else {
            return Err(Failure::Usage(
                format!("option {arg:?} needs a value"),
                usage,
            ));
        };
        values.insert(long, value);
    }
    Ok(values)
}

async fn synthesize(args: &[String]) -> Result<(), Failure> {
    let spec = [
        ("t", "text"),
        ("f", "file"),
        ("v", "voice"),
        ("r", "rate"),
        ("l", "volume"),
        ("p", "pitch"),
        ("o", "output"),
        ("", "format"),
        ("", "subtitles"),
    ];
    let mut values = parse_options(args, &spec, SYNTHESIZE_USAGE)?;
    let mut take = |name| values.remove(name).unwrap_or_default();
    let (text, file, voice) = (take("text"), take("file"), take("voice"));
    let (rate, volume, pitch) = (take("rate"), take("volume"), take("pitch"));
    let (output, format, subtitles) = (take("output"), take("format"), take("subtitles"));

    let text = match (text.is_empty(), file.as_str()) {
        (true, "") => return Err(Failure::Error("text (-t) or file (-f) is required".into())),
        (false, "") => text,
        (false, _) => {
            return Err(Failure::Error(
                "cannot use both text (-t) and file (-f) options".into(),
            ));
        }
        (true, "-") => {
            let mut text = String::new();
            io::stdin()
                .read_to_string(&mut text)
                .map_err(|err| Failure::Error(format!("reading stdin: {err}")))?;
            text
        }
        (true, path) => {
            let text = fs::read_to_string(path)
                .map_err(|err| Failure::Error(format!("reading file: {err}")))?;
            println!("Reading from file: {path}");
            text
        }
    };
    let voice = if voice.is_empty() {
        "en-US-AriaNeural".into()
    } else {
        voice
    };
    let output = if output.is_empty() {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        format!("output_{ms}")
    } else {
        output
    };

    let mut options = SynthesisOptions::new()
        .rate(or(rate, "0%"))
        .volume(or(volume, "0%"))
        .pitch(or(pitch, "0Hz"));
    if !format.is_empty() {
        options = options.output_format(format);
    }
    let mut tts = EdgeTTS::new();
    tts.synthesize(&text, &voice, options).await?;
    let path = tts.to_file(&output)?;
    println!("Audio file generated: {}", path.display());

    if !subtitles.is_empty() {
        let vtt = Path::new(&subtitles)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("vtt"));
        fs::write(&subtitles, if vtt { tts.to_vtt() } else { tts.to_srt() })?;
        println!("Subtitles generated: {subtitles}");
    }
    Ok(())
}

fn or(value: String, default: &str) -> String {
    if value.is_empty() {
        default.into()
    } else {
        value
    }
}

async fn voice_list(args: &[String]) -> Result<(), Failure> {
    let mut values = parse_options(args, &[("", "locale"), ("", "gender")], VOICE_LIST_USAGE)?;
    let locale = values.remove("locale").unwrap_or_default().to_lowercase();
    let gender = values.remove("gender").unwrap_or_default();

    let voices = EdgeTTS::new().voices().await?;
    println!("Available voices:");
    for v in voices {
        if !locale.is_empty() && !v.locale.to_lowercase().starts_with(&locale) {
            continue;
        }
        if !gender.is_empty() && !v.gender.eq_ignore_ascii_case(&gender) {
            continue;
        }
        println!(" - {}", v.short_name);
    }
    Ok(())
}
