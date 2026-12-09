pub mod audio;
pub mod browser;
pub mod chime;
pub mod deezer;
pub mod echo;
pub mod desktop;
pub mod files;
pub mod games;
pub mod konsole;
pub mod guard;
pub mod input;
pub mod llm;
pub mod local;
pub mod media;
pub mod memory;
pub mod reminders;
pub mod routines;
pub mod screen;
pub mod settings;
pub mod shortcuts;
pub mod status;
pub mod sysinfo;
pub mod visible;
pub mod system;
pub mod tools;
pub mod tts;
pub mod update;
pub mod usage;
pub mod wake;
pub mod windows;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

/// Case « Couper le micro » du menu de la barre système (synchronisée avec l'interface).
static TRAY_MUTE: OnceLock<CheckMenuItem<Wry>> = OnceLock::new();

// ---------------------------------------------------------------- commandes de l'interface

/// Tout l'état utile à l'interface, en un appel (au chargement).
#[tauri::command]
fn get_state() -> serde_json::Value {
    serde_json::json!({
        "status": status::current(),
        "history": status::history(),
        "settings": settings::get(),
        "keys": settings::keys_status(),
        "usage": usage::summary(),
        "wake_model": wake::state_name(),
        "autostart": system::autostart_enabled(),
        "muted": audio::MUTED.load(Ordering::Relaxed),
        "version": env!("CARGO_PKG_VERSION"),
        "routines": routines::all(),
        "shortcuts": shortcuts::all(),
        "memory": memory::all(),
    })
}

#[tauri::command]
fn save_settings(new: settings::Settings) -> Result<settings::Settings, String> {
    let s = settings::save(new)?;
    if s.local_wake_word && !wake::ready() {
        wake::prepare();
    }
    Ok(s)
}

#[tauri::command]
fn set_key(name: String, value: String) -> Result<serde_json::Value, String> {
    settings::set_key(&name, &value)?;
    Ok(serde_json::json!({ "keys": settings::keys_status(), "settings": settings::get() }))
}

#[tauri::command]
fn forget_memory(index: usize) -> Result<Vec<String>, String> {
    memory::forget_index(index)
}

#[tauri::command]
fn save_shortcuts(list: Vec<shortcuts::Shortcut>) -> Result<Vec<shortcuts::Shortcut>, String> {
    shortcuts::save(list)
}

#[tauri::command]
fn save_routines(list: Vec<routines::Routine>) -> Result<Vec<routines::Routine>, String> {
    routines::save(list)
}

#[tauri::command]
fn set_muted(muted: bool) {
    audio::set_muted(muted);
    if let Some(item) = TRAY_MUTE.get() {
        item.set_checked(muted).ok();
    }
}

#[tauri::command]
fn listen_now() {
    audio::listen_now();
}

#[tauri::command]
fn stop_speaking() {
    tts::stop();
}

#[tauri::command]
fn submit_text(text: String) -> Result<(), String> {
    audio::submit_text(text)
}

#[tauri::command]
fn preview_voice(voice: String) -> Result<(), String> {
    if std::env::var("OPENAI_API_KEY").is_err() {
        return Err("Ajoute ta clé OpenAI pour écouter les voix.".into());
    }
    std::thread::spawn(move || {
        if let Err(e) = tts::preview(&voice) {
            status::push("error", &format!("Aperçu de la voix impossible : {e}"), None, false);
        }
    });
    Ok(())
}

#[tauri::command]
fn new_conversation() {
    llm::clear_memory();
    status::clear_history();
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<bool, String> {
    system::set_autostart(enabled)?;
    Ok(system::autostart_enabled())
}

#[tauri::command]
fn download_wake_model() {
    wake::prepare();
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    update::check(&app).await
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    update::install(app).await
}

/// Ouvre une page d'aide dans le navigateur (liste fermée de sites).
#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    const ALLOWED: &[&str] = &[
        "https://platform.openai.com/", "https://console.groq.com/", "https://aistudio.google.com/",
        "https://github.com/nathanWorkout/",
    ];
    if !ALLOWED.iter().any(|a| url.starts_with(a)) {
        return Err("adresse non autorisée".into());
    }
    std::process::Command::new("xdg-open").arg(&url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- fenêtre et barre système

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        w.unminimize().ok();
        w.show().ok();
        w.set_focus().ok();
    }
    status::emit("window_visible", true);
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Afficher Synaptic", true, None::<&str>)?;
    let listen = MenuItem::with_id(app, "listen", "Écouter maintenant", true, None::<&str>)?;
    let mute = CheckMenuItem::with_id(app, "mute", "Couper le micro", true, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quitter Synaptic", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &listen, &mute, &sep, &quit])?;
    TRAY_MUTE.set(mute).ok();

    TrayIconBuilder::with_id("synaptic")
        .icon(app.default_window_icon().cloned().ok_or(tauri::Error::InvalidIcon(
            std::io::Error::new(std::io::ErrorKind::NotFound, "icône manquante"),
        ))?)
        .tooltip("Synaptic")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_window(app),
            "listen" => audio::listen_now(),
            "mute" => {
                let muted = !audio::MUTED.load(Ordering::Relaxed);
                audio::set_muted(muted);
                if let Some(item) = TRAY_MUTE.get() {
                    item.set_checked(muted).ok();
                }
                status::emit("muted", muted);
            }
            "quit" => {
                tts::stop();
                echo::shutdown();
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, .. } = event {
                show_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Sous Linux, WebKitGTK désactive le micro par défaut : sans ça, `getUserMedia`
/// échoue dans l'UI et la vague animée (line.js) ne réagit pas à la voix.
#[cfg(target_os = "linux")]
fn enable_webview_microphone(app: &tauri::App) {
    use webkit2gtk::glib::prelude::Cast;
    use webkit2gtk::{PermissionRequestExt, SettingsExt, UserMediaPermissionRequest, WebViewExt};

    let Some(window) = app.get_webview_window("main") else { return };
    window
        .with_webview(|webview| {
            let view = webview.inner();
            if let Some(settings) = WebViewExt::settings(&view) {
                settings.set_enable_media_stream(true);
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

// ---------------------------------------------------------------- démarrage

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    system::load_env();
    settings::load();
    let running = Arc::new(AtomicBool::new(true));

    tauri::Builder::default()
        // Une seule instance : `Synaptic --ecouter` (raccourci clavier) parle à celle qui tourne déjà.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(i) = argv.iter().position(|a| a == "--dire") {
                // `Synaptic --dire "ouvre Firefox"` : comme si tu l'avais dit à voix haute.
                let text = argv[i + 1..].join(" ");
                if let Err(e) = audio::submit_text(text) {
                    status::push("error", &e, None, false);
                }
            } else if argv.iter().any(|a| a == "--ecouter") {
                audio::listen_now();
            } else {
                show_window(app);
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_state, save_settings, set_key, set_muted, listen_now, stop_speaking, submit_text,
            preview_voice, new_conversation, set_autostart, download_wake_model, open_external,
            check_update, install_update, save_routines, forget_memory, save_shortcuts
        ])
        .setup({
            let running = running.clone();
            move |app| {
                if cfg!(debug_assertions) {
                    app.handle().plugin(
                        tauri_plugin_log::Builder::default().level(log::LevelFilter::Info).build(),
                    )?;
                }
                echo::setup(); // avant d'ouvrir le micro
                reminders::start();
                status::init(app.handle().clone());
                #[cfg(target_os = "linux")]
                enable_webview_microphone(app);

                if let Err(e) = build_tray(app) {
                    eprintln!("[Barre système] indisponible : {e}");
                }

                // Lancé au démarrage de session (--minimized) : caché dans la barre système, déjà à l'écoute.
                if std::env::args().any(|a| a == "--minimized") {
                    if let Some(w) = app.get_webview_window("main") {
                        w.hide().ok();
                    }
                }

                // Les applis du bureau exposent leur interface (boutons, champs…) à Synaptic.
                desktop::enable_accessibility();

                if settings::get().permissions.firefox {
                    match browser::install_firefox_launcher() {
                        Ok(true) => println!("[Firefox] raccourci pilotable installé : relance Firefox pour l'activer"),
                        Ok(false) => {}
                        Err(e) => eprintln!("[Firefox] raccourci non installé : {e}"),
                    }
                }

                if settings::get().local_wake_word {
                    wake::prepare();
                }

                std::thread::spawn(move || audio::record_and_transcribe(running));
                update::check_in_background(app.handle().clone());

                if std::env::args().any(|a| a == "--ecouter") {
                    audio::listen_now();
                }
                Ok(())
            }
        })
        .on_window_event({
            let running = running.clone();
            move |window, event| match event {
                // Fermer la fenêtre la cache : Synaptic reste à l'écoute dans la barre système.
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    window.hide().ok();
                    status::emit("window_visible", false);
                }
                tauri::WindowEvent::Destroyed => running.store(false, Ordering::Relaxed),
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
    echo::shutdown();
}
