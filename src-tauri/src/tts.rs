// Synthèse vocale, interruptible à tout moment (bouton Stop, Échap, ou « Synaptic » pendant qu'il parle).
// - Mode Gemini (gratuit) : speech-dispatcher via `spd-say` (voix système).
// - Mode ChatGPT : voix OpenAI, jouée avec `pw-play` (PipeWire).
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Vrai pendant que l'assistant parle.
pub static SPEAKING: AtomicBool = AtomicBool::new(false);
/// Demande d'arrêt en cours (pour ne pas enchaîner sur la lecture suivante).
static STOP: AtomicBool = AtomicBool::new(false);
/// Processus de lecture en cours (pw-play ou spd-say), pour pouvoir l'arrêter.
static PLAYER: Mutex<Option<Child>> = Mutex::new(None);

/// Coupe la parole à l'assistant.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
    if let Some(mut child) = PLAYER.lock().unwrap().take() {
        child.kill().ok();
        child.wait().ok();
    }
    Command::new("spd-say").arg("--cancel").stdout(Stdio::null()).stderr(Stdio::null()).status().ok();
}

/// Lit le texte à voix haute et bloque jusqu'à la fin (ou l'interruption).
pub fn speak(text: &str) {
    let text = clean_for_speech(text);
    if text.is_empty() {
        return;
    }
    STOP.store(false, Ordering::Relaxed);
    SPEAKING.store(true, Ordering::Relaxed);
    crate::status::set("speaking", "");

    let use_openai = crate::llm::USE_OPENAI.load(Ordering::Relaxed);
    let voice = std::env::var("OPENAI_VOICE").unwrap_or_else(|_| "marin".into());
    let done = use_openai && match speak_openai(&text, &voice) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("[TTS] voix OpenAI indisponible, repli sur la voix système: {e}");
            false
        }
    };
    if !done && !STOP.load(Ordering::Relaxed) {
        speak_system(&text);
    }

    SPEAKING.store(false, Ordering::Relaxed);
    crate::audio::spoke_now();
    crate::status::set("idle", "");
}

/// Pour l'aperçu des voix dans les réglages.
pub fn preview(voice: &str) -> Result<(), String> {
    if std::env::var("OPENAI_API_KEY").is_err() {
        return Err("Ajoute ta clé OpenAI pour écouter les voix.".into());
    }
    STOP.store(false, Ordering::Relaxed);
    SPEAKING.store(true, Ordering::Relaxed);
    let r = speak_openai("Salut, je suis Synaptic. C'est cette voix que tu entendras.", voice);
    SPEAKING.store(false, Ordering::Relaxed);
    r
}

/// Retire ce qui se lit mal à voix haute (markdown, liens, emojis).
fn clean_for_speech(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '*' | '#' | '`' | '_' | '[' | ']') && (*c as u32) < 0x1F000)
        .collect::<String>()
        .trim()
        .to_string()
}

fn play(mut cmd: Command) -> Result<(), String> {
    let child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| e.to_string())?;
    *PLAYER.lock().unwrap() = Some(child);
    wait_player();
    Ok(())
}

/// Attend la fin du lecteur en cours (sans garder le verrou, pour que stop() puisse le tuer).
fn wait_player() {
    loop {
        let finished = match PLAYER.lock().unwrap().as_mut() {
            Some(c) => c.try_wait().map(|s| s.is_some()).unwrap_or(true),
            None => true, // arrêté par stop()
        };
        if finished {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    if let Some(mut c) = PLAYER.lock().unwrap().take() {
        c.wait().ok();
    }
}

fn speak_system(text: &str) {
    let mut cmd = Command::new("spd-say");
    cmd.args(["--wait", "--language", "fr", "--", text]);
    if let Err(e) = play(cmd) {
        eprintln!("[TTS] impossible de lancer spd-say: {e}");
    }
}

/// Voix OpenAI en streaming : le son (PCM 24 kHz mono) est joué au fur et à mesure qu'il arrive,
/// au lieu d'attendre le fichier complet (environ 1 s de gagnée, plus sur les longues réponses).
fn speak_openai(text: &str, voice: &str) -> Result<(), String> {
    use std::io::{Read, Write};
    let started = std::time::Instant::now();
    let key = std::env::var("OPENAI_API_KEY").map_err(|_| "OPENAI_API_KEY manquante".to_string())?;
    let body = serde_json::json!({
        "model": "gpt-4o-mini-tts",
        "voice": voice,
        "input": text,
        "instructions": "Parle en français, d'un ton naturel, calme et chaleureux.",
        "response_format": "pcm"
    });
    let mut response = reqwest::blocking::Client::builder()
        .timeout(None)
        .build()
        .map_err(|e| e.to_string())?
        .post("https://api.openai.com/v1/audio/speech")
        .bearer_auth(key)
        .json(&body)
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("{}: {}", response.status(), response.text().unwrap_or_default()));
    }
    crate::usage::tts(text.chars().count());
    if STOP.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut child = Command::new("pw-cat")
        .args(["--playback", "--raw", "--format", "s16", "--rate", "24000", "--channels", "1"])
        .args(crate::echo::player_target())
        .arg("-")
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("pw-cat : {e}"))?;
    let mut sink = child.stdin.take().ok_or("pw-cat : entrée indisponible")?;
    *PLAYER.lock().unwrap() = Some(child);
    // Le téléchargement alimente le lecteur pendant qu'il joue.
    let mut buf = [0u8; 8192];
    let mut first = true;
    loop {
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        match response.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if first {
                    first = false;
                    println!("[TTS] premier son après {} ms", started.elapsed().as_millis());
                }
                if sink.write_all(&buf[..n]).is_err() {
                    break; // lecteur arrêté (stop())
                }
            }
            Err(e) => {
                eprintln!("[TTS] flux interrompu : {e}");
                break;
            }
        }
    }
    drop(sink); // fin du flux : le lecteur finit de jouer ce qu'il a reçu
    wait_player();
    Ok(())
}
