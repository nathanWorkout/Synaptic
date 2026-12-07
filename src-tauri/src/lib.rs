pub mod audio;
pub mod vision;
pub mod llm;
pub mod actions;
pub mod executor;
pub mod config;
pub mod tts;
pub mod tools;
pub mod input;
pub mod windows;
pub mod browser;
pub mod desktop;
pub mod system;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[tauri::command]
fn speak(text: String) {
    std::thread::spawn(move || tts::speak(&text));
}

/// Change le « cerveau » : "openai" ou "gemini". Renvoie le mode actif.
#[tauri::command]
fn set_provider(provider: String) -> Result<String, String> {
    let use_openai = match provider.as_str() {
        "openai" => {
            if std::env::var("OPENAI_API_KEY").is_err() {
                return Err("Ajoute OPENAI_API_KEY dans le fichier .env puis relance l'app.".into());
            }
            true
        }
        "gemini" => false,
        other => return Err(format!("fournisseur inconnu: {other}")),
    };
    llm::USE_OPENAI.store(use_openai, Ordering::Relaxed);
    println!("[Mode] {}", llm::provider_name());
    Ok(get_provider())
}

#[tauri::command]
fn get_autostart() -> bool {
    system::autostart_enabled()
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<bool, String> {
    system::set_autostart(enabled)?;
    Ok(system::autostart_enabled())
}

#[tauri::command]
fn get_provider() -> String {
    if llm::USE_OPENAI.load(Ordering::Relaxed) { "openai".into() } else { "gemini".into() }
}

/// Sous Linux, WebKitGTK désactive le micro par défaut : sans ça, `getUserMedia`
/// échoue dans l'UI et la boule animée (line.js) ne s'affiche jamais.
#[cfg(target_os = "linux")]
fn enable_webview_microphone(app: &tauri::App) {
    use tauri::Manager;
    use webkit2gtk::glib::prelude::Cast;
    use webkit2gtk::{PermissionRequestExt, SettingsExt, UserMediaPermissionRequest, WebViewExt};

    let Some(window) = app.get_webview_window("main") else { return };
    window
        .with_webview(|webview| {
            let view = webview.inner();
            if let Some(settings) = WebViewExt::settings(&view) {
                settings.set_enable_media_stream(true);
                // Laisse l'audio de la page démarrer sans clic (plus besoin du bouton « Démarrer »).
                settings.set_media_playback_requires_user_gesture(false);
            }
            // N'accepte automatiquement que les demandes d'accès micro/caméra.
            view.connect_permission_request(|_, request| {
                if request.downcast_ref::<UserMediaPermissionRequest>().is_some() {
                    request.allow();
                    true
                } else {
                    false
                }
            });
        })
        .ok();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    system::load_env();
    let running = Arc::new(AtomicBool::new(true));

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![speak, set_provider, get_provider, get_autostart, set_autostart])
        .setup({
            let running = running.clone();
            move |app| {
                if cfg!(debug_assertions) {
                    app.handle().plugin(
                        tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                    )?;
                }

                #[cfg(target_os = "linux")]
                enable_webview_microphone(app);

                // Lancé au démarrage de session (--minimized) : fenêtre réduite, mais déjà à l'écoute.
                if std::env::args().any(|a| a == "--minimized") {
                    use tauri::Manager;
                    if let Some(w) = app.get_webview_window("main") {
                        w.minimize().ok();
                    }
                }

                // Les applis du bureau exposent leur interface (boutons, champs…) à Synaptic.
                desktop::enable_accessibility();

                // Raccourci Firefox « pilotable » (une seule fois).
                match browser::install_firefox_launcher() {
                    Ok(true) => println!("[Firefox] raccourci pilotable installé : relance Firefox pour l'activer"),
                    Ok(false) => {}
                    Err(e) => eprintln!("[Firefox] raccourci non installé : {e}"),
                }

                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    audio::record_and_transcribe(running, handle);
                });

                Ok(())
            }
        })
        .on_window_event({
            let running = running.clone();
            move |_window, event| {
                if let tauri::WindowEvent::Destroyed = event {
                    running.store(false, Ordering::Relaxed);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}