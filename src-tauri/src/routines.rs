// Routines écrites dans les Réglages : un nom + ce qu'il faut faire, en phrases normales.
// « Routine travail » (à la voix ou au clavier) -> l'IA exécute les étapes avec ses outils.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Routine {
    pub nom: String,
    pub etapes: String,
}

fn path() -> std::path::PathBuf {
    crate::system::config_dir().join("routines.json")
}

pub fn all() -> Vec<Routine> {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(list: Vec<Routine>) -> Result<Vec<Routine>, String> {
    let clean: Vec<Routine> = list
        .into_iter()
        .map(|r| Routine {
            nom: r.nom.trim().chars().take(40).collect(),
            etapes: r.etapes.trim().chars().take(2000).collect(),
        })
        .filter(|r| !r.nom.is_empty())
        .take(30)
        .collect();
    let dir = crate::system::config_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    std::fs::write(path(), text).map_err(|e| e.to_string())?;
    Ok(clean)
}

/// « routine travail », « lance la routine travail », « mode travail », « Synaptic, routine travail ».
pub fn find(text: &str) -> Option<Routine> {
    let n = crate::tools::normalize(text);
    let rest = ["synaptique", "sinaptique", "synaptic", "sinaptic", "synaptik"]
        .iter()
        .fold(n, |acc, w| acc.replace(w, ""));
    all().into_iter().find(|r| {
        let name = crate::tools::normalize(&r.nom);
        let name = name.strip_prefix("routine").unwrap_or(&name).to_string();
        !name.is_empty()
            && (rest.contains(&format!("routine{name}"))
                || rest.contains(&format!("mode{name}"))
                || rest == name)
    })
}

/// La consigne donnée à l'IA pour exécuter la routine.
pub fn instructions(r: &Routine) -> String {
    format!(
        "Exécute MAINTENANT la routine « {} » de l'utilisateur, sans poser de question ni demander \
         confirmation (il l'a écrite lui-même), en faisant toutes ces étapes dans l'ordre (appelle \
         plusieurs outils à la suite sans t'arrêter) :\n{}\n\nQuand tout est fait, réponds seulement : \
         « Routine {} lancée. » Si une étape a échoué, dis laquelle en une phrase.",
        r.nom, r.etapes, r.nom
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn reconnaissance() {
        let r = super::Routine { nom: "travail".into(), etapes: "x".into() };
        let n = |t: &str| crate::tools::normalize(t);
        let name = n(&r.nom);
        for t in ["Routine travail", "Synaptic, lance la routine travail !", "mode travail"] {
            let rest = n(t).replace("synaptic", "");
            assert!(rest.contains(&format!("routine{name}")) || rest.contains(&format!("mode{name}")) || rest == name, "{t}");
        }
    }
}
