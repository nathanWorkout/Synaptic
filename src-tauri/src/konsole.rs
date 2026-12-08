// Konsole par D-Bus : lire ce qu'affiche le terminal (pour expliquer une erreur) et gérer les onglets.
// Lecture seule pour le texte ; aucune commande n'est envoyée dans un terminal existant.
// Les lignes qui ressemblent à un mot de passe ou une clé sont masquées avant d'être envoyées à l'IA.
use std::process::{Command, Stdio};

fn dbus(dest: &str, path: &str, method: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new("dbus-send")
        .args(["--session", "--print-reply=literal", &format!("--dest={dest}"), path, method])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("dbus-send : {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Nombres d'une réponse D-Bus (« int32 4 », « array [ 1 2 ] ») : les mots de type sont ignorés.
fn numbers(s: &str) -> Vec<i64> {
    s.split_whitespace().filter_map(|t| t.parse().ok()).collect()
}

/// (service, pid) de chaque Konsole ouverte.
fn instances() -> Vec<(String, u32)> {
    let out = dbus("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus.ListNames", &[]).unwrap_or_default();
    let mut v: Vec<(String, u32)> = out
        .split_whitespace()
        .filter_map(|w| w.strip_prefix("org.kde.konsole-").and_then(|p| p.parse().ok()).map(|p| (format!("org.kde.konsole-{p}"), p)))
        .collect();
    v.sort_by_key(|x| x.1);
    v
}

fn active_pid() -> Option<u32> {
    let out = Command::new("kdotool").args(["getactivewindow", "getwindowpid"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// La Konsole visée : celle au premier plan, sinon la plus récente.
fn target() -> Result<(String, u32), String> {
    let all = instances();
    if all.is_empty() {
        return Err("aucune Konsole n'est ouverte".into());
    }
    let active = active_pid();
    Ok(all.iter().find(|i| Some(i.1) == active).cloned().unwrap_or_else(|| all.last().cloned().unwrap()))
}

fn windows(service: &str) -> Vec<String> {
    let xml = dbus(service, "/Windows", "org.freedesktop.DBus.Introspectable.Introspect", &[]).unwrap_or_default();
    let mut v: Vec<String> = xml.split("<node name=\"").skip(1).filter_map(|s| s.split('"').next()).map(|n| format!("/Windows/{n}")).collect();
    if v.is_empty() {
        v.push("/Windows/1".into());
    }
    v
}

fn title(service: &str, id: i64) -> String {
    dbus(service, &format!("/Sessions/{id}"), "org.kde.konsole.Session.title", &["int32:1"]).unwrap_or_default().trim().to_string()
}

/// (fenêtre, onglets, onglet courant)
fn tabs_of(service: &str) -> Vec<(String, Vec<i64>, i64)> {
    windows(service)
        .into_iter()
        .filter_map(|w| {
            let list = numbers(&dbus(service, &w, "org.kde.konsole.Window.sessionList", &[]).ok()?);
            let cur = numbers(&dbus(service, &w, "org.kde.konsole.Window.currentSession", &[]).ok()?).last().copied().unwrap_or(0);
            Some((w, list, cur))
        })
        .collect()
}

fn mask(line: &str) -> String {
    if crate::memory::looks_secret(line) { "[ligne masquée : semble contenir un secret]".into() } else { line.to_string() }
}

/// Dernières lignes affichées dans l'onglet courant de la Konsole visée (ou dans l'onglet nommé).
pub fn read(lines: usize, onglet: &str) -> Result<String, String> {
    let (service, _) = target()?;
    let all = tabs_of(&service);
    let mut session = all.first().map(|t| t.2).ok_or("onglets introuvables")?;
    let mut name = title(&service, session);
    if !onglet.trim().is_empty() {
        let q = crate::tools::normalize(onglet);
        let found = all.iter().flat_map(|t| t.1.iter().copied()).find(|id| crate::tools::normalize(&title(&service, *id)).contains(&q));
        session = found.ok_or_else(|| format!("aucun onglet Konsole ne s'appelle « {onglet} »"))?;
        name = title(&service, session);
    }
    let text = dbus(&service, &format!("/Sessions/{session}"), "org.kde.konsole.Session.getAllDisplayedText", &["boolean:true"])?;
    let all_lines: Vec<&str> = text.lines().map(|l| l.trim_end()).collect();
    let n = lines.clamp(10, 200);
    let start = all_lines.len().saturating_sub(n);
    let body = all_lines[start..].iter().map(|l| mask(l)).collect::<Vec<_>>().join("\n");
    Ok(format!("Onglet Konsole « {name} », {} dernières lignes affichées :\n{body}", all_lines.len() - start))
}

fn activate(pid: u32) {
    if let Ok(out) = Command::new("kdotool").args(["search", "--pid", &pid.to_string()]).output() {
        if let Some(id) = String::from_utf8_lossy(&out.stdout).lines().last() {
            Command::new("kdotool").args(["windowactivate", id]).status().ok();
        }
    }
}

/// action : lister, nouveau (dossier), aller (nom ou numéro), suivant, precedent.
pub fn tabs(action: &str, dossier: &str, nom: &str) -> Result<String, String> {
    let (service, pid) = target()?;
    let all = tabs_of(&service);
    let (window, list, current) = all.first().cloned().ok_or("onglets introuvables")?;
    match action {
        "lister" => {
            let lines: Vec<String> = list.iter().enumerate()
                .map(|(i, id)| format!("{}. {}{}", i + 1, title(&service, *id), if *id == current { " (actif)" } else { "" }))
                .collect();
            Ok(format!("Onglets de la Konsole :\n{}", lines.join("\n")))
        }
        "nouveau" => {
            let dir = if dossier.trim().is_empty() { crate::tools::home() } else { crate::tools::resolve(dossier)? };
            dbus(&service, &window, "org.kde.konsole.Window.newSession", &["string:", &format!("string:{}", dir.display())])?;
            activate(pid);
            crate::tools::set_current_dir(&dir);
            Ok(format!("nouvel onglet ouvert dans {}", dir.display()))
        }
        "suivant" | "precedent" => {
            let m = if action == "suivant" { "org.kde.konsole.Window.nextSession" } else { "org.kde.konsole.Window.prevSession" };
            dbus(&service, &window, m, &[])?;
            activate(pid);
            let cur = numbers(&dbus(&service, &window, "org.kde.konsole.Window.currentSession", &[])?).last().copied().unwrap_or(0);
            Ok(format!("onglet actif : {}", title(&service, cur)))
        }
        "aller" => {
            let q = nom.trim();
            let id = match q.parse::<usize>() {
                Ok(n) if n >= 1 && n <= list.len() => list[n - 1],
                _ => {
                    let nq = crate::tools::normalize(q);
                    *list.iter().find(|id| crate::tools::normalize(&title(&service, **id)).contains(&nq))
                        .ok_or_else(|| format!("aucun onglet ne correspond à « {q} »"))?
                }
            };
            dbus(&service, &window, "org.kde.konsole.Window.setCurrentSession", &[&format!("int32:{id}")])?;
            activate(pid);
            Ok(format!("onglet actif : {}", title(&service, id)))
        }
        other => Err(format!("action inconnue : {other}")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nombres_dbus() {
        assert_eq!(super::numbers("   int32 1\n"), vec![1]);
        assert_eq!(super::numbers("   array [\n      1      2   ]"), vec![1, 2]);
    }
}
