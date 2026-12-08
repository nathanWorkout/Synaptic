// Son et lecteurs multimédia.
// - Volume : `wpctl` (PipeWire), sur la sortie audio par défaut.
// - Lecture / pause / suivant : protocole MPRIS sur D-Bus, que parlent Spotify, VLC, Elisa,
//   et Firefox / Chrome pour YouTube. Aucun logiciel à installer (on passe par `gdbus`).
use std::process::{Command, Stdio};

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{cmd} introuvable: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

// ---------------------------------------------------------------- volume

const SINK: &str = "@DEFAULT_AUDIO_SINK@";

/// Volume actuel en % et état « coupé ».
fn current_volume() -> Result<(u32, bool), String> {
    // Sortie de wpctl : « Volume: 0.45 » ou « Volume: 0.45 [MUTED] »
    let out = run("wpctl", &["get-volume", SINK])?;
    let value: f32 = out
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("volume illisible: {out}"))?;
    Ok(((value * 100.0).round() as u32, out.contains("MUTED")))
}

fn volume_text() -> String {
    match current_volume() {
        Ok((v, true)) => format!("son coupé (volume {v} %)"),
        Ok((v, false)) => format!("volume à {v} %"),
        Err(e) => format!("volume inconnu ({e})"),
    }
}

/// action : monter, baisser, regler (valeur en %), couper, remettre, etat.
pub fn volume(action: &str, valeur: Option<i64>) -> Result<String, String> {
    match action {
        "monter" => {
            let step = valeur.unwrap_or(10).clamp(1, 50);
            run("wpctl", &["set-mute", SINK, "0"])?;
            // -l 1.0 : jamais au-delà de 100 % (pour ne pas abîmer les oreilles ni les enceintes).
            run("wpctl", &["set-volume", "-l", "1.0", SINK, &format!("{step}%+")])?;
        }
        "baisser" => {
            let step = valeur.unwrap_or(10).clamp(1, 50);
            run("wpctl", &["set-volume", SINK, &format!("{step}%-")])?;
        }
        "regler" => {
            let v = valeur.ok_or("précise le volume voulu, de 0 à 100")?.clamp(0, 100);
            run("wpctl", &["set-mute", SINK, "0"])?;
            run("wpctl", &["set-volume", SINK, &format!("{v}%")])?;
        }
        "couper" => {
            run("wpctl", &["set-mute", SINK, "1"])?;
        }
        "remettre" => {
            run("wpctl", &["set-mute", SINK, "0"])?;
        }
        "etat" => {}
        other => return Err(format!("action de volume inconnue: {other}")),
    }
    Ok(volume_text())
}

// ---------------------------------------------------------------- lecteurs (MPRIS)

const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";

fn players() -> Vec<String> {
    let out = run("gdbus", &[
        "call", "--session", "--dest", "org.freedesktop.DBus", "--object-path", "/org/freedesktop/DBus",
        "--method", "org.freedesktop.DBus.ListNames",
    ])
    .unwrap_or_default();
    out.split('\'')
        .filter(|s| s.starts_with("org.mpris.MediaPlayer2."))
        .map(String::from)
        .collect()
}

fn property(player: &str, name: &str) -> String {
    run("gdbus", &[
        "call", "--session", "--dest", player, "--object-path", MPRIS_PATH,
        "--method", "org.freedesktop.DBus.Properties.Get", "org.mpris.MediaPlayer2.Player", name,
    ])
    .unwrap_or_default()
}

fn status(player: &str) -> String {
    let p = property(player, "PlaybackStatus");
    if p.contains("Playing") { "Playing".into() } else if p.contains("Paused") { "Paused".into() } else { "Stopped".into() }
}

/// Valeur texte d'une clé de métadonnées MPRIS (ex: xesam:title), dans la sortie brute de gdbus.
fn meta_field(meta: &str, key: &str) -> Option<String> {
    let start = meta.find(&format!("'{key}': <"))? + key.len() + 5;
    let rest = &meta[start..];
    // Valeur simple <'texte'> ou liste <['artiste']>
    let rest = rest.trim_start_matches('[');
    let quote = rest.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let body = &rest[1..];
    let end = body.find(quote)?;
    Some(body[..end].to_string()).filter(|s| !s.is_empty())
}

fn now_playing(player: &str) -> String {
    let meta = property(player, "Metadata");
    match (meta_field(&meta, "xesam:title"), meta_field(&meta, "xesam:artist")) {
        (Some(t), Some(a)) => format!("« {t} » de {a}"),
        (Some(t), None) => format!("« {t} »"),
        _ => "un titre inconnu".into(),
    }
}

fn app_name(player: &str) -> String {
    let short = player.trim_start_matches("org.mpris.MediaPlayer2.");
    let short = short.split('.').next().unwrap_or(short);
    match short {
        "firefox" => "Firefox".into(),
        "chromium" | "chrome" => "le navigateur".into(),
        "spotify" => "Spotify".into(),
        "vlc" => "VLC".into(),
        other => other.to_string(),
    }
}

/// action : pause, lecture, basculer, suivant, precedent, quoi (titre en cours).
pub fn media(action: &str) -> Result<String, String> {
    let all = players();
    if all.is_empty() {
        return Err("aucun lecteur de musique ou de vidéo n'est ouvert".into());
    }
    // Le lecteur visé : celui qui joue ; sinon (pour « lecture ») celui en pause ; sinon le premier.
    let playing = all.iter().find(|p| status(p) == "Playing");
    let paused = all.iter().find(|p| status(p) == "Paused");
    let target = match action {
        "lecture" => paused.or(playing),
        _ => playing.or(paused),
    }
    .unwrap_or(&all[0])
    .clone();

    let method = match action {
        "pause" => "Pause",
        "lecture" => "Play",
        "basculer" => "PlayPause",
        "suivant" => "Next",
        "precedent" => "Previous",
        "quoi" => {
            return Ok(match status(&target).as_str() {
                "Stopped" => format!("rien ne joue en ce moment ({} est arrêté)", app_name(&target)),
                "Paused" => format!("{} est en pause sur {}", app_name(&target), now_playing(&target)),
                _ => format!("{} joue {}", app_name(&target), now_playing(&target)),
            });
        }
        other => return Err(format!("action inconnue: {other}")),
    };
    run("gdbus", &[
        "call", "--session", "--dest", &target, "--object-path", MPRIS_PATH,
        "--method", &format!("org.mpris.MediaPlayer2.Player.{method}"),
    ])
    .map_err(|e| format!("{} ne répond pas: {e}", app_name(&target)))?;
    std::thread::sleep(std::time::Duration::from_millis(400));
    Ok(match action {
        "pause" => format!("{} en pause", app_name(&target)),
        "suivant" | "precedent" => format!("{} : {}", app_name(&target), now_playing(&target)),
        _ => format!("{} joue {}", app_name(&target), now_playing(&target)),
    })
}
