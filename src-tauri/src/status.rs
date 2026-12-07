// Ce que fait l'assistant, envoyé en continu à l'interface :
// - "status"  : idle | listening | hearing | thinking | speaking | muted | error (+ détail)
// - "level"   : niveau sonore du micro (0..1), pour animer le neurone
// - "entry"   : une ligne de l'historique (toi, Synaptic, action, erreur)
use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter};

static APP: OnceLock<AppHandle> = OnceLock::new();
static HISTORY: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static LAST_STATUS: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
const HISTORY_MAX: usize = 200;

#[derive(Clone, Serialize)]
pub struct Entry {
    /// "user" | "assistant" | "action" | "error" | "info"
    pub kind: String,
    pub text: String,
    /// Pour une action : nom de l'outil et réussite.
    pub tool: Option<String>,
    pub ok: bool,
    /// Heure locale HH:MM.
    pub time: String,
}

pub fn init(app: AppHandle) {
    APP.set(app).ok();
}

fn now_hm() -> String {
    std::process::Command::new("date").arg("+%H:%M").output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

pub fn set(state: &str, detail: &str) {
    *LAST_STATUS.lock().unwrap() = (state.to_string(), detail.to_string());
    if let Some(app) = APP.get() {
        app.emit("status", serde_json::json!({ "state": state, "detail": detail })).ok();
    }
}

pub fn current() -> serde_json::Value {
    let (state, detail) = LAST_STATUS.lock().unwrap().clone();
    serde_json::json!({ "state": state, "detail": detail })
}

pub fn level(v: f32) {
    if let Some(app) = APP.get() {
        app.emit("level", v).ok();
    }
}

pub fn push(kind: &str, text: &str, tool: Option<&str>, ok: bool) {
    let e = Entry { kind: kind.into(), text: text.into(), tool: tool.map(String::from), ok, time: now_hm() };
    {
        let mut h = HISTORY.lock().unwrap();
        h.push(e.clone());
        let excess = h.len().saturating_sub(HISTORY_MAX);
        h.drain(..excess);
    }
    if let Some(app) = APP.get() {
        app.emit("entry", e).ok();
    }
}

pub fn history() -> Vec<Entry> {
    HISTORY.lock().unwrap().clone()
}

pub fn clear_history() {
    HISTORY.lock().unwrap().clear();
}

pub fn emit<S: Serialize + Clone>(event: &str, payload: S) {
    if let Some(app) = APP.get() {
        app.emit(event, payload).ok();
    }
}
