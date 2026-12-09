// Raccourcis : les dossiers, playlists Deezer et liens que l'utilisateur utilise souvent, sous un nom.
// « Nathan-OS » -> ~/Dev/Nathan-OS, « jeux vidéo » -> https://www.deezer.com/fr/playlist/…
// Gardés dans ~/.config/synaptic/raccourcis.json, modifiables dans les Réglages ou à la voix.
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Shortcut {
    pub nom: String,
    /// "dossier", "playlist" ou "lien"
    pub r#type: String,
    pub valeur: String,
}

const MAX: usize = 100;

fn path() -> std::path::PathBuf {
    crate::system::config_dir().join("raccourcis.json")
}

pub fn all() -> Vec<Shortcut> {
    match std::fs::read_to_string(path()) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => {
            // Première fois : on part des dossiers de projets évidents.
            let mut v = Vec::new();
            let os = crate::tools::home().join("Dev/Nathan-OS");
            if os.is_dir() {
                v.push(Shortcut { nom: "Nathan-OS".into(), r#type: "dossier".into(), valeur: "~/Dev/Nathan-OS".into() });
            }
            save(v.clone()).ok();
            v
        }
    }
}

pub fn save(list: Vec<Shortcut>) -> Result<Vec<Shortcut>, String> {
    let list: Vec<Shortcut> = list
        .into_iter()
        .filter(|s| !s.nom.trim().is_empty())
        .map(|s| Shortcut {
            nom: s.nom.trim().chars().take(60).collect(),
            r#type: if ["dossier", "playlist", "lien"].contains(&s.r#type.as_str()) { s.r#type } else { "lien".into() },
            valeur: s.valeur.trim().chars().take(500).collect(),
        })
        .take(MAX)
        .collect();
    std::fs::create_dir_all(crate::system::config_dir()).map_err(|e| e.to_string())?;
    std::fs::write(path(), serde_json::to_string_pretty(&list).unwrap_or_default()).map_err(|e| e.to_string())?;
    crate::status::emit("shortcuts", list.clone());
    Ok(list)
}

fn words(s: &str) -> Vec<String> {
    const STOP: &[&str] = &["et", "de", "la", "le", "les", "ma", "mon", "mes", "des", "du", "d", "l", "un", "une"];
    s.split(|c: char| !c.is_alphanumeric())
        .map(crate::tools::normalize)
        .filter(|w| !w.is_empty() && !STOP.contains(&w.as_str()))
        .collect()
}

/// Meilleur raccourci pour un nom dit à voix haute : tous les mots du nom présents d'abord,
/// puis le plus de mots en commun (« films et jeux » -> « Films/Jeux », « jeux vidéo » -> « Jeux »).
fn best<'a>(list: &'a [Shortcut], name: &str, kind: Option<&str>) -> Option<&'a Shortcut> {
    let q = crate::tools::normalize(name);
    let qw = words(name);
    if q.len() < 2 {
        return None;
    }
    let near = |a: &str, b: &str| a == b || crate::files::close(a, b) || (a.len() >= 4 && b.len() >= 4 && (a.starts_with(b) || b.starts_with(a)));
    list.iter()
        .filter(|s| kind.map_or(true, |k| s.r#type == k))
        .filter_map(|s| {
            let n = crate::tools::normalize(&s.nom);
            if n == q {
                return Some((100, s));
            }
            let nw = words(&s.nom);
            let matched = nw.iter().filter(|w| qw.iter().any(|x| near(w, x))).count();
            let score = if matched > 0 {
                matched as u32 + if matched == nw.len() { 10 } else { 0 }
            } else if n.len() >= 3 && (q.contains(&n) || n.contains(&q)) || crate::files::close(&q, &n) {
                1
            } else {
                0
            };
            (score > 0).then_some((score, s))
        })
        .max_by_key(|(sc, _)| *sc)
        .map(|(_, s)| s)
}

/// Le raccourci (d'un type donné, ou de n'importe quel type) dont le nom correspond le mieux.
pub fn find(name: &str, kind: Option<&str>) -> Option<Shortcut> {
    best(&all(), name, kind).cloned()
}

/// Chemin d'un raccourci de dossier (~ développé).
pub fn folder(name: &str) -> Option<std::path::PathBuf> {
    let s = find(name, Some("dossier"))?;
    let p = match s.valeur.strip_prefix("~/") {
        Some(rest) => crate::tools::home().join(rest),
        None => std::path::PathBuf::from(&s.valeur),
    };
    p.is_dir().then_some(p)
}

/// Ajout (ou mise à jour si le nom existe déjà) — utilisé à la voix.
pub fn add(nom: &str, kind: &str, valeur: &str) -> Result<String, String> {
    if nom.trim().is_empty() || valeur.trim().is_empty() {
        return Err("il faut un nom et une valeur".into());
    }
    let mut list = all();
    let n = crate::tools::normalize(nom);
    list.retain(|s| crate::tools::normalize(&s.nom) != n);
    list.push(Shortcut { nom: nom.into(), r#type: kind.into(), valeur: valeur.into() });
    save(list)?;
    Ok(format!("raccourci « {nom} » enregistré ({kind} : {valeur})"))
}

pub fn remove(nom: &str) -> Result<String, String> {
    let s = find(nom, None).ok_or_else(|| format!("aucun raccourci « {nom} »"))?;
    let mut list = all();
    list.retain(|x| x.nom != s.nom);
    save(list)?;
    Ok(format!("raccourci « {} » supprimé", s.nom))
}

/// Bloc ajouté au prompt système.
pub fn prompt_section() -> String {
    let list = all();
    if list.is_empty() {
        return String::new();
    }
    let kind = |t: &str| match t { "dossier" => "dossier", "playlist" => "playlist Deezer", _ => "lien" };
    format!(
        "\n\nRaccourcis de l'utilisateur (utilise-les directement, sans chercher) :\n{}",
        list.iter().map(|s| format!("- {} ({}) : {}", s.nom, kind(&s.r#type), s.valeur)).collect::<Vec<_>>().join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_approches() {
        let pl = |n: &str| Shortcut { nom: n.into(), r#type: "playlist".into(), valeur: String::new() };
        let list = vec![pl("Jeux"), pl("Films/Jeux"), pl("Coups de cœur"), pl("minecraft music discs"), pl("Sport"),
                        pl("Très cool"), pl("outsider house ☆")];
        let get = |q: &str| best(&list, q, Some("playlist")).map(|s| s.nom.clone());
        assert_eq!(get("jeux vidéo").as_deref(), Some("Jeux"));
        assert_eq!(get("films et jeux").as_deref(), Some("Films/Jeux"));
        assert_eq!(get("coups de coeur").as_deref(), Some("Coups de cœur"));
        assert_eq!(get("minecraft").as_deref(), Some("minecraft music discs"));
        assert_eq!(get("tres cool").as_deref(), Some("Très cool"));
        assert_eq!(get("outsider house").as_deref(), Some("outsider house ☆"));
        assert_eq!(get("musique de sport").as_deref(), Some("Sport"));
        assert_eq!(get("jazz"), None);
    }
}
