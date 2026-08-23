use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Emitter;
use std::sync::Arc;
use webrtc_vad::{Vad, VadMode, SampleRate};
use hound::{WavWriter, WavSpec, SampleFormat};
use std::io::Cursor;
use std::time::{Instant, Duration};

pub fn record_and_transcribe(running: Arc<AtomicBool>, app_handle: tauri::AppHandle) {
    let host = cpal::default_host();
    let device = host.default_input_device().expect("no input device available");
    let config = device.default_input_config().expect("no configuration available");

    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;

    let (send, receive) = mpsc::channel::<Vec<f32>>();

    let stream = device.build_input_stream(
        &config.into(),
        move |data: &[f32], _| { send.send(data.to_vec()).ok(); },
        move |err| eprintln!("{}", err),
        None
    ).expect("stream error");

    stream.play().unwrap();

    let mut vad = Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::LowBitrate);
    let frame_size = 320usize;

    let mut vad_buffer: Vec<f32> = Vec::new();
    let mut speech_buffer: Vec<f32> = Vec::new();
    let mut silence_frames = 0u32;
    let silence_threshold = 25u32;

    let api_key = std::env::var("GROQ_API_KEY").expect("GROQ_API_KEY not set");
    let mut last_gemini_call = Instant::now() - Duration::from_secs(10);

    while running.load(Ordering::Relaxed) {
        let raw: Vec<f32> = receive.try_iter().flatten().collect();
        if raw.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(10));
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
                    if let Some(text) = transcribe_groq(&api_key, &speech_buffer) {
                        let trimmed = text.trim().to_string();
                        if !trimmed.is_empty() {
                            app_handle.emit("transcription", trimmed.clone()).ok();

                            if last_gemini_call.elapsed() >= Duration::from_secs(4) {
                                last_gemini_call = Instant::now();
                                let gemini_key = std::env::var("GEMINI_API_KEY").expect("GEMINI_API_KEY not set");
                                let handle = app_handle.clone();
                                std::thread::spawn(move || {
                                    if let Some(reply) = crate::llm::ask_gemini(&gemini_key, &trimmed) {
                                        handle.emit("gemini_reply", reply).ok();
                                    }
                                });
                            }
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