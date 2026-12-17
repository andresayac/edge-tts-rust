//! Synthesizes a sentence to a file and lists the Spanish voices.

use edge_tts::{AUDIO_24KHZ_96KBITRATE_MONO_MP3, EdgeTTS, SynthesisOptions};

#[tokio::main]
async fn main() -> edge_tts::Result<()> {
    let mut tts = EdgeTTS::new();

    let voices = tts.voices_by_language("es").await?;
    println!("{} Spanish voices", voices.len());
    for v in voices.iter().take(5) {
        println!(" - {} ({})", v.short_name, v.friendly_name);
    }

    let options = SynthesisOptions::new()
        .rate("+10%")
        .pitch("-5Hz")
        .output_format(AUDIO_24KHZ_96KBITRATE_MONO_MP3);
    tts.synthesize(
        "Hola, ¿cómo estás? Esto es una prueba.",
        "es-CO-SalomeNeural",
        options,
    )
    .await?;

    let path = tts.to_file("hola")?;
    let info = tts.audio_info()?;
    println!(
        "Saved {}: {} bytes, about {:?}",
        path.display(),
        info.size,
        info.estimated_duration
    );
    for w in tts.word_boundaries() {
        println!("{:>10?}  {}", w.start(), w.text);
    }
    Ok(())
}
