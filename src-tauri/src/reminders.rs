// Rappels et minuteurs : « rappelle-moi dans 20 minutes de sortir le linge », « minuteur 10 minutes »,
// « rappelle-moi à 18 h 30 d'appeler maman ». Gardés dans ~/.config/synaptic/rappels.json
// (ils survivent à un redémarrage). À l'heure : notification KDE, petit son, et il le dit à voix haute.
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Serialize, Deserialize)]
pub struct Reminder {
    pub at: u64, // secondes depuis 1970
    pub texte: String,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path() -> std::path::PathBuf {
    crate::system::config_dir().join("rappels.json")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn load() -> Vec<Reminder> {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(list: &[Reminder]) {
    std::fs::create_dir_all(crate::system::config_dir()).ok();
    if let Ok(s) = serde_json::to_string_pretty(list) {
        std::fs::write(path(), s).ok();
    }
}

/// « 18 h 30 », « 9 h » (heure locale) : prochain moment correspondant, en secondes depuis 1970.
fn next_clock(h: u32, m: u32) -> Option<u64> {
    let out = std::process::Command::new("date").args(["-d", &format!("{h:02}:{m:02}"), "+%s"]).output().ok()?;
    let mut at: u64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    if at <= now() {
        at += 86_400; // déjà passé aujourd'hui : demain
    }
    Some(at)
}

fn clock_text(at: u64) -> String {
    let out = std::process::Command::new("date").args(["-d", &format!("@{at}"), "+%H:%M"]).output();
    let t = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let (h, m) = t.split_once(':').unwrap_or(("?", "00"));
    let h = h.trim_start_matches('0');
    let h = if h.is_empty() { "0" } else { h };
    if m == "00" { format!("{h} h") } else { format!("{h} h {m}") }
}

pub fn delay_text(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let mut parts = Vec::new();
    if h > 0 { parts.push(format!("{h} heure{}", if h > 1 { "s" } else { "" })); }
    if m > 0 { parts.push(format!("{m} minute{}", if m > 1 { "s" } else { "" })); }
    if s > 0 && h == 0 { parts.push(format!("{s} seconde{}", if s > 1 { "s" } else { "" })); }
    if parts.is_empty() { "un instant".into() } else { parts.join(" ") }
}

/// Ajoute un rappel dans `secs` secondes, ou à l'heure `clock` (h, m).
pub fn add(texte: &str, secs: Option<u64>, clock: Option<(u32, u32)>) -> Result<String, String> {
    let at = match (secs, clock) {
        (Some(s), _) if s > 0 => now() + s,
        (_, Some((h, m))) if h < 24 && m < 60 => next_clock(h, m).ok_or("heure illisible")?,
        _ => return Err("précise dans combien de temps ou à quelle heure".into()),
    };
    if at > now() + 7 * 86_400 {
        return Err("je ne gère que les rappels dans les 7 prochains jours".into());
    }
    let texte = texte.trim().trim_end_matches('.').to_string();
    let _g = LOCK.lock().unwrap();
    let mut list = load();
    if list.len() >= 50 {
        return Err("trop de rappels en attente (50 maximum)".into());
    }
    list.push(Reminder { at, texte: texte.clone() });
    list.sort_by_key(|r| r.at);
    save(&list);
    let what = if texte.is_empty() { "Minuteur réglé".to_string() } else { format!("Rappel « {texte} » noté") };
    Ok(match secs {
        Some(s) if s > 0 => format!("{what} : dans {}.", delay_text(s)),
        _ => format!("{what} : à {}.", clock_text(at)),
    })
}

pub fn list() -> String {
    let list = load();
    if list.is_empty() {
        return "aucun rappel en attente".into();
    }
    list.iter().enumerate()
        .map(|(i, r)| format!("{}. à {} (dans {}) : {}", i + 1, clock_text(r.at), delay_text(r.at.saturating_sub(now())),
                              if r.texte.is_empty() { "minuteur" } else { &r.texte }))
        .collect::<Vec<_>>().join("\n")
}

/// Annule par numéro (« 2 »), par mots (« linge »), ou tout (« tout »).
pub fn cancel(query: &str) -> Result<String, String> {
    let _g = LOCK.lock().unwrap();
    let mut list = load();
    if list.is_empty() {
        return Err("aucun rappel en attente".into());
    }
    let q = query.trim();
    let gone: Vec<Reminder> = if q.is_empty() || crate::tools::normalize(q) == "tout" || crate::tools::normalize(q) == "tous" {
        std::mem::take(&mut list)
    } else if let Ok(n) = q.parse::<usize>() {
        if n == 0 || n > list.len() { return Err("numéro de rappel introuvable".into()); }
        vec![list.remove(n - 1)]
    } else {
        let nq = crate::tools::normalize(q);
        let (g, k): (Vec<_>, Vec<_>) = list.into_iter().partition(|r| crate::tools::normalize(&r.texte).contains(&nq)
            || (nq.contains("minuteur") && r.texte.is_empty()));
        list = k;
        g
    };
    if gone.is_empty() {
        return Err(format!("aucun rappel ne parle de « {q} »"));
    }
    save(&list);
    Ok(format!("{} rappel{} annulé{}", gone.len(), if gone.len() > 1 { "s" } else { "" }, if gone.len() > 1 { "s" } else { "" }))
}

fn fire(r: &Reminder, late: bool) {
    let text = if r.texte.is_empty() { "Le minuteur est terminé.".to_string() } else { format!("Rappel : {}.", r.texte) };
    let shown = if late { format!("{text} (prévu à {}, Synaptic était fermé)", clock_text(r.at)) } else { text.clone() };
    println!("[Rappel] {shown}");
    std::process::Command::new("notify-send")
        .args(["-a", "Synaptic", "-i", "alarm-symbolic", "-u", "critical", "Synaptic", &shown])
        .spawn().ok();
    crate::chime::play_always();
    crate::status::push("assistant", &shown, None, true);
    // À voix haute, sans couper une réponse en cours.
    for _ in 0..60 {
        if !crate::audio::busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(Duration::from_millis(400));
    crate::tts::speak(&text);
}

/// Surveille les rappels (thread de fond, lancé au démarrage).
pub fn start() {
    std::thread::spawn(|| {
        let mut first = true;
        loop {
            let due: Vec<Reminder> = {
                let _g = LOCK.lock().unwrap();
                let list = load();
                let t = now();
                let (due, keep): (Vec<_>, Vec<_>) = list.into_iter().partition(|r| r.at <= t);
                if !due.is_empty() {
                    save(&keep);
                }
                due
            };
            for r in due {
                let late = first && now().saturating_sub(r.at) > 60;
                std::thread::spawn(move || fire(&r, late));
            }
            first = false;
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}
