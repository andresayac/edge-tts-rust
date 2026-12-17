//! Generates the audio and its subtitles in one call.

use edge_tts::EdgeTTS;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let result = EdgeTTS::new()
        .generate(
            "¿Cómo estás? ¡Qué bien! Esto es una prueba de subtítulos.",
            "es-CO-SalomeNeural",
            Default::default(),
        )
        .await?;

    let path = result.to_file("subtitles")?;
    std::fs::write("subtitles.srt", result.to_srt())?;
    std::fs::write("subtitles.vtt", result.to_vtt())?;
    println!(
        "Saved {}, about {:?}\n\n{}",
        path.display(),
        result.duration,
        result.to_srt()
    );
    Ok(())
}
