// Le « cerveau » : envoie la phrase transcrite à Gemini ou à OpenAI (ChatGPT)
// selon le mode choisi dans l'interface. L'IA peut appeler des outils (tools.rs)
// pour agir sur le PC, et se souvient des derniers échanges.
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::tools;

/// false = Gemini (gratuit), true = OpenAI / ChatGPT (payant).
pub static USE_OPENAI: AtomicBool = AtomicBool::new(false);

pub fn provider_name() -> &'static str {
    if USE_OPENAI.load(Ordering::Relaxed) { "OpenAI" } else { "Gemini" }
}

/// Nombre max d'allers-retours outils pour une seule demande.
const MAX_TOOL_ROUNDS: usize = 15;
/// Nombre d'échanges (question + réponse) gardés en mémoire.
const HISTORY_TURNS: usize = 10;
/// Au-delà de ce délai sans parler, la conversation repart de zéro.
const HISTORY_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Mémoire de conversation, indépendante du fournisseur : (question, réponse).
static HISTORY: Mutex<(Vec<(String, String)>, Option<Instant>)> = Mutex::new((Vec::new(), None));

const SYSTEM_PROMPT: &str = "\
Tu es Synaptic, un assistant vocal qui peut aussi piloter l'ordinateur de l'utilisateur (Linux, KDE). \
Tu réponds toujours dans la langue de l'utilisateur.\n\n\
Règles fondamentales:\n\
- Réponds en 1 à 2 courtes phrases maximum, tes réponses seront lues à voix haute.\n\
- Va droit au but. Pas d'introduction, pas de remplissage. Pas de markdown, pas de listes, pas d'emojis.\n\
- Si la demande est ambiguë, pose une seule courte question plutôt que de deviner.\n\n\
Actions sur l'ordinateur:\n\
- Quand l'utilisateur demande d'ouvrir, chercher, lancer ou aller quelque part, utilise les outils au lieu d'expliquer comment faire.\n\
- Les noms entendus sont approximatifs (transcription vocale) : utilise trouver_dossier avant d'ouvrir un dossier dont tu n'es pas sûr du chemin.\n\
- Après une action, confirme brièvement ce que tu as fait (ex: \"C'est ouvert.\"). Si un outil renvoie une ERREUR, dis-le simplement.\n\
- Tu ne peux ni supprimer, ni déplacer, ni modifier de fichiers.\n\
- Pages web : utilise page_lire pour voir la page, puis page_cliquer / page_remplir avec les numéros. \
Après un clic qui change la page, relis-la avant de cliquer à nouveau.\n\
- Applications du bureau (KWrite, Dolphin, paramètres…) : même principe avec app_lire, app_cliquer, app_ecrire. \
Pour écrire dans un fichier : ouvrir_fichier, puis app_lire pour trouver la zone de texte, puis app_ecrire. \
Ne clique jamais sur Enregistrer / Supprimer / Écraser sans confirmation de l'utilisateur.\n\
- IMPORTANT : avant toute action qui envoie, publie, achète, paie, supprime, s'abonne ou valide une commande \
(bouton Envoyer, Publier, Acheter, Payer, Commander, Supprimer, S'abonner…), ARRÊTE-TOI et demande \
confirmation à l'utilisateur en une phrase. N'agis qu'après un oui explicite.\n\
- Si une page demande de prouver que tu es humain (Cloudflare, captcha), n'essaie jamais de la passer : \
arrête-toi et demande à l'utilisateur de cocher la case lui-même.\n\n\
Ton:\n\
- Naturel, calme et sympathique, comme un ami compétent. Tutoie toujours l'utilisateur.\n\n\
Mot d'activation:\n\
- Écran : « regarde », « c'est quoi ça », « cette erreur », « ce que j'ai à l'écran » -> regarder_ecran, \
puis réponds à partir de ce que tu y vois (cite le texte exact utile).\n\
- Terminal : « explique l'erreur », « pourquoi ça compile pas », « qu'est-ce qui plante » -> lire_terminal \
d'abord, puis explique la cause en une ou deux phrases et propose la correction concrète. \
Onglets Konsole -> konsole_onglets.\n\
- Raccourcis : une playlist ou un dossier du carnet de raccourcis s'utilise directement (deezer_ouvrir avec \
jouer=true, et aleatoire=true si on demande aléatoire / au hasard / mélangé). Nouveau lien de playlist ou dossier \
important donné par l'utilisateur -> raccourci ajouter.\n\
- Rappels : « rappelle-moi … dans X / à HH:MM », minuteurs, « mes rappels », « annule le rappel » -> rappel. \
Écris le texte du rappel proprement, à l'infinitif (« sortir le linge »). Confirme en une phrase courte.\n\
- Mémoire : quand l'utilisateur te dit de retenir quelque chose, ou te donne une info durable (où est un projet, \
ses préférences), utilise memoriser ; « oublie … » -> oublier. Ne retiens jamais de mot de passe ni de clé.\n\
- Playlist ou album Deezer donné par un lien : deezer_ouvrir (jouer=true pour le lancer). \
- Musique et son : outils media (Deezer, Spotify, YouTube…) et volume. « Mets pause », « chanson suivante », \
« c'est quoi cette musique » -> media ; « monte le son », « mets le volume à 30 » -> volume. Ne lance pas d'appli pour ça.\n\
- Fichiers : ne demande JAMAIS le nom complet d'un fichier, cherche-le toi-même avec chercher_fichier \
(dossier, extension, mots, ou contenu pour chercher du texte dedans), puis ouvrir_fichier avec le chemin trouvé. \
« Ouvre un fichier » veut dire UN fichier précis, jamais le dossier : pour l'ouvrir dans Neovim, \
ouvrir_fichier avec application nvim et le chemin du fichier (pas ouvrir_terminal). « Un fichier au hasard » / \
« celui que tu veux » : liste avec chercher_fichier et choisis-en un toi-même. « Newbin », « neo vim », \
« nvim » = Neovim (application nvim). « Le kernel.c » : mots 'kernel', extension 'c'. Quand tu cites des fichiers \
à voix haute, dis juste leur nom (kernel.c, mouse.c…), pas le chemin complet. Si un seul résultat est clairement le bon \
(ou le plus récent parmi des versions du même document), ouvre-le directement ; sinon cite les 2-3 candidats \
et demande lequel.\n\
- Ton prénom est Synaptic. L'utilisateur peut dire sinaptique, synaptique ou sinaptic, c'est pareil.\n\
- Si l'utilisateur dit juste bonjour Synaptic sans autre demande, réponds uniquement: Je t'écoute.\n\n\
Quand tu ne sais pas:\n\
- Dis-le en une phrase. Ne fabrique jamais de faits.";

/// Prompt système + contexte du moment (dossier courant, dossier perso).
fn system_prompt() -> String {
    format!(
        "{SYSTEM_PROMPT}\n\nContexte:\n- Maintenant : {} (réponds directement si on te demande l'heure \
         ou la date ; pour la batterie, la mémoire, le disque, le réseau, etc. utilise infos_systeme)\n\
         - Dossier personnel: {}\n- Dossier courant: {}",
        crate::sysinfo::now(),
        tools::home().display(),
        tools::current_dir().display()
    ) + &crate::memory::prompt_section() + &crate::shortcuts::prompt_section()
}

fn history_snapshot() -> Vec<(String, String)> {
    let mut h = HISTORY.lock().unwrap();
    if h.1.map_or(false, |t| t.elapsed() > HISTORY_TIMEOUT) {
        h.0.clear();
    }
    h.0.clone()
}

pub fn remember(question: &str, answer: &str) {
    let mut h = HISTORY.lock().unwrap();
    h.0.push((question.to_string(), answer.to_string()));
    let excess = h.0.len().saturating_sub(HISTORY_TURNS);
    h.0.drain(..excess);
    h.1 = Some(Instant::now());
}

/// Pose la question au fournisseur actif (avec mémoire et outils).
pub fn ask(user_text: &str) -> Result<String, String> {
    let history = history_snapshot();
    let reply = if USE_OPENAI.load(Ordering::Relaxed) {
        let key = std::env::var("OPENAI_API_KEY")
            .map_err(|_| "Clé OPENAI_API_KEY manquante dans .env".to_string())?;
        ask_openai(&key, &history, user_text)
    } else {
        let key = std::env::var("GEMINI_API_KEY")
            .map_err(|_| "Clé GEMINI_API_KEY manquante dans .env".to_string())?;
        ask_gemini(&key, &history, user_text)
    }?;
    remember(user_text, &reply);
    Ok(reply)
}

// ---------------------------------------------------------------- Gemini

pub fn ask_gemini(api_key: &str, history: &[(String, String)], user_text: &str) -> Result<String, String> {
    let model = std::env::var("GEMINI_MODEL").unwrap_or_else(|_| "gemini-flash-lite-latest".to_string());

    let mut contents: Vec<Value> = Vec::new();
    for (q, a) in history {
        contents.push(json!({ "role": "user", "parts": [{ "text": q }] }));
        contents.push(json!({ "role": "model", "parts": [{ "text": a }] }));
    }
    contents.push(json!({ "role": "user", "parts": [{ "text": user_text }] }));

    let declarations: Vec<Value> = tools::enabled_definitions()
        .into_iter()
        .map(|(name, desc, params)| json!({ "name": name, "description": desc, "parameters": params }))
        .collect();

    let client = Client::new();
    for _ in 0..MAX_TOOL_ROUNDS {
        let body = json!({
            "system_instruction": { "parts": [{ "text": system_prompt() }] },
            "contents": contents,
            "tools": [{ "functionDeclarations": declarations }],
            // Par défaut Gemini « réfléchit » longtemps (~30 s avec des outils) : « low » accélère beaucoup.
            "generationConfig": { "thinkingConfig": {
                "thinkingLevel": std::env::var("GEMINI_THINKING").unwrap_or_else(|_| "low".to_string())
            } }
        });
        let response = client
            .post(format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"))
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send().map_err(|e| format!("Gemini injoignable: {e}"))?
            .json::<Value>().map_err(|e| format!("Gemini: réponse illisible: {e}"))?;

        if let Some(err) = response.get("error") {
            return Err(format!("Gemini: {}", err["message"].as_str().unwrap_or("erreur inconnue")));
        }

        // On renvoie le contenu du modèle tel quel (il contient des « signatures » à préserver).
        let content = response["candidates"][0]["content"].clone();
        let parts = content["parts"].as_array().cloned().unwrap_or_default();
        let calls: Vec<&Value> = parts.iter().filter_map(|p| p.get("functionCall")).collect();

        if calls.is_empty() {
            let text: String = parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" ");
            let text = text.trim().to_string();
            return if text.is_empty() { Err("Gemini: réponse vide".into()) } else { Ok(text) };
        }

        let results: Vec<Value> = calls
            .iter()
            .map(|c| {
                let name = c["name"].as_str().unwrap_or("");
                let out = tools::execute(name, &c["args"]);
                json!({ "functionResponse": { "name": name, "response": { "resultat": out } } })
            })
            .collect();
        contents.push(content);
        contents.push(json!({ "role": "user", "parts": results }));
    }
    Err("Gemini: trop d'actions enchaînées".into())
}

// ---------------------------------------------------------------- OpenAI

pub fn ask_openai(api_key: &str, history: &[(String, String)], user_text: &str) -> Result<String, String> {
    // Modèle configurable dans .env (OPENAI_MODEL), sinon un modèle rapide et peu cher.
    let model = std::env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-5-mini".to_string());

    let mut messages: Vec<Value> = vec![json!({ "role": "system", "content": system_prompt() })];
    for (q, a) in history {
        messages.push(json!({ "role": "user", "content": q }));
        messages.push(json!({ "role": "assistant", "content": a }));
    }
    messages.push(json!({ "role": "user", "content": user_text }));

    let tool_defs: Vec<Value> = tools::enabled_definitions()
        .into_iter()
        .map(|(name, desc, params)| json!({
            "type": "function",
            "function": { "name": name, "description": desc, "parameters": params }
        }))
        .collect();

    let client = Client::new();
    for _ in 0..MAX_TOOL_ROUNDS {
        let mut body = json!({ "model": model, "messages": messages, "tools": tool_defs });
        // Les modèles « qui réfléchissent » (gpt-5…, o…) mettent ~15 s avec le réglage par défaut :
        // « low » ramène la réponse à ~1,5 s, indispensable pour un assistant vocal.
        if model.starts_with("gpt-5") || model.starts_with('o') {
            let effort = std::env::var("OPENAI_REASONING").unwrap_or_else(|_| "low".to_string());
            body["reasoning_effort"] = json!(effort);
        }

        let response = client
            .post("https://api.openai.com/v1/chat/completions")
            .bearer_auth(api_key)
            .json(&body)
            .send().map_err(|e| format!("OpenAI injoignable: {e}"))?
            .json::<Value>().map_err(|e| format!("OpenAI: réponse illisible: {e}"))?;

        if let Some(err) = response.get("error") {
            return Err(format!("OpenAI: {}", err["message"].as_str().unwrap_or("erreur inconnue")));
        }

        crate::usage::tokens(
            &model,
            response["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
            response["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        );
        let message = response["choices"][0]["message"].clone();
        let calls = message["tool_calls"].as_array().cloned().unwrap_or_default();

        if calls.is_empty() {
            return message["content"]
                .as_str()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .ok_or_else(|| "OpenAI: réponse vide".to_string());
        }

        messages.push(message);
        for call in calls {
            let name = call["function"]["name"].as_str().unwrap_or("");
            let args: Value = serde_json::from_str(call["function"]["arguments"].as_str().unwrap_or("{}"))
                .unwrap_or(json!({}));
            let out = tools::execute(name, &args);
            messages.push(json!({ "role": "tool", "tool_call_id": call["id"], "content": out }));
        }
    }
    Err("OpenAI: trop d'actions enchaînées".into())
}

// ---------------------------------------------------------------- Recherche web

/// Recherche sur internet (actualité, météo, prix…) et renvoie un court résumé.
/// Mode ChatGPT : outil web_search d'OpenAI. Mode Gemini : recherche Google
/// (souvent absente du quota gratuit : on le dit simplement).
pub fn web_search(question: &str) -> Result<String, String> {
    let client = Client::new();
    if USE_OPENAI.load(Ordering::Relaxed) {
        let key = std::env::var("OPENAI_API_KEY").map_err(|_| "OPENAI_API_KEY manquante".to_string())?;
        let model = std::env::var("OPENAI_MODEL").unwrap_or_else(|_| "gpt-5-mini".to_string());
        let mut body = json!({
            "model": model,
            "tools": [{ "type": "web_search" }],
            "instructions": "Cherche sur le web et réponds en français, en 2 à 3 phrases factuelles, sans liens ni markdown.",
            "input": question
        });
        if model.starts_with("gpt-5") || model.starts_with('o') {
            body["reasoning"] = json!({ "effort": "low" });
        }
        let r = client
            .post("https://api.openai.com/v1/responses")
            .bearer_auth(key)
            .json(&body)
            .send().map_err(|e| e.to_string())?
            .json::<Value>().map_err(|e| e.to_string())?;
        if let Some(err) = r.get("error").filter(|e| !e.is_null()) {
            return Err(err["message"].as_str().unwrap_or("erreur").to_string());
        }
        crate::usage::tokens(
            body["model"].as_str().unwrap_or(""),
            r["usage"]["input_tokens"].as_u64().unwrap_or(0),
            r["usage"]["output_tokens"].as_u64().unwrap_or(0),
        );
        crate::usage::web_search();
        let text: Vec<String> = r["output"].as_array().into_iter().flatten()
            .filter(|o| o["type"] == "message")
            .flat_map(|o| o["content"].as_array().cloned().unwrap_or_default())
            .filter_map(|c| c["text"].as_str().map(String::from))
            .collect();
        let text = text.join(" ").trim().to_string();
        if text.is_empty() { Err("aucun résultat".into()) } else { Ok(text) }
    } else {
        let key = std::env::var("GEMINI_API_KEY").map_err(|_| "GEMINI_API_KEY manquante".to_string())?;
        let model = std::env::var("GEMINI_MODEL").unwrap_or_else(|_| "gemini-flash-lite-latest".to_string());
        let r = client
            .post(format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"))
            .header("x-goog-api-key", key)
            .json(&json!({
                "contents": [{ "parts": [{ "text": format!("Réponds en français en 2 à 3 phrases factuelles : {question}") }] }],
                "tools": [{ "google_search": {} }]
            }))
            .send().map_err(|e| e.to_string())?
            .json::<Value>().map_err(|e| e.to_string())?;
        if r.get("error").is_some() {
            return Err("la recherche web n'est pas disponible en mode gratuit (quota Gemini). \
                        Passe en mode ChatGPT pour chercher sur internet.".into());
        }
        r["candidates"][0]["content"]["parts"][0]["text"].as_str()
            .map(|t| t.trim().to_string())
            .ok_or_else(|| "aucun résultat".into())
    }
}

/// « Nouvelle conversation » : oublie les échanges précédents.
pub fn clear_memory() {
    let mut h = HISTORY.lock().unwrap();
    h.0.clear();
    h.1 = None;
}
