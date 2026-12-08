// Mémoire persistante : des faits courts que Synaptic retient d'une conversation à l'autre
// (« Nathan-OS est dans ~/Dev/Nathan-OS », « réponds court »…).
// Stockés dans ~/.config/synaptic/memoire.json, visibles et effaçables dans les Réglages.
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_FACTS: usize = 60;
const MAX_LEN: usize = 200;

static CACHE: Mutex<Option<Vec<String>>> = Mutex::new(None);

fn path() -> PathBuf {
    crate::system::config_dir().join("memoire.json")
}

pub fn all() -> Vec<String> {
    let mut cache = CACHE.lock().unwrap();
    if cache.is_none() {
        let facts = std::fs::read_to_string(path())
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
            .unwrap_or_default();
        *cache = Some(facts);
    }
    cache.clone().unwrap_or_default()
}

fn save(facts: Vec<String>) -> Result<(), String> {
    std::fs::create_dir_all(crate::system::config_dir()).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&facts).map_err(|e| e.to_string())?;
    std::fs::write(path(), json).map_err(|e| e.to_string())?;
    *CACHE.lock().unwrap() = Some(facts);
    crate::status::emit("memory", all());
    Ok(())
}

pub fn add(fact: &str) -> Result<String, String> {
    let fact: String = fact.trim().chars().take(MAX_LEN).collect();
    if fact.is_empty() {
        return Err("rien à retenir".into());
    }
    if looks_secret(&fact) {
        return Err("je ne retiens jamais de mot de passe, de clé ou de code secret".into());
    }
    let mut facts = all();
    let n = crate::tools::normalize(&fact);
    if facts.iter().any(|f| crate::tools::normalize(f) == n) {
        return Ok(format!("je le savais déjà : {fact}"));
    }
    facts.push(fact.clone());
    let excess = facts.len().saturating_sub(MAX_FACTS);
    facts.drain(..excess);
    save(facts)?;
    Ok(format!("retenu : {fact}"))
}

/// Oublie les faits qui contiennent `query` (mots approximatifs acceptés).
pub fn forget(query: &str) -> Result<String, String> {
    let q = crate::tools::normalize(query);
    if q.is_empty() {
        return Err("précise ce qu'il faut oublier".into());
    }
    let facts = all();
    let (gone, kept): (Vec<String>, Vec<String>) =
        facts.into_iter().partition(|f| crate::tools::normalize(f).contains(&q));
    if gone.is_empty() {
        return Err(format!("je n'ai rien retenu qui parle de « {query} »"));
    }
    save(kept)?;
    Ok(format!("oublié : {}", gone.join(" ; ")))
}

pub fn forget_index(i: usize) -> Result<Vec<String>, String> {
    let mut facts = all();
    if i >= facts.len() {
        return Err("souvenir introuvable".into());
    }
    facts.remove(i);
    save(facts)?;
    Ok(all())
}

/// Mot de passe, clé d'API, code… : jamais stocké.
pub(crate) fn looks_secret(fact: &str) -> bool {
    let n = crate::tools::normalize(fact);
    let words = ["motdepasse", "password", "mdp", "codepin", "codesecret", "cleapi", "apikey", "token", "codecb", "cartebancaire"];
    words.iter().any(|w| n.contains(w))
        || ["sk-", "gsk_", "AIza", "ghp_", "xox"].iter().any(|p| fact.contains(p))
        // Longue suite de lettres et chiffres mélangés, sans espace : ressemble à une clé.
        || fact.split_whitespace().any(|w| w.len() >= 24 && w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic()))
}

/// Bloc ajouté au prompt système.
pub fn prompt_section() -> String {
    let facts = all();
    if facts.is_empty() {
        return String::new();
    }
    format!(
        "\n\nCe que tu sais de l'utilisateur (mémoire, à utiliser sans le rappeler à chaque fois):\n{}",
        facts.iter().map(|f| format!("- {f}")).collect::<Vec<_>>().join("\n")
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn secrets_refuses() {
        for t in ["mon mot de passe est chat123", "ma clé API c'est sk-abc", "le code PIN de ma carte est 1234",
                  "token ghp_abcdefghijklmnop", "a8f9d7e6c5b4a3f2e1d0c9b8a7f6"] {
            assert!(super::looks_secret(t), "{t}");
        }
        for t in ["Nathan-OS est dans ~/Dev/Nathan-OS", "préfère les réponses courtes", "mon éditeur est nvim"] {
            assert!(!super::looks_secret(t), "{t}");
        }
    }
}
