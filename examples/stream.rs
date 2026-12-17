//! Writes the audio to a file as it arrives from the service.

use std::{fs::File, io::Write};

use edge_tts::EdgeTTS;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut out = File::create("stream.mp3")?;
    let mut tts = EdgeTTS::new();
    let text = "Streaming lets you play the first words before the last ones are synthesized.";

    let mut total = 0;
    let mut stream = tts.synthesize_stream(text, "en-US-AriaNeural", Default::default());
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        out.write_all(&chunk)?;
        total += chunk.len();
        println!("received {} bytes", chunk.len());
    }
    println!("wrote {total} bytes to stream.mp3");
    Ok(())
}
