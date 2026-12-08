// Réglages de l'application, modifiables depuis l'interface.
// - Préférences : ~/.config/synaptic/settings.json
// - Clés API : ~/.config/synaptic/.env (jamais renvoyées en clair à l'interface)
//
// Les préférences sont appliquées sous forme de variables d'environnement (OPENAI_MODEL…)
// lues par le reste du code : un changement prend effet immédiatement, sans redémarrer.
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::RwLock;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    pub fichiers: bool,
    pub applications: bool,
    pub installation: bool,
    pub clavier_souris: bool,
    pub fenetres: bool,
    pub recherche_web: bool,
    pub firefox: bool,
    pub bureau: bool,
    pub ecran: bool,
    pub terminal: bool,
}

impl Default for Permissions {
    fn default() -> Self {
        Permissions {
            fichiers: true, applications: true, installation: true, clavier_souris: true,
            fenetres: true, recherche_web: true, firefox: true, bureau: true,
            ecran: true, terminal: true,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub provider: String,
    pub openai_model: String,
    pub openai_voice: String,
    pub openai_reasoning: String,
    pub gemini_model: String,
    /// Détection locale de « Synaptic » (rien n'est envoyé avant le mot d'activation).
    pub local_wake_word: bool,
    /// Secondes pendant lesquelles on peut enchaîner sans redire « Synaptic ».
    pub follow_up_seconds: u64,
    /// Mode visible : il utilise la souris et le clavier comme un humain (plus lent, plus joli).
    pub visible_mode: bool,
    /// Petit son quand il entend « Synaptic ».
    pub wake_sound: bool,
    /// Annulation d'écho PipeWire (prise en compte au redémarrage).
    pub echo_cancel: bool,
    pub permissions: Permissions,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            provider: "gemini".into(),
            openai_model: "gpt-5-mini".into(),
            openai_voice: "marin".into(),
            openai_reasoning: "low".into(),
            gemini_model: "gemini-flash-lite-latest".into(),
            local_wake_word: true,
            follow_up_seconds: 20,
            visible_mode: false,
            wake_sound: true,
            echo_cancel: false,
            permissions: Permissions::default(),
        }
    }
}

static SETTINGS: RwLock<Option<Settings>> = RwLock::new(None);

fn path() -> std::path::PathBuf {
    crate::system::config_dir().join("settings.json")
}

pub fn get() -> Settings {
    SETTINGS.read().unwrap().clone().unwrap_or_default()
}

/// Charge les réglages au démarrage. Les valeurs déjà présentes dans .env (anciennes versions)
/// servent de valeurs initiales.
pub fn load() {
    let mut s: Settings = std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| {
            let mut d = Settings::default();
            let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
            if let Some(v) = env("OPENAI_MODEL") { d.openai_model = v; }
            if let Some(v) = env("OPENAI_VOICE") { d.openai_voice = v; }
            if let Some(v) = env("OPENAI_REASONING") { d.openai_reasoning = v; }
            if let Some(v) = env("GEMINI_MODEL") { d.gemini_model = v; }
            d
        });
    if s.provider == "openai" && std::env::var("OPENAI_API_KEY").is_err() {
        s.provider = "gemini".into();
    }
    apply(&s);
    *SETTINGS.write().unwrap() = Some(s);
}

fn apply(s: &Settings) {
    std::env::set_var("OPENAI_MODEL", &s.openai_model);
    std::env::set_var("OPENAI_VOICE", &s.openai_voice);
    std::env::set_var("OPENAI_REASONING", &s.openai_reasoning);
    std::env::set_var("GEMINI_MODEL", &s.gemini_model);
    crate::llm::USE_OPENAI.store(s.provider == "openai", Ordering::Relaxed);
}

/// Enregistre de nouveaux réglages (venant de l'interface) et les applique.
pub fn save(mut s: Settings) -> Result<Settings, String> {
    if s.provider == "openai" && std::env::var("OPENAI_API_KEY").is_err() {
        return Err("Ajoute d'abord ta clé OpenAI pour utiliser ChatGPT.".into());
    }
    s.follow_up_seconds = s.follow_up_seconds.min(120);
    let before = get();
    apply(&s);
    std::fs::create_dir_all(crate::system::config_dir()).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
    std::fs::write(path(), json).map_err(|e| e.to_string())?;
    *SETTINGS.write().unwrap() = Some(s.clone());

    // Pilotage Firefox activé / désactivé : on pose ou retire le raccourci modifié.
    if before.permissions.firefox != s.permissions.firefox {
        if s.permissions.firefox {
            crate::browser::install_firefox_launcher().ok();
        } else {
            crate::browser::remove_firefox_launcher().ok();
        }
    }
    Ok(s)
}

// ---------------------------------------------------------------- clés API

pub const KEYS: &[&str] = &["GROQ_API_KEY", "GEMINI_API_KEY", "OPENAI_API_KEY"];

/// État des clés pour l'interface : configurée ou non, et 4 derniers caractères seulement.
pub fn keys_status() -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for k in KEYS {
        let v = std::env::var(k).ok().filter(|v| !v.trim().is_empty() && !v.contains("your_key"));
        out.insert(k.to_string(), match v {
            Some(v) => serde_json::json!({ "set": true, "hint": v.chars().rev().take(4).collect::<String>().chars().rev().collect::<String>() }),
            None => serde_json::json!({ "set": false }),
        });
    }
    serde_json::Value::Object(out)
}

/// Enregistre (ou efface, si `value` est vide) une clé dans ~/.config/synaptic/.env.
pub fn set_key(name: &str, value: &str) -> Result<(), String> {
    if !KEYS.contains(&name) {
        return Err("clé inconnue".into());
    }
    let value = value.trim();
    if value.contains(char::is_whitespace) || value.contains('"') {
        return Err("la clé contient des caractères invalides".into());
    }
    let dir = crate::system::config_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(".env");
    let current = std::fs::read_to_string(&file).unwrap_or_default();
    let mut lines: Vec<String> = current
        .lines()
        .filter(|l| !l.trim_start().starts_with(&format!("{name}=")))
        .map(String::from)
        .collect();
    if !value.is_empty() {
        lines.push(format!("{name}={value}"));
        std::env::set_var(name, value);
    } else {
        std::env::remove_var(name);
    }
    std::fs::write(&file, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).ok();
    }
    if name == "OPENAI_API_KEY" && value.is_empty() && crate::llm::USE_OPENAI.load(Ordering::Relaxed) {
        let mut s = get();
        s.provider = "gemini".into();
        save(s).ok();
    }
    Ok(())
}
