// clé API, hotkeys, paramètres
use std::env;
pub struct Config {
    pub gemini_api_key: String,
    pub hotkey: String
}

impl Config {
    pub fn load() -> Self {
        dotenvy::dotenv().ok();
        let gemini_api_key = env::var("GEMINI_API_KEY")
            .expect("GEMINI_API_KEY manquante dans .env");

        Config {
            gemini_api_key,
            hotkey: String::from("alt+space"),
        }
    }
}