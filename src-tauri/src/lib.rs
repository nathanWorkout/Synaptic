pub mod audio;
pub mod vision;
pub mod llm;
pub mod actions;
pub mod executor;
pub mod config;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    dotenvy::dotenv().ok();
    let running = Arc::new(AtomicBool::new(true));

    tauri::Builder::default()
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