//! Mises à jour automatiques : Synaptic regarde la dernière version publiée sur GitHub
//! (fichier latest.json signé), la propose dans l'interface et l'installe d'un clic.

use crate::status;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

/// Vérifie s'il existe une version plus récente. Renvoie {version, notes} ou null.
pub async fn check(app: &AppHandle) -> Result<Option<serde_json::Value>, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(Some(u)) => {
            let info = serde_json::json!({ "version": u.version, "notes": u.body.clone().unwrap_or_default() });
            status::emit("update", info.clone());
            Ok(Some(info))
        }
        Ok(None) => Ok(None),
        Err(e) => Err(format!("impossible de vérifier les mises à jour : {e}")),
    }
}

/// Télécharge, vérifie la signature, installe puis relance Synaptic.
pub async fn install(app: AppHandle) -> Result<(), String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Err("Synaptic est déjà à jour.".into());
    };
    let mut received: usize = 0;
    update
        .download_and_install(
            |chunk, total| {
                received += chunk;
                let pct = total.map(|t| (received as f64 / t as f64 * 100.0).round() as u32);
                status::emit("update_progress", serde_json::json!({ "received": received, "total": total, "percent": pct }));
            },
            || status::emit("update_progress", serde_json::json!({ "percent": 100, "done": true })),
        )
        .await
        .map_err(|e| format!("installation impossible : {e}"))?;
    crate::tts::stop();
    app.restart();
}

/// Vérification discrète quelques secondes après le lancement (version installée seulement).
pub fn check_in_background(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        if let Err(e) = check(&app).await {
            eprintln!("[Mise à jour] {e}");
        }
    });
}
