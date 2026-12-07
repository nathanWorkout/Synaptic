// Intégration au système : emplacement des réglages et lancement au démarrage de session.
use std::path::PathBuf;

fn config_home() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| crate::tools::home().join(".config"))
}

/// Dossier des réglages de l'application installée : ~/.config/synaptic
pub fn config_dir() -> PathBuf {
    config_home().join("synaptic")
}

/// Charge les clés et réglages :
/// 1. `.env` du dossier courant (développement : `cargo run` depuis le projet)
/// 2. `~/.config/synaptic/.env` (application installée, lancée depuis le menu)
/// Une variable déjà définie n'est jamais écrasée.
pub fn load_env() {
    if let Ok(p) = dotenvy::dotenv() {
        println!("[Config] {}", p.display());
    }
    let user = config_dir().join(".env");
    if dotenvy::from_path(&user).is_ok() {
        println!("[Config] {}", user.display());
    }
}

fn autostart_file() -> PathBuf {
    config_home().join("autostart").join("synaptic.desktop")
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

/// Ajoute / retire Synaptic des applications lancées à l'ouverture de session.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let file = autostart_file();
    if !enabled {
        if file.exists() {
            std::fs::remove_file(&file).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Synaptic\n\
         Comment=Assistant vocal Synaptic\n\
         Exec=\"{}\" --minimized\n\
         Icon=Synaptic\n\
         Terminal=false\n\
         X-KDE-autostart-after=panel\n",
        exe.display()
    );
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&file, content).map_err(|e| e.to_string())
}
