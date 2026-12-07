// Écoute du micro et déroulé d'une demande.
//
//   micro -> VAD (détection de voix) -> phrase
//     -> [mot d'activation détecté LOCALEMENT, ou « écoute maintenant », ou suite de conversation]
//     -> transcription Groq -> IA (+ outils) -> voix
//
// Rien ne part sur internet tant que « Synaptic » n'a pas été entendu (si la détection
// locale est activée et prête).
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat as SampleFormat_;
use hound::{SampleFormat, WavSpec, WavWriter};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use webrtc_vad::{SampleRate, Vad, VadMode};

use crate::{settings, status, tts, wake};

/// En dessous de cette durée (dont ~0,5 s de silence final), c'est du bruit.
const MIN_PHRASE_SECONDS: f32 = 0.9;

/// Une demande est en cours (IA + voix) : une seule à la fois.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Micro coupé par l'utilisateur.
pub static MUTED: AtomicBool = AtomicBool::new(false);
/// La prochaine phrase est prise sans mot d'activation (bouton Parler, raccourci, « Synaptic ? »).
static LISTEN_NOW: AtomicBool = AtomicBool::new(false);
/// Moment où l'assistant a fini de répondre pour la dernière fois.
static LAST_REPLY: Mutex<Option<Instant>> = Mutex::new(None);

fn idle_status() {
    if MUTED.load(Ordering::Relaxed) {
        status::set("muted", "Micro coupé");
    } else if LISTEN_NOW.load(Ordering::Relaxed) {
        status::set("listening", "Je t'écoute");
    } else {
        status::set("idle", "Dis « Synaptic »");
    }
}

pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
    if muted {
        LISTEN_NOW.store(false, Ordering::Relaxed);
    }
    if !BUSY.load(Ordering::Relaxed) {
        idle_status();
    }
}

/// Bouton « Parler » / raccourci : la prochaine phrase est prise directement.
pub fn listen_now() {
    if tts::SPEAKING.load(Ordering::Relaxed) {
        tts::stop();
    }
    MUTED.store(false, Ordering::Relaxed);
    LISTEN_NOW.store(true, Ordering::Relaxed);
    status::set("listening", "Je t'écoute");
}

/// Commande tapée au clavier dans l'interface.
pub fn submit_text(text: String) -> Result<(), String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Ok(());
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Une demande est déjà en cours.".into());
    }
    std::thread::spawn(move || run_request(text));
    Ok(())
}

/// Bruit transcrit (musique, silence, hallucinations classiques de Whisper) : jamais envoyé à l'IA.
fn is_noise(text: &str) -> bool {
    let t = text.trim();
    let n = crate::tools::normalize(t);
    let letters = n.chars().filter(|c| c.is_alphabetic()).count();
    letters < 2
        || (t.starts_with('[') || t.starts_with('(') || t.starts_with('*')) && t.len() < 40
        || ["sous titres", "sous-titres", "merci d avoir regarde", "abonnez vous", "amara org", "musique"]
            .iter()
            .any(|h| n.contains(h) && letters < 60)
}

fn in_follow_up() -> bool {
    let window = Duration::from_secs(settings::get().follow_up_seconds);
    LAST_REPLY.lock().unwrap().map_or(false, |t| t.elapsed() < window)
}

/// Déroulé complet d'une demande (BUSY doit déjà être à true).
fn run_request(text: String) {
    LISTEN_NOW.store(false, Ordering::Relaxed);
    status::push("user", &text, None, true);
    crate::guard::on_user_message(&text);
    status::set("thinking", "");
    let reply = crate::llm::ask(&text);
    println!("[{}] réponse: {:?}", crate::llm::provider_name(), reply);
    match reply {
        Ok(reply) => {
            status::push("assistant", &reply, None, true);
            tts::speak(&reply);
        }
        Err(e) => status::push("error", &e, None, false),
    }
    *LAST_REPLY.lock().unwrap() = Some(Instant::now());
    BUSY.store(false, Ordering::SeqCst);
    idle_status();
}

/// Une phrase vient d'être captée : décide quoi en faire.
fn on_phrase(segment: Vec<f32>) {
    let local_on = settings::get().local_wake_word && wake::ready();

    // Il parle : on n'écoute que « Synaptic » (localement) pour lui couper la parole.
    if tts::SPEAKING.load(Ordering::Relaxed) {
        if local_on && wake::transcribe(&segment).map_or(false, |t| wake::contains_wake_word(&t)) {
            tts::stop();
            LISTEN_NOW.store(true, Ordering::Relaxed);
            status::push("info", "Interrompu", None, true);
        }
        return;
    }
    if BUSY.load(Ordering::Relaxed) {
        return;
    }

    let asked = LISTEN_NOW.load(Ordering::Relaxed);
    let direct = asked || in_follow_up();
    // Fenêtre d'enchaînement : on vérifie quand même en local que c'est bien de la parole,
    // pour que la musique ou la télé ne déclenchent ni Groq ni l'IA.
    if !asked && direct && local_on {
        let local = wake::transcribe(&segment).unwrap_or_default();
        if is_noise(&local) {
            println!("[Audio] bruit ignoré : {local:?}");
            return;
        }
    }
    if !direct && local_on {
        let local = wake::transcribe(&segment).unwrap_or_default();
        println!("[Wake] local: {local:?}");
        if !wake::contains_wake_word(&local) {
            return; // rien n'est envoyé
        }
        if wake::only_wake_word(&local) {
            listen_now(); // « Synaptic ? » -> « Je t'écoute », la phrase suivante est la demande
            return;
        }
    }

    let Some(key) = std::env::var("GROQ_API_KEY").ok().filter(|k| !k.trim().is_empty()) else {
        status::set("error", "Clé Groq manquante : ajoute-la dans les réglages");
        return;
    };
    BUSY.store(true, Ordering::SeqCst);
    status::set("thinking", "Transcription…");
    std::thread::spawn(move || {
        let text = transcribe_groq(&key, &segment).map(|t| t.trim().to_string());
        match text {
            Err(e) => {
                status::push("error", &format!("Transcription impossible : {e}"), None, false);
            }
            Ok(t) if is_noise(&t) => println!("[Audio] bruit ignoré : {t:?}"),
            Ok(t) if !direct && !wake::contains_wake_word(&t) => {
                println!("[Audio] ignoré (pas de « Synaptic ») : {t:?}");
            }
            Ok(t) if !direct && wake::only_wake_word(&t) => {
                BUSY.store(false, Ordering::SeqCst);
                listen_now();
                return;
            }
            Ok(t) => {
                run_request(t);
                return;
            }
        }
        BUSY.store(false, Ordering::SeqCst);
        idle_status();
    });
}

/// Boucle d'écoute (thread dédié). Ne plante jamais : en cas de problème, affiche l'erreur et réessaie.
pub fn record_and_transcribe(running: Arc<AtomicBool>) {
    idle_status();
    while running.load(Ordering::Relaxed) {
        if let Err(e) = listen(&running) {
            eprintln!("[Audio] {e}");
            status::set("error", &e);
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

fn listen(running: &Arc<AtomicBool>) -> Result<(), String> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or("Aucun micro détecté")?;
    let config = device.default_input_config().map_err(|e| format!("Micro inutilisable : {e}"))?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let (send, receive) = mpsc::channel::<Vec<f32>>();

    // Sous Linux (PipeWire/ALSA) le micro n'envoie pas forcément du f32 : on convertit tout.
    let err_fn = |err: cpal::StreamError| eprintln!("[Audio] {}", err);
    let stream_config: cpal::StreamConfig = config.clone().into();
    let stream = match config.sample_format() {
        SampleFormat_::F32 => device.build_input_stream(&stream_config,
            move |d: &[f32], _| { send.send(d.to_vec()).ok(); }, err_fn, None),
        SampleFormat_::I16 => device.build_input_stream(&stream_config,
            move |d: &[i16], _| { send.send(d.iter().map(|&s| s as f32 / 32768.0).collect()).ok(); }, err_fn, None),
        SampleFormat_::U16 => device.build_input_stream(&stream_config,
            move |d: &[u16], _| { send.send(d.iter().map(|&s| (s as f32 - 32768.0) / 32768.0).collect()).ok(); }, err_fn, None),
        SampleFormat_::I32 => device.build_input_stream(&stream_config,
            move |d: &[i32], _| { send.send(d.iter().map(|&s| s as f32 / 2147483648.0).collect()).ok(); }, err_fn, None),
        other => return Err(format!("Format audio du micro non supporté : {other:?}")),
    }
    .map_err(|e| format!("Impossible d'ouvrir le micro : {e}"))?;
    stream.play().map_err(|e| format!("Impossible de démarrer le micro : {e}"))?;
    println!("[Audio] micro: {:?} ({sample_rate} Hz, {channels} canaux)", device.name().ok());
    if status::current()["state"] == "error" {
        idle_status();
    }

    let mut vad = Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::LowBitrate);
    let frame_size = 320usize;
    let mut vad_buffer: Vec<f32> = Vec::new();
    let mut speech: Vec<f32> = Vec::new();
    let mut silence_frames = 0u32;
    let mut last_level = Instant::now();
    let mut level_peak = 0f32;

    while running.load(Ordering::Relaxed) {
        let raw: Vec<f32> = receive.try_iter().flatten().collect();
        if raw.is_empty() {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if MUTED.load(Ordering::Relaxed) {
            vad_buffer.clear();
            speech.clear();
            continue;
        }
        let mono: Vec<f32> = raw.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect();

        // Niveau sonore pour l'animation (~25 fois par seconde).
        let rms = (mono.iter().map(|s| s * s).sum::<f32>() / mono.len().max(1) as f32).sqrt();
        level_peak = level_peak.max(rms);
        if last_level.elapsed() >= Duration::from_millis(40) {
            status::level((level_peak * 6.0).min(1.0));
            level_peak = 0.0;
            last_level = Instant::now();
        }

        vad_buffer.extend(resample(mono, sample_rate));
        while vad_buffer.len() >= frame_size {
            let chunk: Vec<f32> = vad_buffer.drain(..frame_size).collect();
            let pcm: Vec<i16> = chunk.iter().map(|&s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
            if vad.is_voice_segment(&pcm).unwrap_or(false) {
                if speech.is_empty() && LISTEN_NOW.load(Ordering::Relaxed) && !BUSY.load(Ordering::Relaxed) {
                    status::set("hearing", "");
                }
                speech.extend_from_slice(&chunk);
                silence_frames = 0;
            } else if !speech.is_empty() {
                speech.extend_from_slice(&chunk);
                silence_frames += 1;
                if silence_frames >= 25 {
                    let segment = std::mem::take(&mut speech);
                    silence_frames = 0;
                    if segment.len() as f32 / 16000.0 >= MIN_PHRASE_SECONDS {
                        on_phrase(segment);
                    } else if status::current()["state"] == "hearing" {
                        idle_status();
                    }
                }
            }
        }
    }
    Ok(())
}

fn transcribe_groq(api_key: &str, buffer: &[f32]) -> Result<String, String> {
    let wav_bytes = encode_wav(buffer, 16000);
    let part = reqwest::blocking::multipart::Part::bytes(wav_bytes)
        .file_name("audio.wav")
        .mime_str("audio/wav")
        .map_err(|e| e.to_string())?;
    let form = reqwest::blocking::multipart::Form::new()
        .part("file", part)
        .text("model", "whisper-large-v3-turbo")
        .text("language", "fr")
        .text("prompt", "Synaptic")
        .text("response_format", "text");
    let response = reqwest::blocking::Client::new()
        .post("https://api.groq.com/openai/v1/audio/transcriptions")
        .bearer_auth(api_key)
        .multipart(form)
        .send()
        .map_err(|e| format!("Groq injoignable ({e})"))?;
    let ok = response.status().is_success();
    let body = response.text().map_err(|e| e.to_string())?;
    if !ok || body.contains("\"error\"") {
        let msg = serde_json::from_str::<serde_json::Value>(&body).ok()
            .and_then(|v| v["error"]["message"].as_str().map(String::from))
            .unwrap_or(body);
        return Err(format!("Groq : {msg}"));
    }
    Ok(body)
}

fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    let spec = WavSpec { channels: 1, sample_rate, bits_per_sample: 16, sample_format: SampleFormat::Int };
    if let Ok(mut writer) = WavWriter::new(&mut buf, spec) {
        for &s in samples {
            writer.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16).ok();
        }
        writer.finalize().ok();
    }
    buf.into_inner()
}

fn resample(mono: Vec<f32>, sample_rate: u32) -> Vec<f32> {
    if sample_rate == 16000 || mono.is_empty() {
        return mono;
    }
    let ratio = 16000.0 / sample_rate as f64;
    let new_len = (mono.len() as f64 * ratio) as usize;
    (0..new_len).map(|i| mono[((i as f64 / ratio) as usize).min(mono.len() - 1)]).collect()
}
