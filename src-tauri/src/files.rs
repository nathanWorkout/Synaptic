// Recherche de fichiers dans le dossier personnel, par mots approchés :
// « lettre de motivation » trouve aussi « LetterMotivModel.docx » (abréviation, anglais, fautes).
// Lecture des NOMS seulement (jamais du contenu), dossiers cachés ignorés.
use std::path::PathBuf;
use std::time::SystemTime;

const SKIP: &[&str] = &[
    "node_modules", "target", "venv", ".venv", "__pycache__", "build", "dist", "android-studio",
    "Android", "snap", "go", "site-packages",
];
const STOP_WORDS: &[&str] = &["mon", "ma", "mes", "le", "la", "les", "de", "des", "du", "un", "une", "fichier", "the", "my", "of"];

fn kind_of(ext: &str) -> &'static str {
    match ext {
        "doc" | "docx" | "odt" | "rtf" | "pdf" | "txt" | "md" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp" => "document",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" => "image",
        "mp4" | "mkv" | "webm" | "avi" | "mov" => "video",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" => "audio",
        _ => "autre",
    }
}

/// Découpe un nom de fichier en mots : séparateurs, chiffres et MajusculesCollées.
fn tokens(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() { out.push(std::mem::take(&mut cur)); }
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = c.is_lowercase();
        cur.push(c);
    }
    if !cur.is_empty() { out.push(cur); }
    out.iter().map(|t| crate::tools::normalize(t)).filter(|t| !t.is_empty()).collect()
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = row;
    }
    prev[b.len()]
}

/// Un mot cherché correspond-il à un mot du nom ? (égal, abréviation, ou faute légère)
fn word_matches(q: &str, t: &str) -> bool {
    if q == t {
        return true;
    }
    let (ql, tl) = (q.chars().count(), t.chars().count());
    (tl >= 3 && q.starts_with(t) && tl * 2 >= ql.min(8)) // « motiv » pour « motivation »
        || (ql >= 3 && t.starts_with(q))                  // « cv » trop court, « lettr » ok
        || (ql >= 5 && tl >= 5 && distance(q, t) <= 2)   // « lettre » / « letter »
        || (ql >= 5 && t.contains(q))                     // mot collé dans un nom sans séparateur
}

fn modified(p: &PathBuf) -> SystemTime {
    std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

pub fn search(mots: &str, kind: &str) -> Result<String, String> {
    let words: Vec<String> = mots
        .split(|c: char| c.is_whitespace() || c == ',' || c == '/')
        .map(crate::tools::normalize)
        .filter(|w| w.len() >= 2 && !STOP_WORDS.contains(&w.as_str()))
        .collect();
    if words.is_empty() {
        return Err("donne au moins un mot à chercher".into());
    }

    // (mots trouvés, bonus document, date, chemin)
    let mut found: Vec<(usize, bool, SystemTime, PathBuf)> = Vec::new();
    let mut queue = vec![(crate::tools::home(), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            visited += 1;
            if visited > 300_000 {
                break;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 10 {
                    queue.push((e.path(), depth + 1));
                }
                continue;
            }
            let ext = name.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
            let k = kind_of(&ext);
            if kind != "tout" && !kind.is_empty() && k != kind {
                continue;
            }
            let toks = tokens(name.rsplit_once('.').map(|(b, _)| b).unwrap_or(&name));
            let score = words.iter().filter(|w| toks.iter().any(|t| word_matches(w, t))).count();
            if score > 0 {
                found.push((score, k == "document", modified(&e.path()), e.path()));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
    if found.is_empty() {
        return Ok(format!("aucun fichier trouvé pour « {mots} »"));
    }
    let best = found[0].0;
    let home = crate::tools::home();
    Ok(found
        .iter()
        .filter(|f| f.0 + 1 >= best) // les meilleurs, et ceux à un mot près
        .take(8)
        .map(|f| {
            let days = f.2.elapsed().map(|d| d.as_secs() / 86_400).unwrap_or(0);
            let when = match days { 0 => "aujourd'hui".to_string(), 1 => "hier".to_string(), d => format!("il y a {d} jours") };
            let shown = f.3.strip_prefix(&home).map(|p| format!("~/{}", p.display())).unwrap_or_else(|_| f.3.display().to_string());
            format!("{shown} (modifié {when})")
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mots_approches() {
        let t = tokens("LetterMotivModel");
        assert_eq!(t, vec!["letter", "motiv", "model"]);
        assert!(word_matches("lettre", "letter"));
        assert!(word_matches("motivation", "motiv"));
        assert!(word_matches("cv", "cv"));
        assert!(!word_matches("motivation", "mo"));
        assert!(!word_matches("lettre", "test"));
    }
}
