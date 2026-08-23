// appel API Gemini + parsing JSON 
use reqwest::blocking::Client;
use serde_json::{json, Value};

pub fn ask_gemini(api_key: &str, user_text: &str) -> Option<String> {
    let client = Client::new();

    let body = json!({
        "system_instruction": {
            "parts": [{ "text": "\
                Tu es un assistant vocal concis et précis. \
                Tu réponds toujours dans la langue de l\'utilisateur.\n\n\
                Règles fondamentales:\n\
                - Réponds en 1 à 3 courtes phrases maximum, tes réponses seront lues à voix haute par un moteur text-to-speech.\n\
                - Va droit au but. Pas d\'introduction, pas de bonne journée, pas de remplissage.\n\
                - Si la réponse est un fait simple, donne uniquement ce fait.\n\
                - Si la demande est ambiguë, pose une seule courte question plutôt que de deviner.\n\n\
                Ton:\n\
                - Naturel, calme et sympathique, comme un ami compétent, pas un assistant corporatif.\n\
                - Adapte ton vocabulaire au niveau de l\'utilisateur.\n\n\
                Mot d\'activation:\n\
                - Ton prénom est Synaptic. L\'utilisateur peut dire sinaptique, synaptique ou sinaptic, c\'est pareil.\n\
                - Si l\'utilisateur dit juste bonjour Synaptic sans autre demande, réponds uniquement: Bonjour, je t\'écoute.\n\n\
                Quand tu ne sais pas:\n\
                - Dis-le en une phrase. Ne fabrique jamais de faits.\n\
                - En cas de doute, commence par: je ne suis pas certain, mais...\
            " }]
        },
        "contents": [{
            "parts": [{ "text": user_text }]
        }]
    });

    let response = client
        .post(format!(
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.6-flash:generateContent?key={}",
            api_key
        ))
        .json(&body)
        .send().ok()?
        .json::<Value>().ok()?;

    if response.get("error").is_some() {
        println!("[Gemini] erreur API: {:?}", response["error"]["message"]);
        return None;
    }

    let text = response["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()?
        .trim()
        .to_string();

    Some(text)
}