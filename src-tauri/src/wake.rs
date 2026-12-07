// Détection LOCALE du mot d'activation « Synaptic » avec whisper.cpp.
//
// Chaque phrase captée est d'abord transcrite sur le PC (modèle « base » quantifié, ~60 Mo,
// téléchargé une fois dans ~/.local/share/synaptic/models). Rien n'est envoyé à Groq tant
// que « Synaptic » n'a pas été entendu : plus privé, et ça préserve le quota.
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

const MODEL_FILE: &str = "ggml-base-q5_1.bin";
const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin";

/// 0 = absent, 1 = téléchargement, 2 = prêt, 3 = erreur
static STATE: AtomicU8 = AtomicU8::new(0);
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
static CONTEXT: OnceLock<Mutex<WhisperContext>> = OnceLock::new();

fn model_path() -> PathBuf {
    let data = std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| crate::tools::home().join(".local/share"));
    data.join("synaptic/models").join(MODEL_FILE)
}

pub fn state_name() -> &'static str {
    match STATE.load(Ordering::Relaxed) {
        1 => "downloading",
        2 => "ready",
        3 => "error",
        _ => "missing",
    }
}

fn announce(progress: f32, detail: &str) {
    crate::status::emit("wake_model", serde_json::json!({
        "state": state_name(), "progress": progress, "detail": detail
    }));
}

/// Le mot d'activation, tel que Whisper peut l'écrire : Synaptic, sinaptique, synaptik…
pub fn contains_wake_word(text: &str) -> bool {
    let n = crate::tools::normalize(text);
    ["naptic", "naptiq", "naptik", "naptyc", "napsic", "naptix"].iter().any(|w| n.contains(w))
}

/// Vrai si la phrase ne contient QUE le mot d'activation (« Synaptic ? »).
pub fn only_wake_word(text: &str) -> bool {
    let n = crate::tools::normalize(text);
    let stripped = ["synaptique", "sinaptique", "synaptic", "sinaptic", "synaptik", "sinaptik", "ok", "hey", "he", "dis"]
        .iter()
        .fold(n, |acc, w| acc.replace(w, ""));
    stripped.chars().count() <= 2
}

/// Charge le modèle s'il est présent, sinon le télécharge (en arrière-plan).
pub fn prepare() {
    let path = model_path();
    if path.exists() {
        load(&path);
        return;
    }
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        STATE.store(1, Ordering::Relaxed);
        announce(0.0, "Téléchargement du modèle de détection (≈60 Mo)…");
        match download(&path) {
            Ok(()) => load(&path),
            Err(e) => {
                STATE.store(3, Ordering::Relaxed);
                announce(0.0, &format!("Téléchargement impossible : {e}"));
            }
        }
        DOWNLOADING.store(false, Ordering::SeqCst);
    });
}

fn download(path: &PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut resp = reqwest::blocking::Client::builder()
        .timeout(None)
        .build().map_err(|e| e.to_string())?
        .get(MODEL_URL).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0) as f32;
    let part = path.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 16];
    let (mut got, mut last) = (0usize, 0.0f32);
    loop {
        let n = resp.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        got += n;
        let p = if total > 0.0 { got as f32 / total } else { 0.0 };
        if p - last >= 0.02 {
            last = p;
            announce(p, "Téléchargement du modèle de détection…");
        }
    }
    if got < 10_000_000 {
        std::fs::remove_file(&part).ok();
        return Err("fichier incomplet".into());
    }
    std::fs::rename(&part, path).map_err(|e| e.to_string())
}

fn load(path: &PathBuf) {
    if CONTEXT.get().is_some() {
        STATE.store(2, Ordering::Relaxed);
        announce(1.0, "Détection locale prête");
        return;
    }
    whisper_rs::install_logging_hooks(); // évite que whisper.cpp inonde le terminal
    match WhisperContext::new_with_params(path, WhisperContextParameters::default()) {
        Ok(ctx) => {
            CONTEXT.set(Mutex::new(ctx)).ok();
            STATE.store(2, Ordering::Relaxed);
            announce(1.0, "Détection locale prête");
            println!("[Wake] modèle local chargé");
        }
        Err(e) => {
            STATE.store(3, Ordering::Relaxed);
            announce(0.0, &format!("Modèle illisible : {e}"));
        }
    }
}

pub fn ready() -> bool {
    STATE.load(Ordering::Relaxed) == 2
}

/// Transcrit localement (16 kHz mono). None si le modèle n'est pas prêt.
pub fn transcribe(samples: &[f32]) -> Option<String> {
    let ctx = CONTEXT.get()?.lock().ok()?;
    let mut state = ctx.create_state().ok()?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("fr"));
    params.set_initial_prompt("Synaptic");
    params.set_n_threads(std::thread::available_parallelism().map(|n| n.get().min(4) as i32).unwrap_or(4));
    params.set_no_context(true);
    params.set_single_segment(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_suppress_blank(true);

    // whisper.cpp veut au moins 1 s d'audio : on complète avec du silence.
    let mut audio = samples.to_vec();
    if audio.len() < 16_000 {
        audio.resize(16_000 + 1600, 0.0);
    }
    state.full(params, &audio).ok()?;
    let text: String = state
        .as_iter()
        .filter_map(|s| s.to_str_lossy().ok().map(|c| c.to_string()))
        .collect::<Vec<_>>()
        .join(" ");
    Some(text.trim().to_string())
}
