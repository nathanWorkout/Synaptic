// Jeux Steam installés : « lance Celeste » démarre le jeu directement (Steam s'ouvre tout seul si besoin).
// Steam natif ou Flatpak ; la liste vient des fichiers appmanifest_*.acf de chaque bibliothèque.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FLATPAK_ID: &str = "com.valvesoftware.Steam";

fn roots() -> Vec<(PathBuf, bool)> {
    let home = crate::tools::home();
    [
        (home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"), true),
        (home.join(".local/share/Steam"), false),
        (home.join(".steam/steam"), false),
    ]
    .into_iter()
    .filter(|(p, _)| p.join("steamapps").is_dir())
    .collect()
}

/// Valeur d'une clé dans un fichier VDF (format texte de Steam) : "clé"   "valeur"
fn values<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let pat = format!("\"{key}\"");
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix(&pat)?.trim();
            rest.strip_prefix('"')?.strip_suffix('"')
        })
        .collect()
}

fn libraries(root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    if let Ok(t) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        for p in values(&t, "path") {
            let p = PathBuf::from(p);
            if !libs.contains(&p) {
                libs.push(p);
            }
        }
    }
    libs
}

/// (nom, appid, steam flatpak ?) des jeux installés (outils Proton/Runtime exclus).
pub fn installed() -> Vec<(String, String, bool)> {
    let mut out: Vec<(String, String, bool)> = Vec::new();
    for (root, flatpak) in roots() {
        for lib in libraries(&root) {
            let Ok(entries) = std::fs::read_dir(lib.join("steamapps")) else { continue };
            for e in entries.flatten() {
                let file = e.file_name().to_string_lossy().to_string();
                if !(file.starts_with("appmanifest_") && file.ends_with(".acf")) {
                    continue;
                }
                let Ok(t) = std::fs::read_to_string(e.path()) else { continue };
                let (Some(id), Some(name)) = (values(&t, "appid").first().copied(), values(&t, "name").first().copied()) else { continue };
                let tool = ["Proton", "Steam Linux Runtime", "Steamworks", "Steam Runtime"].iter().any(|w| name.contains(w));
                if !tool && !out.iter().any(|g| g.1 == id) {
                    out.push((name.to_string(), id.to_string(), flatpak));
                }
            }
        }
    }
    out
}

/// Le jeu installé qui correspond au nom dit (« celeste », « hollow night » …).
pub fn find(query: &str) -> Option<(String, String, bool)> {
    let q = crate::tools::normalize(query);
    if q.len() < 3 {
        return None;
    }
    let games = installed();
    let score = |name: &str| -> u8 {
        let n = crate::tools::normalize(name);
        if n == q { 3 }
        else if n.starts_with(&q) || (q.starts_with(&n) && n.len() >= 4) { 2 }
        else if n.contains(&q) || (n.len() >= 5 && q.contains(&n)) || crate::files::close(&q, &n) { 1 }
        else { 0 }
    };
    games.into_iter().map(|g| (score(&g.0), g)).filter(|(s, _)| *s > 0).max_by_key(|(s, _)| *s).map(|(_, g)| g)
}

pub fn launch(game: &(String, String, bool)) -> Result<String, String> {
    let url = format!("steam://rungameid/{}", game.1);
    let mut cmd = if game.2 {
        let mut c = Command::new("flatpak");
        c.args(["run", FLATPAK_ID, &url]);
        c
    } else {
        let mut c = Command::new("steam");
        c.arg(&url);
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("impossible de lancer Steam : {e}"))?;
    Ok(format!("{} lancé via Steam", game.0))
}
