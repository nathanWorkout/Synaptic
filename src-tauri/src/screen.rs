// « Regarde mon écran » : capture d'écran (spectacle), réduite, puis lue par l'IA de vision
// du fournisseur actif (ChatGPT ou Gemini). Seulement quand on le demande ; l'image n'est
// pas gardée (fichiers temporaires effacés aussitôt).
use serde_json::{json, Value};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn capture(window_only: bool) -> Result<String, String> {
    let dir = std::env::temp_dir();
    let png = dir.join(format!("synaptic_ecran_{}.png", std::process::id()));
    let jpg = dir.join(format!("synaptic_ecran_{}.jpg", std::process::id()));
    std::fs::remove_file(&png).ok();
    Command::new("spectacle")
        .args([if window_only { "-a" } else { "-f" }, "-b", "-n", "-o"])
        .arg(&png)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status()
        .map_err(|e| format!("spectacle introuvable : {e}"))?;
    let end = Instant::now() + Duration::from_secs(6);
    while std::fs::metadata(&png).map(|m| m.len() == 0).unwrap_or(true) {
        if Instant::now() > end {
            return Err("la capture d'écran a échoué".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(150)); // fin d'écriture
    // Réduite : lisible pour l'IA, et bien moins chère à envoyer.
    let ok = Command::new("magick")
        .arg(&png).args(["-resize", "1600x1600>", "-quality", "82"]).arg(&jpg)
        .status().map(|s| s.success()).unwrap_or(false);
    std::fs::remove_file(&png).ok();
    if !ok {
        return Err("impossible de réduire la capture (ImageMagick)".into());
    }
    let out = Command::new("base64").args(["-w", "0"]).arg(&jpg).output().map_err(|e| e.to_string())?;
    std::fs::remove_file(&jpg).ok();
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn prompt(question: &str) -> String {
    format!(
        "Voici une capture de l'écran de l'utilisateur (Linux, KDE). Question ou besoin : « {} ».\n\
         Décris ce qui est utile pour y répondre : quelle application, ce qu'elle montre, et recopie \
         MOT POUR MOT le texte important (messages d'erreur, lignes de code concernées, titres). \
         Sois factuel et concis, en français.",
        if question.trim().is_empty() { "que vois-tu à l'écran ?" } else { question.trim() }
    )
}

fn ask_openai(image: &str, question: &str) -> Result<String, String> {
    let key = std::env::var("OPENAI_API_KEY").map_err(|_| "OPENAI_API_KEY manquante".to_string())?;
    let model = std::env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-5-mini".to_string());
    let mut body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": [
            { "type": "text", "text": prompt(question) },
            { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{image}"), "detail": "high" } }
        ]}]
    });
    if model.starts_with("gpt-5") || model.starts_with('o') {
        body["reasoning_effort"] = json!("low");
    }
    let r: Value = reqwest::blocking::Client::new()
        .post("https://api.openai.com/v1/chat/completions")
        .bearer_auth(key)
        .json(&body)
        .send().map_err(|e| format!("OpenAI injoignable : {e}"))?
        .json().map_err(|e| format!("OpenAI : réponse illisible : {e}"))?;
    if let Some(err) = r.get("error") {
        return Err(format!("OpenAI : {}", err["message"].as_str().unwrap_or("erreur inconnue")));
    }
    crate::usage::tokens(
        &model,
        r["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
        r["usage"]["completion_tokens"].as_u64().unwrap_or(0),
    );
    r["choices"][0]["message"]["content"].as_str().map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()).ok_or_else(|| "OpenAI : description vide".into())
}

fn ask_gemini(image: &str, question: &str) -> Result<String, String> {
    let key = std::env::var("GEMINI_API_KEY").map_err(|_| "GEMINI_API_KEY manquante".to_string())?;
    let model = std::env::var("GEMINI_MODEL").unwrap_or_else(|_| "gemini-flash-lite-latest".to_string());
    let body = json!({ "contents": [{ "role": "user", "parts": [
        { "text": prompt(question) },
        { "inline_data": { "mime_type": "image/jpeg", "data": image } }
    ]}]});
    let r: Value = reqwest::blocking::Client::new()
        .post(format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"))
        .header("x-goog-api-key", key)
        .json(&body)
        .send().map_err(|e| format!("Gemini injoignable : {e}"))?
        .json().map_err(|e| format!("Gemini : réponse illisible : {e}"))?;
    if let Some(err) = r.get("error") {
        return Err(format!("Gemini : {}", err["message"].as_str().unwrap_or("erreur inconnue")));
    }
    let text: String = r["candidates"][0]["content"]["parts"].as_array().into_iter().flatten()
        .filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" ");
    Some(text.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(|| "Gemini : description vide".into())
}

/// « Prends une capture d'écran » : zone "fenetre" (fenêtre active), "ecran" (l'écran où est la souris)
/// ou "tous" (tous les écrans). Copiée dans le presse-papiers et enregistrée dans ~/Images/Captures d'écran.
pub fn snapshot(zone: &str) -> Result<String, String> {
    let pictures = Command::new("xdg-user-dir").arg("PICTURES").output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::tools::home().join("Images"));
    let dir = pictures.join("Captures d'écran");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = Command::new("date").arg("+%Y-%m-%d %H-%M-%S").output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let png = dir.join(format!("Capture {stamp}.png"));
    let flag = match zone { "tous" => "-f", "ecran" => "-m", _ => "-a" };
    Command::new("spectacle")
        .args([flag, "-b", "-n", "-o"])
        .arg(&png)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status()
        .map_err(|e| format!("spectacle introuvable : {e}"))?;
    let end = Instant::now() + Duration::from_secs(6);
    while std::fs::metadata(&png).map(|m| m.len() == 0).unwrap_or(true) {
        if Instant::now() > end {
            return Err("la capture d'écran a échoué".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(200)); // fin d'écriture
    let file = std::fs::File::open(&png).map_err(|e| e.to_string())?;
    // wl-copy reste en arrière-plan pour « tenir » le presse-papiers.
    Command::new("wl-copy").args(["--type", "image/png"])
        .stdin(file).stdout(Stdio::null()).stderr(Stdio::null())
        .status()
        .map_err(|e| format!("wl-copy introuvable : {e}"))?;
    Ok(format!("capture copiée dans le presse-papiers et enregistrée : {}", png.display()))
}

/// zone : "ecran" (tout) ou "fenetre" (la fenêtre active).
pub fn look(question: &str, zone: &str) -> Result<String, String> {
    let image = capture(zone == "fenetre")?;
    let seen = if crate::llm::USE_OPENAI.load(Ordering::Relaxed) {
        ask_openai(&image, question)?
    } else {
        ask_gemini(&image, question)?
    };
    Ok(format!("Ce qu'on voit à l'écran :\n{seen}"))
}
