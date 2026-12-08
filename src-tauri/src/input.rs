// Clavier et souris simulés (Wayland) avec ydotool.
//
// - Le démon `ydotoold` est lancé par Synaptic (pas besoin de root : l'utilisateur
//   a déjà accès à /dev/uinput).
// - Le texte est tapé via le presse-papiers (wl-copy + Ctrl+V) : ça gère les accents
//   et ne dépend pas de la disposition du clavier.
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

pub fn socket_path() -> String {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    format!("{dir}/synaptic-ydotool.sock")
}

/// Lance ydotoold une seule fois (au premier usage).
pub fn ensure_daemon() -> Result<(), String> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            let sock = socket_path();
            if std::path::Path::new(&sock).exists() {
                // Peut-être un démon d'un lancement précédent : on teste qu'il répond.
                if ydotool_raw(&["key", "--help"]).is_ok() {
                    return Ok(());
                }
                std::fs::remove_file(&sock).ok();
            }
            Command::new("ydotoold")
                .args(["--socket-path", &sock, "--socket-perm", "0600"])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("ydotoold introuvable ({e}) : installe-le avec « sudo dnf install ydotool »"))?;
            for _ in 0..30 {
                if std::path::Path::new(&sock).exists() {
                    std::thread::sleep(Duration::from_millis(200));
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err("ydotoold n'a pas démarré".into())
        })
        .clone()
}

fn ydotool_raw(args: &[&str]) -> Result<(), String> {
    let out = Command::new("ydotool")
        .args(args)
        .env("YDOTOOL_SOCKET", socket_path())
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("ydotool introuvable ({e}) : installe-le avec « sudo dnf install ydotool »"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn ydotool(args: &[&str]) -> Result<(), String> {
    ensure_daemon()?;
    ydotool_raw(args)
}

/// Code clavier Linux (input-event-codes.h) d'une touche, en disposition QWERTY physique.
fn keycode(name: &str) -> Option<u16> {
    let n = name.trim().to_lowercase();
    let letters = "qwertyuiop"; // 16..25
    let row2 = "asdfghjkl"; // 30..38
    let row3 = "zxcvbnm"; // 44..50
    if n.chars().count() == 1 {
        let c = n.chars().next().unwrap();
        if let Some(i) = letters.find(c) { return Some(16 + i as u16); }
        if let Some(i) = row2.find(c) { return Some(30 + i as u16); }
        if let Some(i) = row3.find(c) { return Some(44 + i as u16); }
        if let Some(d) = c.to_digit(10) { return Some(if d == 0 { 11 } else { 1 + d as u16 }); }
        return match c { '-' => Some(12), '=' => Some(13), '[' => Some(26), ']' => Some(27),
                         ';' => Some(39), '\'' => Some(40), ',' => Some(51), '.' => Some(52), '/' => Some(53),
                         ' ' => Some(57), _ => None };
    }
    if let Some(f) = n.strip_prefix('f').and_then(|x| x.parse::<u16>().ok()) {
        return match f { 1..=10 => Some(58 + f), 11 => Some(87), 12 => Some(88), _ => None };
    }
    Some(match n.as_str() {
        "ctrl" | "control" | "ctrl_gauche" => 29,
        "shift" | "maj" => 42,
        "alt" => 56,
        "altgr" => 100,
        "super" | "meta" | "win" | "windows" => 125,
        "enter" | "entree" | "entrée" | "return" => 28,
        "esc" | "escape" | "echap" | "échap" => 1,
        "tab" => 15,
        "backspace" | "retour" => 14,
        "space" | "espace" => 57,
        "delete" | "suppr" | "del" => 111,
        "home" | "debut" | "début" => 102,
        "end" | "fin" => 107,
        "pageup" => 104,
        "pagedown" => 109,
        "up" | "haut" => 103,
        "down" | "bas" => 108,
        "left" | "gauche" => 105,
        "right" | "droite" => 106,
        "printscreen" | "impr" => 99,
        "mute" | "muet" => 113,
        "volumedown" | "volume_moins" => 114,
        "volumeup" | "volume_plus" => 115,
        "playpause" | "lecture" | "pause" => 164,
        "next" | "suivant" => 163,
        "previous" | "precedent" | "précédent" => 165,
        _ => return None,
    })
}

/// Appuie sur une combinaison comme "ctrl+t", "alt+f4", "enter", "ctrl+shift+v".
pub fn press_combo(combo: &str) -> Result<String, String> {
    let codes: Vec<u16> = combo
        .split('+')
        .map(|k| keycode(k).ok_or_else(|| format!("touche inconnue: '{k}'")))
        .collect::<Result<_, _>>()?;
    if codes.is_empty() {
        return Err("combinaison vide".into());
    }
    // Appui de toutes les touches dans l'ordre, puis relâchement dans l'ordre inverse.
    let mut events: Vec<String> = codes.iter().map(|c| format!("{c}:1")).collect();
    events.extend(codes.iter().rev().map(|c| format!("{c}:0")));
    let args: Vec<&str> = std::iter::once("key").chain(events.iter().map(|s| s.as_str())).collect();
    ydotool(&args)?;
    Ok(format!("touches {combo} appuyées"))
}

/// Tape un texte dans la fenêtre active (via le presse-papiers, puis restaure l'ancien contenu).
pub fn type_text(text: &str, terminal: bool) -> Result<String, String> {
    if text.is_empty() {
        return Err("texte vide".into());
    }
    ensure_daemon()?;
    let previous = Command::new("wl-paste").arg("--no-newline").output().ok()
        .filter(|o| o.status.success())
        .map(|o| o.stdout);

    // wl-copy reste en arrière-plan pour « tenir » le presse-papiers : on ne lui laisse pas nos sorties.
    let mut copy = Command::new("wl-copy")
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy introuvable: {e}"))?;
    {
        use std::io::Write;
        copy.stdin.take().unwrap().write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    copy.wait().ok();
    std::thread::sleep(Duration::from_millis(150));

    press_combo(if terminal { "ctrl+shift+v" } else { "ctrl+v" })?;

    // On remet l'ancien presse-papiers un peu plus tard (le collage doit avoir eu lieu).
    if let Some(prev) = previous {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(800));
            if let Ok(mut c) = Command::new("wl-copy")
                .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn()
            {
                use std::io::Write;
                if let Some(mut stdin) = c.stdin.take() {
                    stdin.write_all(&prev).ok();
                }
                c.wait().ok();
            }
        });
    }
    Ok(format!("texte tapé ({} caractères)", text.chars().count()))
}

/// Clic souris à la position actuelle du pointeur.
pub fn click(button: &str, double: bool) -> Result<String, String> {
    // ydotool click : 0xC0 = gauche, 0xC1 = droit, 0xC2 = milieu (appui + relâchement).
    let code = match button { "droit" => "0xC1", "milieu" => "0xC2", _ => "0xC0" };
    let mut args = vec!["click"];
    if double { args.extend(["--repeat", "2", "--next-delay", "60"]); }
    args.push(code);
    ydotool(&args)?;
    Ok(format!("clic {button}{}", if double { " double" } else { "" }))
}

/// Molette : direction "haut" ou "bas", quantité en crans.
pub fn scroll(direction: &str, amount: i64) -> Result<String, String> {
    let n = amount.clamp(1, 30);
    let dy = if direction == "haut" { n } else { -n };
    ydotool(&["mousemove", "--wheel", "-x", "0", "-y", &dy.to_string()])?;
    Ok(format!("défilement {direction} de {n}"))
}
