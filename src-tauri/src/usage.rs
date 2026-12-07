// Estimation des dépenses OpenAI (Groq et Gemini gratuits = 0).
// Tarifs approximatifs en dollars, à ajuster si OpenAI change ses prix.
// Stocké par jour dans ~/.config/synaptic/usage.json.
use std::collections::BTreeMap;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

/// ($ par million de jetons en entrée, $ par million en sortie)
fn model_price(model: &str) -> (f64, f64) {
    match model {
        m if m.starts_with("gpt-5-nano") => (0.05, 0.40),
        m if m.starts_with("gpt-5-mini") => (0.25, 2.00),
        m if m.starts_with("gpt-5") => (1.25, 10.00),
        m if m.starts_with("gpt-4.1-nano") => (0.10, 0.40),
        m if m.starts_with("gpt-4.1-mini") => (0.40, 1.60),
        m if m.starts_with("gpt-4.1") => (2.00, 8.00),
        m if m.starts_with("gpt-4o-mini") => (0.15, 0.60),
        _ => (1.00, 4.00),
    }
}
/// Voix gpt-4o-mini-tts : ~0,015 $ par minute, ~900 caractères par minute.
const TTS_PER_CHAR: f64 = 0.015 / 900.0;
/// Un appel à l'outil de recherche web.
const WEB_SEARCH_CALL: f64 = 0.01;

fn path() -> std::path::PathBuf {
    crate::system::config_dir().join("usage.json")
}

fn today() -> String {
    std::process::Command::new("date").arg("+%F").output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|_| "inconnu".into())
}

fn load() -> BTreeMap<String, f64> {
    std::fs::read_to_string(path()).ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn add(cost: f64) {
    if cost <= 0.0 {
        return;
    }
    let _g = LOCK.lock().unwrap();
    let mut days = load();
    *days.entry(today()).or_insert(0.0) += cost;
    if let Ok(json) = serde_json::to_string(&days) {
        std::fs::create_dir_all(crate::system::config_dir()).ok();
        std::fs::write(path(), json).ok();
    }
    drop(_g);
    crate::status::emit("usage", summary());
}

pub fn tokens(model: &str, input: u64, output: u64) {
    let (pi, po) = model_price(model);
    add(input as f64 * pi / 1e6 + output as f64 * po / 1e6);
}

pub fn tts(chars: usize) {
    add(chars as f64 * TTS_PER_CHAR);
}

pub fn web_search() {
    add(WEB_SEARCH_CALL);
}

/// { today, month } en dollars.
pub fn summary() -> serde_json::Value {
    let days = load();
    let t = today();
    let month = &t[..t.len().min(7)];
    let today_cost = days.get(&t).copied().unwrap_or(0.0);
    let month_cost: f64 = days.iter().filter(|(d, _)| d.starts_with(month)).map(|(_, c)| c).sum();
    serde_json::json!({ "today": today_cost, "month": month_cost })
}
