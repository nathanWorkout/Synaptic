use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat as SampleFormat_;
use std::sync::mpsc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Emitter;
use std::sync::{Arc, Mutex};
use webrtc_vad::{Vad, VadMode, SampleRate};
use hound::{WavWriter, WavSpec, SampleFormat};
use std::io::Cursor;
use std::time::{Instant, Duration};

/// En dessous de cette durée (dont ~0,5 s de silence final), c'est du bruit.
const MIN_PHRASE_SECONDS: f32 = 0.9;
/// Après une réponse, on peut enchaîner sans redire « Synaptic » pendant ce délai.
const FOLLOW_UP_WINDOW: Duration = Duration::from_secs(20);

/// Vrai pendant qu'une demande est traitée (IA + voix) : une seule à la fois.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Moment où l'assistant a fini de répondre pour la dernière fois.
static LAST_REPLY: Mutex<Option<Instant>> = Mutex::new(None);

/// Le mot d'activation, tel que Whisper peut l'écrire : Synaptic, sinaptique, synaptik…
fn contains_wake_word(text: &str) -> bool {
    let n = crate::tools::normalize(text);
    ["naptic", "naptiq", "naptik", "naptyc"].iter().any(|w| n.contains(w))
}

/// Décide quoi faire d'une phrase transcrite, et lance la réponse si elle s'adresse à Synaptic.
fn handle_phrase(app_handle: &tauri::AppHandle, text: String) {
    if crate::tools::normalize(&text).is_empty() {
        return; // "...", ponctuation seule
    }
    let in_follow_up = LAST_REPLY.lock().unwrap().map_or(false, |t| t.elapsed() < FOLLOW_UP_WINDOW);
    if !in_follow_up && !contains_wake_word(&text) {
        println!("[Audio] ignoré (pas de « Synaptic »)");
        return;
    }
    app_handle.emit("transcription", text.clone()).ok();

    BUSY.store(true, Ordering::Relaxed);
    let handle = app_handle.clone();
    std::thread::spawn(move || {
        let reply = crate::llm::ask(&text);
        println!("[{}] réponse: {:?}", crate::llm::provider_name(), reply);
        match reply {
            Ok(reply) => {
                handle.emit("assistant_reply", reply.clone()).ok();
                crate::tts::speak(&reply);
            }
            Err(e) => {
                handle.emit("assistant_reply", format!("⚠ {e}")).ok();
            }
        }
        *LAST_REPLY.lock().unwrap() = Some(Instant::now());
        BUSY.store(false, Ordering::Relaxed);
    });
}

pub fn record_and_transcribe(running: Arc<AtomicBool>, app_handle: tauri::AppHandle) {
    let host = cpal::default_host();
    let device = host.default_input_device().expect("no input device available");
    let config = device.default_input_config().expect("no configuration available");

    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;

    let (send, receive) = mpsc::channel::<Vec<f32>>();

    // Sous Linux (PipeWire/ALSA) le micro n'envoie pas forcément du f32 :
    // on convertit tout en f32 entre -1.0 et 1.0.
    let err_fn = |err: cpal::StreamError| eprintln!("[Audio] {}", err);
    let stream_config: cpal::StreamConfig = config.clone().into();
    let sample_format = config.sample_format();
    let stream = match sample_format {
        SampleFormat_::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _| { send.send(data.to_vec()).ok(); },
            err_fn, None),
        SampleFormat_::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _| {
                send.send(data.iter().map(|&s| s as f32 / 32768.0).collect()).ok();
            },
            err_fn, None),
        SampleFormat_::U16 => device.build_input_stream(
            &stream_config,
            move |data: &[u16], _| {
                send.send(data.iter().map(|&s| (s as f32 - 32768.0) / 32768.0).collect()).ok();
            },
            err_fn, None),
        SampleFormat_::I32 => device.build_input_stream(
            &stream_config,
            move |data: &[i32], _| {
                send.send(data.iter().map(|&s| s as f32 / 2147483648.0).collect()).ok();
            },
            err_fn, None),
        other => panic!("format audio du micro non supporté: {other:?}"),
    }.expect("stream error");

    stream.play().unwrap();
    println!("[Audio] micro: {:?} ({} Hz, {} canaux, {:?})", device.name().ok(), sample_rate, channels, sample_format);

    let mut vad = Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::LowBitrate);
    let frame_size = 320usize;

    let mut vad_buffer: Vec<f32> = Vec::new();
    let mut speech_buffer: Vec<f32> = Vec::new();
    let mut silence_frames = 0u32;
    let silence_threshold = 25u32;

    let api_key = std::env::var("GROQ_API_KEY").expect("GROQ_API_KEY not set");

    while running.load(Ordering::Relaxed) {
        let raw: Vec<f32> = receive.try_iter().flatten().collect();
        if raw.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }

        // Pendant que l'assistant parle, on jette l'audio du micro.
        if crate::tts::SPEAKING.load(Ordering::Relaxed) {
            vad_buffer.clear();
            speech_buffer.clear();
            silence_frames = 0;
            continue;
        }

        let mono: Vec<f32> = raw.chunks(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect();

        vad_buffer.extend(resample(mono, sample_rate));

        while vad_buffer.len() >= frame_size {
            let chunk: Vec<f32> = vad_buffer.drain(..frame_size).collect();
            let pcm: Vec<i16> = chunk.iter().map(|&s| (s * 32767.0) as i16).collect();

            let is_speech = vad.is_voice_segment(&pcm).unwrap_or(false);

            if is_speech {
                speech_buffer.extend_from_slice(&chunk);
                silence_frames = 0;
            } else if !speech_buffer.is_empty() {
                speech_buffer.extend_from_slice(&chunk);
                silence_frames += 1;

                if silence_frames >= silence_threshold {
                    let seconds = speech_buffer.len() as f32 / 16000.0;
                    if seconds < MIN_PHRASE_SECONDS {
                        // Bruit très court (clic, souffle) : inutile de gaspiller le quota Groq.
                    } else if BUSY.load(Ordering::Relaxed) {
                        println!("[Audio] ignoré: une demande est déjà en cours");
                    } else {
                        println!("[Audio] phrase détectée ({seconds:.1}s), envoi à Groq…");
                        if let Some(text) = transcribe_groq(&api_key, &speech_buffer) {
                            let trimmed = text.trim().to_string();
                            println!("[Groq] transcrit: {:?}", trimmed);
                            handle_phrase(&app_handle, trimmed);
                        }
                    }
                    speech_buffer.clear();
                    silence_frames = 0;
                }
            }
        }
    }
}

fn transcribe_groq(api_key: &str, buffer: &[f32]) -> Option<String> {
    let wav_bytes = encode_wav(buffer, 16000);

    let form = reqwest::blocking::multipart::Form::new()
        .part("file", reqwest::blocking::multipart::Part::bytes(wav_bytes)
            .file_name("audio.wav")
            .mime_str("audio/wav").ok()?)
        .text("model", "whisper-large-v3-turbo")
        .text("language", "fr")
        .text("response_format", "text");

    let client = reqwest::blocking::Client::new();
    let response = client
        .post("https://api.groq.com/openai/v1/audio/transcriptions")
        .header("Authorization", format!("Bearer {}", api_key))
        .multipart(form)
        .send().ok()?
        .text().ok()?;

    if response.contains("\"error\"") {
        println!("[Groq] erreur: {}", response);
        return None;
    }

    Some(response)
}

fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::new(&mut buf, spec).unwrap();
    for &s in samples {
        writer.write_sample((s * 32767.0) as i16).unwrap();
    }
    writer.finalize().unwrap();
    buf.into_inner()
}

fn resample(mono: Vec<f32>, sample_rate: u32) -> Vec<f32> {
    if sample_rate == 16000 { return mono; }
    let ratio = 16000.0 / sample_rate as f64;
    let new_len = (mono.len() as f64 * ratio) as usize;
    (0..new_len)
        .map(|i| {
            let src_idx = (i as f64 / ratio) as usize;
            mono[src_idx.min(mono.len() - 1)]
        })
        .collect()
}