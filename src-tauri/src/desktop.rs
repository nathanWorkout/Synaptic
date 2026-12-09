// Interaction avec les applications du bureau (KDE, GTK…) via l'accessibilité AT-SPI :
// même principe que browser.rs, mais pour les fenêtres « normales ».
// La partie AT-SPI est un petit script Python (desktop_a11y.py) embarqué dans le binaire.
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

const A11Y_SCRIPT: &str = include_str!("desktop_a11y.py");

/// Fenêtre lue en dernier (pour y remettre le focus avant de taper).
static LAST_WINDOW: Mutex<Option<String>> = Mutex::new(None);

/// Active l'accessibilité sur la session : les applis Qt/KDE exposent alors leur interface.
pub fn enable_accessibility() {
    let ok = Command::new("gdbus")
        .args(["call", "--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
               "--method", "org.freedesktop.DBus.Properties.Set", "org.a11y.Status", "IsEnabled", "<true>"])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false);
    println!("[Bureau] accessibilité {}", if ok { "activée" } else { "non activée" });
}

fn run_script(args: &[&str]) -> Result<String, String> {
    let out = Command::new("python3")
        .arg("-I").arg("-c").arg(A11Y_SCRIPT).args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("python3 introuvable: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.starts_with("ERREUR") || text.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(if text.is_empty() { format!("échec: {}", err.trim()) } else { text });
    }
    Ok(text)
}

/// Lit la fenêtre active (ou celle de `application`) : éléments numérotés.
pub fn read(application: Option<&str>) -> Result<String, String> {
    let (id, pid, label) = crate::windows::target(application)?;
    if pid == std::process::id() {
        return Err("la fenêtre active est Synaptic lui-même : précise l'application (ex: kwrite)".into());
    }
    *LAST_WINDOW.lock().unwrap() = Some(id);
    let out = run_script(&["read", &pid.to_string()])?;
    Ok(format!("({label})\n{out}"))
}

/// Libellé de l'élément n d'après le cache écrit par app_lire.
fn cached_label(n: u64) -> String {
    let cache = std::path::PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()))
        .join("synaptic-a11y.json");
    std::fs::read_to_string(cache).ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["items"].get(n.saturating_sub(1) as usize).and_then(|i| i["label"].as_str().map(String::from)))
        .unwrap_or_default()
}

pub fn click(n: u64) -> Result<String, String> {
    crate::guard::check(&cached_label(n))?;
    run_script(&["click", &n.to_string()])
}

/// Place le curseur dans l'élément n (zone de texte) et tape le texte au clavier.
pub fn write(n: u64, text: &str, submit: bool) -> Result<String, String> {
    let id = LAST_WINDOW.lock().unwrap().clone().ok_or("lis d'abord la fenêtre avec app_lire")?;
    crate::windows::activate_id(&id).ok();
    std::thread::sleep(std::time::Duration::from_millis(300));
    // Sécurité : on ne tape jamais dans une autre fenêtre que celle prévue.
    let (active, _, _) = crate::windows::target(None)?;
    if active != id {
        return Err("impossible de mettre la fenêtre au premier plan, rien n'a été tapé".into());
    }
    let focused = run_script(&["focus", &n.to_string()])?;
    std::thread::sleep(std::time::Duration::from_millis(200));
    crate::input::type_text(text, false)?;
    if submit {
        std::thread::sleep(std::time::Duration::from_millis(300));
        crate::input::press_combo("enter")?;
    }
    Ok(format!("{focused} ; texte écrit{}", if submit { " et validé" } else { "" }))
}

/// Ouvre (ou crée, s'il n'existe pas encore) un fichier dans une application.
/// Le fichier n'est réellement créé que quand l'utilisateur enregistre.
fn has_program(name: &str) -> bool {
    Command::new("which").arg(name).output().map_or(false, |o| o.status.success())
}

/// « okular » pour un PDF (d'après xdg-mime), vide si inconnu.
fn default_app_for(path: &std::path::Path) -> String {
    let mime = Command::new("xdg-mime").args(["query", "filetype"]).arg(path).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if mime.is_empty() {
        return String::new();
    }
    let desktop = Command::new("xdg-mime").args(["query", "default", &mime]).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    desktop.trim_end_matches(".desktop").rsplit('.').next().unwrap_or("").to_string()
}

pub fn open_file(chemin: &str, application: &str) -> Result<String, String> {
    let chemin = chemin.trim();
    let path = if let Some(rest) = chemin.strip_prefix("~/") {
        crate::tools::home().join(rest)
    } else if PathBuf::from(chemin).is_absolute() {
        PathBuf::from(chemin)
    } else {
        crate::tools::current_dir().join(chemin)
    };
    let parent = path.parent().ok_or("chemin invalide")?;
    if !parent.is_dir() {
        return Err(format!("le dossier '{}' n'existe pas", parent.display()));
    }
    let existed = path.exists();
    let office = matches!(application, "onlyoffice" | "libreoffice" | "defaut");
    if office && !existed {
        return Err(format!("le fichier '{}' n'existe pas", path.display()));
    }
    // OnlyOffice est souvent installé en Flatpak (pas de commande directe).
    let parent_str = parent.to_string_lossy().to_string();
    let onlyoffice_flatpak = application == "onlyoffice"
        && !has_program("onlyoffice-desktopeditors");
    let (program, pre_args, label, window): (&str, Vec<&str>, &str, &str) = match application {
        "nvim" => ("konsole", vec!["--workdir", parent_str.as_str(), "-e", "nvim"], "Neovim (Konsole)", "nvim"),
        "kate" if has_program("kate") => ("kate", vec![], "Kate", "kate"),
        "kate" => ("kwrite", vec![], "KWrite (Kate n'est pas installé)", "kwrite"),
        "onlyoffice" if onlyoffice_flatpak => ("flatpak", vec!["run", "org.onlyoffice.desktopeditors"], "OnlyOffice", "onlyoffice"),
        "onlyoffice" => ("onlyoffice-desktopeditors", vec![], "OnlyOffice", "onlyoffice"),
        "libreoffice" => ("libreoffice", vec![], "LibreOffice", "libreoffice"),
        "defaut" => ("xdg-open", vec![], "l'application par défaut", ""),
        _ => ("kwrite", vec![], "KWrite", "kwrite"),
    };
    Command::new(program).args(&pre_args).arg(&path)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("impossible de lancer {label} ({program} : {e})"))?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let stem = name.rsplit_once('.').map(|(b, _)| b.to_string()).unwrap_or_else(|| name.clone());
    // Appli par défaut : son nom aussi (Okular affiche souvent le titre interne du PDF, pas le fichier).
    let default_app = if application == "defaut" { default_app_for(&path) } else { String::new() };
    let shown = crate::windows::wait_and_activate(&[&name, &stem, window, &default_app], 15);
    Ok(format!(
        "{} ouvert dans {label}{}{}",
        path.display(),
        if existed { "" } else { " (nouveau fichier, il sera créé à l'enregistrement)" },
        if shown.is_some() { ", fenêtre au premier plan" } else { "" }
    ))
}
