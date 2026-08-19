// appel API Gemini + parsing JSON 
use reqwest::blocking::Client;
use serde_json::{json, Value};

pub fn ask_gemini(api_key: &str, user_text: &str) -> Option<String> {
    let client = Client::new();

    let body = json!({
        "system_instruction": {
            "parts": [{ "text": "Tu es un assistant vocal intégré à une application. Réponds de manière courte, naturelle et conversationnelle en français. Pas de formules de politesse de fin, pas de 'bonne journée', réponds directement à ce qu'on te dit." }]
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

    let text = response["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()?
        .trim()
        .to_string();

    Some(text)
}