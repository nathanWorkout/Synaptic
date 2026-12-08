// Annulation d'écho (réglage « Couper sa propre voix », désactivé par défaut).
// PipeWire (module-echo-cancel, algorithme WebRTC) crée :
//   - synaptic_ec_out : sortie où Synaptic joue sa voix (elle sert de référence) ;
//   - synaptic_ec_mic : le micro, d'où cette voix est retirée.
// Seul Synaptic les utilise : les réglages son du système ne changent pas.
// Résultat : quand tu dis « tais-toi » pendant qu'il parle, le micro t'entend toi, pas lui.
// En cas d'échec, rien ne change (micro normal).
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

const MIC: &str = "synaptic_ec_mic";
const OUT: &str = "synaptic_ec_out";
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Sortie son sur laquelle le module a été branché (au démarrage).
static MASTER: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn pactl(args: &[&str]) -> Option<String> {
    let out = Command::new("pactl").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Retire nos modules d'un lancement précédent.
fn unload() {
    for line in pactl(&["list", "short", "modules"]).unwrap_or_default().lines() {
        if line.contains("module-echo-cancel") && line.contains(OUT) {
            if let Some(id) = line.split_whitespace().next() {
                pactl(&["unload-module", id]);
            }
        }
    }
}

/// À appeler au démarrage, avant d'ouvrir le micro.
pub fn setup() {
    unload();
    if !crate::settings::get().echo_cancel {
        return;
    }
    let (Some(mic), Some(out)) = (pactl(&["get-default-source"]), pactl(&["get-default-sink"])) else {
        eprintln!("[Écho] micro ou sortie par défaut inconnus : annulation d'écho désactivée");
        return;
    };
    let loaded = pactl(&[
        "load-module", "module-echo-cancel", "aec_method=webrtc",
        // Seulement l'annulation d'écho : le réducteur de bruit et le gain automatique de WebRTC
        // mangent le début des mots (« Synaptic » n'était plus reconnu).
        "aec_args=\"webrtc.noise_suppression=false webrtc.gain_control=false webrtc.high_pass_filter=false\"",
        &format!("source_master={mic}"), &format!("sink_master={out}"),
        &format!("source_name={MIC}"), &format!("sink_name={OUT}"),
        "source_properties=device.description=Synaptic-micro-sans-echo",
        "sink_properties=device.description=Synaptic-voix",
    ]);
    if loaded.is_none() {
        eprintln!("[Écho] module-echo-cancel indisponible : micro normal");
        return;
    }
    // Le micro de Synaptic (ALSA -> PipeWire) se branche sur la source sans écho.
    *MASTER.lock().unwrap() = out.clone();
    ACTIVE.store(true, Ordering::Relaxed);
    println!("[Écho] annulation d'écho active");
}

/// Arguments pw-cat pour jouer la voix de Synaptic (sur la sortie de référence si active).
/// Si la sortie son a changé depuis (casque branché ou débranché), la voix part sur la sortie
/// actuelle, sans annulation d'écho, plutôt que vers une sortie qui n'existe peut-être plus.
pub fn player_target() -> Vec<String> {
    if !ACTIVE.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let same = pactl(&["get-default-sink"]).map(|d| d == *MASTER.lock().unwrap()).unwrap_or(false);
    if same { vec!["--target".into(), OUT.into()] } else { Vec::new() }
}

/// Le micro de Synaptic (ALSA -> PipeWire) se branche sur la source sans écho. La variable n'existe
/// que pendant l'ouverture du micro : les programmes lancés par Synaptic ne l'héritent pas.
pub struct MicEnv;

pub fn mic_env() -> MicEnv {
    if active() {
        std::env::set_var("PIPEWIRE_NODE", MIC);
    }
    MicEnv
}

impl Drop for MicEnv {
    fn drop(&mut self) {
        std::env::remove_var("PIPEWIRE_NODE");
    }
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn shutdown() {
    if ACTIVE.swap(false, Ordering::Relaxed) {
        unload();
    }
}
