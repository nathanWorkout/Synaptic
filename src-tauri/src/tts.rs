// Synthèse vocale.
// - Mode Gemini (gratuit) : speech-dispatcher via `spd-say` (voix système).
// - Mode ChatGPT : voix OpenAI, jouée avec `pw-play` (PipeWire).
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

/// Vrai pendant que l'assistant parle : le micro ignore alors ce qu'il entend,
/// sinon il transcrirait sa propre voix.
pub static SPEAKING: AtomicBool = AtomicBool::new(false);

/// Lit le texte à voix haute et bloque jusqu'à la fin de la lecture.
pub fn speak(text: &str) {
    SPEAKING.store(true, Ordering::Relaxed);
    println!("[TTS] lecture…");

    let used_openai = crate::llm::USE_OPENAI.load(Ordering::Relaxed)
        && match speak_openai(text) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("[TTS] voix OpenAI indisponible, repli sur spd-say: {e}");
                false
            }
        };

    if !used_openai {
        speak_system(text);
    }

    println!("[TTS] fin");
    SPEAKING.store(false, Ordering::Relaxed);
}

fn speak_system(text: &str) {
    if let Err(e) = Command::new("spd-say")
        .args(["--wait", "--language", "fr", "--", text])
        .status()
    {
        eprintln!("[TTS] impossible de lancer spd-say: {e}");
    }
}

fn speak_openai(text: &str) -> Result<(), String> {
    let key = std::env::var("OPENAI_API_KEY").map_err(|_| "OPENAI_API_KEY manquante".to_string())?;
    let voice = std::env::var("OPENAI_VOICE").unwrap_or_else(|_| "coral".to_string());

    let body = serde_json::json!({
        "model": "gpt-4o-mini-tts",
        "voice": voice,
        "input": text,
        "instructions": "Parle en français, d'un ton naturel, calme et chaleureux.",
        "response_format": "wav"
    });

    let response = reqwest::blocking::Client::new()
        .post("https://api.openai.com/v1/audio/speech")
        .bearer_auth(key)
        .json(&body)
        .send()
        .map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        return Err(format!("{}: {}", response.status(), response.text().unwrap_or_default()));
    }
    let audio = response.bytes().map_err(|e| e.to_string())?;

    let path = std::env::temp_dir().join("synaptic_tts.wav");
    std::fs::write(&path, &audio).map_err(|e| e.to_string())?;
    let status = Command::new("pw-play").arg(&path).status().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("pw-play a échoué ({status})"));
    }
    Ok(())
}
