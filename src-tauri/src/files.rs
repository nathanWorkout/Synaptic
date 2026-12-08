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

/// Presque le même mot (faute de transcription) : « hollownight » / « hollowknight ».
pub(crate) fn close(a: &str, b: &str) -> bool {
    a.chars().count() >= 5 && b.chars().count() >= 5 && distance(a, b) <= 2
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

/// Dossier où chercher : chemin (~/…, absolu) ou nom approché (« nathan os » -> ~/Dev/Nathan-OS).
fn resolve_dir(dossier: &str) -> Result<PathBuf, String> {
    let d = dossier.trim();
    if d.is_empty() {
        return Ok(crate::tools::home());
    }
    let path = if let Some(rest) = d.strip_prefix("~/") {
        crate::tools::home().join(rest)
    } else {
        PathBuf::from(d)
    };
    if path.is_absolute() && path.is_dir() {
        return Ok(path);
    }
    let found = crate::tools::trouver_dossier(d)?;
    found
        .lines()
        .next()
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .ok_or_else(|| format!("aucun dossier ressemblant à « {d} »"))
}

fn shown(p: &std::path::Path) -> String {
    let home = crate::tools::home();
    p.strip_prefix(&home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| p.display().to_string())
}

fn when(t: SystemTime) -> String {
    match t.elapsed().map(|d| d.as_secs() / 86_400).unwrap_or(0) {
        0 => "aujourd'hui".into(),
        1 => "hier".into(),
        d => format!("il y a {d} jours"),
    }
}

/// Recherche dans le CONTENU des fichiers texte (ripgrep), comme `grep -ril`.
fn search_content(texte: &str, root: &std::path::Path, extension: &str) -> Result<String, String> {
    let mut cmd = std::process::Command::new("rg");
    cmd.args(["--files-with-matches", "--ignore-case", "--fixed-strings", "--max-filesize", "2M", "--max-count", "1"]);
    for d in SKIP {
        cmd.arg("--glob").arg(format!("!{d}/"));
    }
    if !extension.is_empty() {
        cmd.arg("--glob").arg(format!("*.{extension}"));
    }
    let out = cmd.arg("--").arg(texte).arg(root)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("rg: {e}"))?;
    let mut files: Vec<PathBuf> = String::from_utf8_lossy(&out.stdout).lines().map(PathBuf::from).collect();
    if files.is_empty() {
        return Ok(format!("aucun fichier de {} ne contient « {texte} »", shown(root)));
    }
    let total = files.len();
    files.sort_by_key(|p| std::cmp::Reverse(modified(p)));
    let list = files.iter().take(15).map(|p| format!("{} (modifié {})", shown(p), when(modified(p)))).collect::<Vec<_>>().join("\n");
    Ok(if total > 15 { format!("{total} fichiers contiennent « {texte} » ; les 15 plus récents :\n{list}") } else { list })
}

pub fn search(mots: &str, kind: &str, dossier: &str, extension: &str, contenu: &str) -> Result<String, String> {
    let root = resolve_dir(dossier)?;
    let extension = extension.trim().trim_start_matches('.').to_lowercase();
    if !contenu.trim().is_empty() {
        return search_content(contenu.trim(), &root, &extension);
    }
    let words: Vec<String> = mots
        .split(|c: char| c.is_whitespace() || c == ',' || c == '/')
        .map(|w| w.rsplit_once('.').filter(|(b, _)| !b.is_empty()).map(|(b, _)| b).unwrap_or(w)) // « kernel.c » -> « kernel »
        .map(crate::tools::normalize)
        .filter(|w| w.len() >= 2 && !STOP_WORDS.contains(&w.as_str()))
        .collect();
    if words.is_empty() && extension.is_empty() && dossier.trim().is_empty() {
        return Err("donne au moins un mot, une extension ou un dossier".into());
    }

    // (mots trouvés, bonus document, date, chemin)
    let mut found: Vec<(usize, bool, SystemTime, PathBuf)> = Vec::new();
    let mut queue = vec![(root.clone(), 0usize)];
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
                if depth < 12 {
                    queue.push((e.path(), depth + 1));
                }
                continue;
            }
            let ext = name.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
            if !extension.is_empty() && ext != extension {
                continue;
            }
            let k = kind_of(&ext);
            if extension.is_empty() && kind != "tout" && !kind.is_empty() && k != kind {
                continue;
            }
            let score = if words.is_empty() {
                1 // pas de mot : tous les fichiers du dossier (et de l'extension) conviennent
            } else {
                let toks = tokens(name.rsplit_once('.').map(|(b, _)| b).unwrap_or(&name));
                words.iter().filter(|w| toks.iter().any(|t| word_matches(w, t))).count()
            };
            if score > 0 {
                found.push((score, k == "document", modified(&e.path()), e.path()));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)));
    if found.is_empty() {
        return Ok(format!("aucun fichier trouvé dans {}", shown(&root)));
    }
    let best = found[0].0;
    let good: Vec<_> = found.iter().filter(|f| f.0 + 1 >= best).collect();
    let limit = if words.is_empty() { 15 } else { 8 };
    let list = good.iter().take(limit).map(|f| format!("{} (modifié {})", shown(&f.3), when(f.2))).collect::<Vec<_>>().join("\n");
    Ok(if good.len() > limit { format!("{} fichiers trouvés ; les {limit} premiers :\n{list}", good.len()) } else { list })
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
