// Gestion des fenêtres KDE (Wayland) avec kdotool.
use std::process::Command;

/// Fenêtres « système » à ne jamais montrer ni toucher.
const IGNORED_CLASSES: &[&str] = &["plasmashell", "xwaylandvideobridge", "org.kde.plasmashell", "krunner"];

fn kdotool(args: &[&str]) -> Result<String, String> {
    let out = Command::new("kdotool")
        .args(args)
        .output()
        .map_err(|e| format!("kdotool introuvable ({e}) : installe-le avec « sudo dnf install kdotool »"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

struct Window {
    id: String,
    class: String,
    title: String,
}

impl Window {
    fn label(&self) -> String {
        format!("{} — {}", self.class, self.title)
    }
}

fn describe(id: &str) -> Window {
    Window {
        id: id.to_string(),
        class: kdotool(&["getwindowclassname", id]).unwrap_or_default(),
        title: kdotool(&["getwindowname", id]).unwrap_or_default(),
    }
}

/// Toutes les fenêtres utilisateur (sans le bureau, les panneaux…).
fn all_windows() -> Result<Vec<Window>, String> {
    let ids = kdotool(&["search", "."])?;
    Ok(ids
        .lines()
        .filter(|l| !l.is_empty())
        .map(describe)
        .filter(|w| !w.title.is_empty() && !IGNORED_CLASSES.contains(&w.class.as_str()))
        .collect())
}

pub fn list() -> Result<String, String> {
    let windows = all_windows()?;
    let active = kdotool(&["getactivewindow"]).unwrap_or_default();
    if windows.is_empty() {
        return Ok("aucune fenêtre ouverte".into());
    }
    Ok(windows
        .iter()
        .map(|w| format!("{}{}", w.label(), if w.id == active { "  (active)" } else { "" }))
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Trouve les fenêtres dont la classe ou le titre contient `name` ("active" = fenêtre au premier plan).
fn find(name: &str) -> Result<Vec<Window>, String> {
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("active") {
        let id = kdotool(&["getactivewindow"])?;
        return Ok(vec![describe(&id)]);
    }
    let needle = crate::tools::normalize(name);
    Ok(all_windows()?
        .into_iter()
        .filter(|w| {
            crate::tools::normalize(&w.class).contains(&needle) || crate::tools::normalize(&w.title).contains(&needle)
        })
        .collect())
}

/// Fenêtres que « ferme tout » fermerait : toutes, sauf Synaptic.
fn all_but_synaptic() -> Result<Vec<Window>, String> {
    Ok(all_windows()?.into_iter().filter(|w| !crate::tools::normalize(&w.class).contains("synaptic")).collect())
}

/// « Ferme tout » : chaque fenêtre reçoit la même demande que le clic sur ×
/// (une appli avec du travail non enregistré peut encore demander de sauvegarder).
pub fn close_all() -> Result<String, String> {
    let windows = all_but_synaptic()?;
    if windows.is_empty() {
        return Ok("aucune fenêtre à fermer".into());
    }
    let mut closed = Vec::new();
    for w in &windows {
        if kdotool(&["windowclose", &w.id]).is_ok() {
            closed.push(w.class.rsplit('.').next().unwrap_or(&w.class).to_string());
        }
    }
    closed.dedup();
    Ok(format!("{} fenêtre(s) fermée(s) : {}", closed.len(), closed.join(", ")))
}

/// « tout », « toutes les applis »… : le nom donné veut dire « toutes les fenêtres ».
fn means_all(name: &str) -> bool {
    let n = crate::tools::normalize(name);
    ["tout", "toutes", "tous", "all"].iter().any(|w| n == *w)
        || ((n.starts_with("tout") || n.starts_with("tous")) && ["appli", "application", "fenetre", "programme", "logiciel", "app"].iter().any(|w| n.contains(w)))
}

/// action : activer, fermer, reduire, plein_ecran, maximiser, toujours_devant.
pub fn act(action: &str, name: &str) -> Result<String, String> {
    if action == "fermer" && means_all(name) {
        return close_all();
    }
    let matches = find(name)?;
    let Some(first) = matches.first() else {
        return Err(format!("aucune fenêtre ne correspond à '{name}'. Fenêtres ouvertes:\n{}", list()?));
    };
    // Fermer est la seule action qui peut faire perdre quelque chose : on exige une cible unique.
    if action == "fermer" && matches.len() > 1 {
        return Err(format!(
            "plusieurs fenêtres correspondent à '{name}', précise laquelle:\n{}",
            matches.iter().map(|w| w.label()).collect::<Vec<_>>().join("\n")
        ));
    }
    let id = first.id.as_str();
    match action {
        "activer" => kdotool(&["windowactivate", id])?,
        "fermer" => kdotool(&["windowclose", id])?,
        "reduire" => kdotool(&["windowminimize", id])?,
        "plein_ecran" => kdotool(&["windowstate", "--toggle", "FULLSCREEN", id])?,
        "maximiser" => kdotool(&["windowstate", "--toggle", "MAXIMIZED", id])?,
        "toujours_devant" => kdotool(&["windowstate", "--toggle", "ABOVE", id])?,
        other => return Err(format!("action inconnue: {other}")),
    };
    Ok(format!("{action}: {}", first.label()))
}

/// Attend (jusqu'à `secs` secondes) qu'une fenêtre correspondant à l'un des `names` existe,
/// puis la met au premier plan. Renvoie son libellé.
pub fn wait_and_activate(names: &[&str], secs: u64) -> Option<String> {
    // On ne fait pas attendre la réponse plus de 4 s : si la fenêtre tarde (appli lente à démarrer,
    // titre inattendu), on continue à la guetter en arrière-plan pour la mettre au premier plan.
    const BLOCKING: u64 = 4;
    if let Some(found) = wait_for(names, secs.min(BLOCKING)) {
        return Some(found);
    }
    if secs > BLOCKING {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        std::thread::spawn(move || {
            let refs: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
            wait_for(&refs, secs - BLOCKING);
        });
    }
    None
}

fn wait_for(names: &[&str], secs: u64) -> Option<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        for name in names {
            if crate::tools::normalize(name).len() < 3 {
                continue;
            }
            if let Ok(found) = find(name) {
                if let Some(w) = found.first() {
                    kdotool(&["windowactivate", &w.id]).ok();
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    return Some(w.label());
                }
            }
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

/// (id, pid, libellé) de la fenêtre active, ou de la première fenêtre correspondant à `name`.
pub fn target(name: Option<&str>) -> Result<(String, u32, String), String> {
    let w = match name.map(str::trim).filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("active")) {
        Some(n) => find(n)?.into_iter().next()
            .ok_or_else(|| format!("aucune fenêtre ne correspond à '{n}'"))?,
        None => describe(&kdotool(&["getactivewindow"])?),
    };
    let pid: u32 = kdotool(&["getwindowpid", &w.id])?
        .trim().parse().map_err(|_| "pid de la fenêtre inconnu".to_string())?;
    Ok((w.id.clone(), pid, w.label()))
}

pub fn activate_id(id: &str) -> Result<(), String> {
    kdotool(&["windowactivate", id]).map(|_| ())
}

#[cfg(test)]
mod tests {
    #[test]
    fn tout() {
        for n in ["tout", "Tout", "toutes les applis", "toutes les fenêtres", "tous les programmes"] {
            assert!(super::means_all(n), "{n}");
        }
        for n in ["firefox", "dolphin", "active", "toutou"] {
            assert!(!super::means_all(n), "{n}");
        }
    }
}
