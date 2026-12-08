// Petit son « je t'écoute » : deux notes douces (mi puis la), joué quand il entend « Synaptic ».
// Généré à la volée (aucun fichier), joué par PipeWire sans bloquer l'écoute.
// Il dure 0,2 s : bien moins qu'une phrase (0,9 s minimum), il ne peut pas être pris pour une demande.
use std::process::{Command, Stdio};

const RATE: f32 = 24000.0;

fn samples() -> Vec<u8> {
    let mut out = Vec::new();
    for (freq, ms) in [(659.25_f32, 90.0_f32), (880.0, 130.0)] {
        let n = (RATE * ms / 1000.0) as usize;
        for i in 0..n {
            let t = i as f32 / RATE;
            // Montée rapide, descente douce : pas de « clic ».
            let env = (i as f32 / 240.0).min(1.0) * (1.0 - i as f32 / n as f32).powf(1.6);
            let v = (2.0 * std::f32::consts::PI * freq * t).sin() * 0.6
                + (4.0 * std::f32::consts::PI * freq * t).sin() * 0.12; // une harmonique : son plus rond
            let s = (v * env * 0.16 * i16::MAX as f32) as i16;
            out.extend_from_slice(&s.to_le_bytes());
        }
    }
    out
}

pub fn play() {
    if crate::settings::get().wake_sound {
        play_always();
    }
}

/// Joué même si le son « je t'écoute » est désactivé (rappels, fin de dictée).
pub fn play_always() {
    std::thread::spawn(|| {
        use std::io::Write;
        let Ok(mut child) = Command::new("pw-cat")
            .args(["--playback", "--raw", "--format", "s16", "--rate", "24000", "--channels", "1", "-"])
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn()
        else { return };
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&samples()).ok();
        }
        child.wait().ok();
    });
}
