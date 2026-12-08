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
/// Demandes enchaînées d'affilée sans redire « Synaptic » (garde-fou anti-boucle).
static FOLLOW_UPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const MAX_FOLLOW_UPS: u32 = 3;
/// Réponse de l'IA qui veut dire « ce n'était pas pour moi » : rien n'est dit ni affiché.
const SILENT_REPLY: &str = "[silence]";

/// Dictée en cours : chaque phrase est tapée dans la fenêtre active, sans « Synaptic ».
static DICTATION: AtomicBool = AtomicBool::new(false);
static DICTATION_LAST: Mutex<Option<Instant>> = Mutex::new(None);
/// Sans rien dicter pendant ce temps, la dictée s'arrête toute seule.
const DICTATION_TIMEOUT: Duration = Duration::from_secs(90);

/// En train de transcrire, de réfléchir ou de parler.
pub fn busy() -> bool {
    BUSY.load(Ordering::Relaxed) || tts::SPEAKING.load(Ordering::Relaxed)
}

pub fn start_dictation() {
    DICTATION.store(true, Ordering::Relaxed);
    *DICTATION_LAST.lock().unwrap() = Some(Instant::now());
    LISTEN_NOW.store(false, Ordering::Relaxed);
    *LAST_REPLY.lock().unwrap() = None;
    println!("[Dictée] début");
    status::emit("dictation", true);
    // Arrêt automatique après un long silence.
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(2));
        if !DICTATION.load(Ordering::Relaxed) {
            return;
        }
        let idle = DICTATION_LAST.lock().unwrap().map(|t| t.elapsed() > DICTATION_TIMEOUT).unwrap_or(true);
        if idle && !BUSY.load(Ordering::Relaxed) {
            stop_dictation("Dictée arrêtée (plus rien entendu)");
            return;
        }
    });
}

fn stop_dictation(message: &str) {
    if DICTATION.swap(false, Ordering::Relaxed) {
        println!("[Dictée] fin");
        status::emit("dictation", false);
        crate::chime::play_always();
        status::push("info", message, None, true);
        idle_status();
    }
}

/// « fin de dictée », « arrête la dictée », « stop dictée »…
fn ends_dictation(text: &str) -> bool {
    let n = crate::tools::normalize(text);
    (n.contains("dictee") || n.contains("dicte")) && ["fin", "arrete", "stop", "termine", "finila", "cestfini"].iter().any(|w| n.contains(w))
        && n.len() < 40
}

/// Phrase dictée -> texte tapé (« à la ligne » devient un retour à la ligne).
fn dictated_text(text: &str) -> String {
    let mut t = text.trim().to_string();
    for (from, to) in [("À la ligne.", "\n"), ("à la ligne.", "\n"), ("À la ligne,", "\n"), ("à la ligne,", "\n"),
                       ("À la ligne", "\n"), ("à la ligne", "\n"), ("Nouvelle ligne.", "\n"), ("nouvelle ligne.", "\n"),
                       ("Nouvelle ligne", "\n"), ("nouvelle ligne", "\n"), ("Nouveau paragraphe.", "\n\n"),
                       ("nouveau paragraphe.", "\n\n"), ("Nouveau paragraphe", "\n\n"), ("nouveau paragraphe", "\n\n")] {
        t = t.replace(from, to);
    }
    let t = t.replace("\n ", "\n").replace(" \n", "\n");
    if t.ends_with('\n') { t } else { format!("{t} ") }
}

fn dictate(segment: Vec<f32>, key: String) {
    BUSY.store(true, Ordering::SeqCst);
    status::set("thinking", "Dictée…");
    std::thread::spawn(move || {
        let heard = transcribe_groq(&key, &segment).map(|t| t.trim().to_string());
        println!("[Dictée] entendu ({:.1} s) : {heard:?}", segment.len() as f32 / 16000.0);
        match heard {
            Err(e) => status::push("error", &format!("Transcription impossible : {e}"), None, false),
            Ok(t) if ends_dictation(&t) || is_stop(&t) => {
                println!("[Dictée] arrêt demandé : {t:?}");
                BUSY.store(false, Ordering::SeqCst);
                stop_dictation("Dictée terminée");
                return;
            }
            Ok(t) if is_noise(&t) || t.is_empty() => println!("[Dictée] bruit ignoré : {t:?}"),
            Ok(t) => {
                *DICTATION_LAST.lock().unwrap() = Some(Instant::now());
                let class = std::process::Command::new("kdotool").args(["getactivewindow", "getwindowclassname"])
                    .output().map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase()).unwrap_or_default();
                if class.contains("synaptic") {
                    status::push("info", "Dictée : clique d'abord dans la fenêtre où écrire", None, false);
                } else {
                    let typed = dictated_text(&t);
                    println!("[Dictée] {typed:?}");
                    status::emit("dictation-typing", typed.chars().count());
                    if let Err(e) = crate::visible::type_here(&typed, class.contains("konsole")) {
                        status::push("error", &format!("Dictée : {e}"), None, false);
                    } else {
                        status::push("user", &format!("✎ {}", t), None, true);
                    }
                }
            }
        }
        BUSY.store(false, Ordering::SeqCst);
        idle_status();
    });
}

fn idle_status() {
    if MUTED.load(Ordering::Relaxed) {
        status::set("muted", "Micro coupé");
    } else if DICTATION.load(Ordering::Relaxed) {
        status::set("listening", "Dictée : parle, dis « fin de dictée » pour arrêter");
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
    crate::chime::play();
}

/// Commande tapée au clavier dans l'interface.
pub fn submit_text(text: String) -> Result<(), String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Ok(());
    }
    if DICTATION.load(Ordering::Relaxed) && (ends_dictation(&text) || is_stop(&text)) {
        stop_dictation("Dictée terminée");
        return Ok(());
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Une demande est déjà en cours.".into());
    }
    std::thread::spawn(move || run_request(text, false));
    Ok(())
}

/// Bruit transcrit (musique, silence, hallucinations classiques de Whisper) : jamais envoyé à l'IA.
fn is_noise(text: &str) -> bool {
    let t = text.trim();
    let n = crate::tools::normalize(t);
    let letters = n.chars().filter(|c| c.is_alphabetic()).count();
    // `normalize` colle tout (plus d'espaces ni d'accents) : les motifs s'écrivent donc collés.
    const HALLUCINATIONS: &[&str] = &[
        "soustitr", "radiocanada", "amaraorg", "mercidavoirregarde", "mercidemavoirregarde",
        "abonnezvous", "abonnetoi", "nouvellevideo", "cettevideo", "prochainevideo",
    ];
    // Bruit seulement s'ils sont SEULS (« mets de la musique » est une vraie demande).
    const ALONE: &[&str] = &["musique", "applaudissements", "rires", "soupir", "merci", "mercibeaucoup"];
    letters < 2
        || (t.starts_with('[') || t.starts_with('(') || t.starts_with('*')) && t.len() < 40
        || HALLUCINATIONS.iter().any(|h| n.contains(h) && letters < 80)
        || ALONE.contains(&n.as_str())
}

/// « Tais-toi », « chut », « stop »… (avec ou sans « Synaptic »).
fn is_stop(text: &str) -> bool {
    let n = crate::tools::normalize(text);
    let rest = ["synaptique", "sinaptique", "synaptic", "sinaptic", "synaptik", "ok", "hey"]
        .iter()
        .fold(n.clone(), |acc, w| acc.replace(w, ""));
    ["taistoi", "taisezvous", "tetais", "chut", "fermela", "laferme", "arretedeparler", "arretetoi", "taisoi"]
        .iter()
        .any(|w| rest.contains(w))
        || ["stop", "arrete", "silence", "cestbon", "stopstop", "ftg"].contains(&rest.as_str())
}

/// Se tait et arrête d'écouter la suite : il faudra redire « Synaptic ».
fn hush() {
    tts::stop();
    LISTEN_NOW.store(false, Ordering::Relaxed);
    *LAST_REPLY.lock().unwrap() = None;
    FOLLOW_UPS.store(0, Ordering::Relaxed);
    println!("[Audio] « tais-toi » : silence");
    status::push("info", "D'accord, je me tais", None, true);
    idle_status();
}

/// La phrase a commencé pendant qu'il parlait (ou dans les 0,3 s après) : c'est presque toujours
/// sa propre voix renvoyée par les haut-parleurs.
/// Morceau court incompris, gardé 2 s pour être recollé au suivant.
static PENDING: Mutex<Option<(Vec<f32>, Instant)>> = Mutex::new(None);

/// Fin de la dernière fois qu'il a parlé (réponse, rappel…), pour reconnaître l'écho de sa voix.
static LAST_SPOKE: Mutex<Option<Instant>> = Mutex::new(None);

pub fn spoke_now() {
    *LAST_SPOKE.lock().unwrap() = Some(Instant::now());
}

fn started_during_reply(segment_len: usize) -> bool {
    let reply = *LAST_REPLY.lock().unwrap();
    let spoke = *LAST_SPOKE.lock().unwrap();
    let Some(end) = reply.max(spoke) else { return false };
    let length = Duration::from_secs_f32(segment_len as f32 / 16000.0);
    Instant::now().checked_sub(length).map_or(false, |start| start < end + Duration::from_millis(300))
}

fn in_follow_up() -> bool {
    let window = Duration::from_secs(settings::get().follow_up_seconds);
    LAST_REPLY.lock().unwrap().map_or(false, |t| t.elapsed() < window)
}

/// Déroulé complet d'une demande (BUSY doit déjà être à true).
fn run_request(text: String, follow_up: bool) {
    LISTEN_NOW.store(false, Ordering::Relaxed);
    println!("[Demande] {text:?}");
    crate::guard::on_user_message(&text);
    status::set("thinking", "");
    if !follow_up {
        status::push("user", &text, None, true);
    }
    // Phrase captée sans « Synaptic » : l'IA peut décider que ce n'était pas pour elle.
    // « Routine travail » : les étapes écrites dans les Réglages, exécutées par l'IA.
    let routine = crate::routines::find(&text);
    if let Some(r) = &routine {
        println!("[Routine] {}", r.nom);
    }
    // Commandes simples (heure, date, volume, pause, suivant, micro) : traitées sur le PC, sans IA.
    let local = if routine.is_none() { crate::local::handle(&text) } else { None };
    if let Some(r) = &local {
        println!("[Local] {text:?} -> {r:?}");
        crate::llm::remember(&text, r);
    }
    let question = if let Some(r) = &routine {
        crate::routines::instructions(r)
    } else if follow_up {
        format!("(Phrase entendue sans « Synaptic », juste après ta réponse. Si ce n'est pas clairement une \
                 demande ou une réponse qui t'est adressée — bruit, phrase coupée, quelqu'un qui parle à \
                 quelqu'un d'autre — réponds exactement {SILENT_REPLY} et rien d'autre.)\n{text}")
    } else {
        text.clone()
    };
    let reply = match &local {
        Some(r) => Ok(r.clone()),
        None => crate::llm::ask(&question),
    };
    let source = if local.is_some() { "Local, sans IA" } else { crate::llm::provider_name() };
    println!("[{source}] réponse: {reply:?}");
    if matches!(&reply, Ok(r) if r.trim().trim_matches('.') == SILENT_REPLY) {
        println!("[Audio] pas pour moi : {text:?}");
        *LAST_REPLY.lock().unwrap() = None; // fin de l'enchaînement
        BUSY.store(false, Ordering::SeqCst);
        idle_status();
        return;
    }
    if follow_up {
        status::push("user", &text, None, true);
    }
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
        if local_on {
            let local = wake::transcribe(&segment).unwrap_or_default();
            if is_stop(&local) {
                hush();
            } else if wake::contains_wake_word(&local) {
                tts::stop();
                LISTEN_NOW.store(true, Ordering::Relaxed);
                status::push("info", "Interrompu", None, true);
            }
        }
        return;
    }
    if BUSY.load(Ordering::Relaxed) {
        return;
    }
    // Commencée pendant qu'il parlait : sa propre voix, sauf « tais-toi » ou « Synaptic ».
    if !LISTEN_NOW.load(Ordering::Relaxed) && started_during_reply(segment.len()) {
        let local = if local_on { wake::transcribe(&segment).unwrap_or_default() } else { String::new() };
        if is_stop(&local) {
            hush();
            return;
        }
        if !wake::contains_wake_word(&local) {
            println!("[Audio] écho de sa propre voix ignoré : {local:?}");
            return;
        }
    }

    // Dictée : chaque phrase est transcrite et tapée, sans attendre « Synaptic ».
    if DICTATION.load(Ordering::Relaxed) {
        match std::env::var("GROQ_API_KEY").ok().filter(|k| !k.trim().is_empty()) {
            Some(key) => dictate(segment, key),
            None => status::set("error", "Clé Groq manquante : ajoute-la dans les réglages"),
        }
        return;
    }

    let asked = LISTEN_NOW.load(Ordering::Relaxed);
    let follow_up = !asked && in_follow_up() && FOLLOW_UPS.load(Ordering::Relaxed) < MAX_FOLLOW_UPS;
    let direct = asked || follow_up;
    // Fenêtre d'enchaînement : on vérifie quand même en local que c'est bien de la parole,
    // pour que la musique ou la télé ne déclenchent ni Groq ni l'IA.
    if !asked && direct && local_on {
        let local = wake::transcribe(&segment).unwrap_or_default();
        if is_noise(&local) {
            println!("[Audio] bruit ignoré : {local:?}");
            return;
        }
    }
    let mut segment = segment;
    if !direct && local_on {
        // Un morceau court resté incompris juste avant (souvent « Synaptic » seul, coupé par la
        // pause après la virgule) : on le recolle devant celui-ci.
        let previous = PENDING.lock().unwrap().take().filter(|(_, t)| t.elapsed() < Duration::from_secs(2));
        if let Some((mut joined, _)) = previous {
            joined.extend(std::iter::repeat(0.0).take(3200)); // 0,2 s de silence entre les deux
            joined.extend_from_slice(&segment);
            segment = joined;
        }
        let local = wake::transcribe(&segment).unwrap_or_default();
        println!("[Wake] local: {local:?}");
        if !wake::contains_wake_word(&local) {
            if segment.len() < 16000 * 2 && (is_noise(&local) || crate::tools::normalize(&local).len() < 3) {
                *PENDING.lock().unwrap() = Some((segment, Instant::now()));
            }
            return; // rien n'est envoyé
        }
        if wake::only_wake_word(&local) {
            listen_now(); // « Synaptic ? » -> « Je t'écoute », la phrase suivante est la demande
            return;
        }
        crate::chime::play(); // « Synaptic, … » d'une traite : il a entendu, la demande part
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
            Ok(t) if is_stop(&t) && (direct || wake::contains_wake_word(&t)) => {
                BUSY.store(false, Ordering::SeqCst);
                hush();
                return;
            }
            Ok(t) if !direct && !wake::contains_wake_word(&t) => {
                println!("[Audio] ignoré (pas de « Synaptic ») : {t:?}");
            }
            // « Synaptic » tout seul : il écoute la suite en silence (pas de « je t'écoute » parlé).
            Ok(t) if wake::contains_wake_word(&t) && wake::only_wake_word(&t) => {
                BUSY.store(false, Ordering::SeqCst);
                listen_now();
                return;
            }
            Ok(t) => {
                let called = asked || wake::contains_wake_word(&t);
                if called {
                    FOLLOW_UPS.store(0, Ordering::Relaxed);
                } else {
                    FOLLOW_UPS.fetch_add(1, Ordering::Relaxed);
                }
                run_request(t, !called);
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
    let mic_env = crate::echo::mic_env(); // micro sans écho si l'option est active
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
    drop(mic_env);
    println!("[Audio] micro: {:?} ({sample_rate} Hz, {channels} canaux)", device.name().ok());
    if status::current()["state"] == "error" {
        idle_status();
    }

    let mut vad = Vad::new_with_rate_and_mode(SampleRate::Rate16kHz, VadMode::LowBitrate);
    let frame_size = 320usize;
    let mut vad_buffer: Vec<f32> = Vec::new();
    let mut speech: Vec<f32> = Vec::new();
    // Les ~0,3 s juste avant le début détecté : sans elles, le « S » de « Synaptic » est perdu.
    let mut preroll: std::collections::VecDeque<Vec<f32>> = std::collections::VecDeque::new();
    const PREROLL_FRAMES: usize = 15; // 15 × 20 ms
    let mut lead = 0usize; // échantillons ajoutés en tête (non comptés dans la durée minimale)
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
            // Annulation d'écho active ET il parle : le reste de sa propre voix (faible) n'est pas de la
            // parole, et les phrases sont coupées plus vite pour attraper « tais-toi » tout seul.
            // Le reste du temps (et sans annulation d'écho), rien ne change.
            let ec_talk = crate::echo::active() && tts::SPEAKING.load(Ordering::Relaxed);
            let loud_enough = !ec_talk || {
                let e = chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len().max(1) as f32;
                e > 6.3e-5 // -42 dB
            };
            if loud_enough && vad.is_voice_segment(&pcm).unwrap_or(false) {
                if speech.is_empty() && LISTEN_NOW.load(Ordering::Relaxed) && !BUSY.load(Ordering::Relaxed) {
                    status::set("hearing", "");
                }
                if speech.is_empty() {
                    lead = preroll.iter().map(|c| c.len()).sum();
                    for c in preroll.drain(..) {
                        speech.extend_from_slice(&c);
                    }
                }
                speech.extend_from_slice(&chunk);
                silence_frames = 0;
            } else if !speech.is_empty() {
                speech.extend_from_slice(&chunk);
                silence_frames += 1;
                if silence_frames >= if ec_talk { 10 } else { 25 } {
                    let segment = std::mem::take(&mut speech);
                    silence_frames = 0;
                    if (segment.len() - lead.min(segment.len())) as f32 / 16000.0 >= if ec_talk { 0.5 } else { MIN_PHRASE_SECONDS } {
                        on_phrase(segment);
                    } else if status::current()["state"] == "hearing" {
                        idle_status();
                    }
                }
            } else {
                preroll.push_back(chunk);
                if preroll.len() > PREROLL_FRAMES {
                    preroll.pop_front();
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

#[cfg(test)]
mod tests {
    use super::{is_noise, is_stop};

    #[test]
    fn bruit_et_silence() {
        for t in ["Sous-titrage Société Radio-Canada", "Sous-titres réalisés par la communauté d'Amara.org",
                  "Merci d'avoir regardé cette vidéo !", "[Musique]", "...", "Musique.", "Merci."] {
            assert!(is_noise(t), "devrait être ignoré : {t}");
        }
        for t in ["Synaptic, mets de la musique", "ouvre mon dossier Dev", "oui", "merci pour l'info, ouvre Firefox"] {
            assert!(!is_noise(t), "ne devrait pas être ignoré : {t}");
        }
        for t in ["Tais-toi", "Synaptic, tais-toi !", "Chut.", "Stop", "Arrête de parler", "Ferme-la", "Silence."] {
            assert!(is_stop(t), "devrait le faire taire : {t}");
        }
        for t in ["Arrête la musique", "stoppe le minuteur", "mets pause", "ouvre Firefox"] {
            assert!(!is_stop(t), "ne devrait pas le faire taire : {t}");
        }
    }
}

#[cfg(test)]
mod dictation_tests {
    #[test]
    fn dictee() {
        assert!(super::ends_dictation("Fin de dictée."));
        assert!(super::ends_dictation("Arrête la dictée"));
        assert!(super::ends_dictation("Stop dictée !"));
        assert!(!super::ends_dictation("Je dicte une lettre à ma grand-mère qui habite loin d'ici depuis longtemps"));
        assert!(!super::ends_dictation("Bonjour Paul"));
        assert_eq!(super::dictated_text("Bonjour Paul, à la ligne."), "Bonjour Paul,\n");
        assert_eq!(super::dictated_text("Merci beaucoup."), "Merci beaucoup. ");
        assert_eq!(super::dictated_text("Première idée. Nouveau paragraphe. Deuxième idée."), "Première idée.\n\nDeuxième idée. ");
    }
}
