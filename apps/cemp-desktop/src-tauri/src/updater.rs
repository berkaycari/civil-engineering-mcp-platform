use crate::supervisor::ServerSupervisor;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub available: bool,
    pub offline: bool,
    #[serde(default)]
    pub feed_status: String,
    #[serde(default)]
    pub feed_detail: Option<String>,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProgressEvent {
    pub downloaded: u64,
    pub total: Option<u64>,
}

pub type RawUpdateMetadata = (String, Option<String>, Option<String>);

fn classify_feed_error(reason: &str) -> (&'static str, String) {
    let lower = reason.to_ascii_lowercase();
    if lower.contains("401")
        || lower.contains("403")
        || lower.contains("unauthorized")
        || lower.contains("forbidden")
    {
        (
            "auth_required",
            "Update feed requires repository/release authorization; automatic check is unavailable without credentials. Request the verified installer from the project owner.".to_string(),
        )
    } else if lower.contains("404") || lower.contains("not found") {
        (
            "feed_inaccessible",
            "Update feed endpoint returned Not Found (private or unpublished release asset). Request the verified installer from the project owner.".to_string(),
        )
    } else {
        ("offline", reason.to_string())
    }
}

/// Maps raw updater check output `(version, notes, published_at)` or error into a safe UI result.
///
/// Offline or inaccessible-feed errors never fail the app; they return `available = false, offline = true`
/// with a distinct `feed_status` separating inaccessible/private feeds from `up_to_date`.
pub fn map_check_outcome(
    current: &str,
    outcome: Result<Option<RawUpdateMetadata>, String>,
) -> UpdateCheckResult {
    match outcome {
        Ok(Some((version, notes, published_at))) => UpdateCheckResult {
            available: true,
            offline: false,
            feed_status: "available".to_string(),
            feed_detail: None,
            current_version: current.to_string(),
            latest_version: Some(version),
            notes,
            published_at,
        },
        Ok(None) => UpdateCheckResult {
            available: false,
            offline: false,
            feed_status: "up_to_date".to_string(),
            feed_detail: None,
            current_version: current.to_string(),
            latest_version: None,
            notes: None,
            published_at: None,
        },
        Err(reason) => {
            let (status, detail) = classify_feed_error(&reason);
            UpdateCheckResult {
                available: false,
                offline: true,
                feed_status: status.to_string(),
                feed_detail: Some(detail),
                current_version: current.to_string(),
                latest_version: None,
                notes: None,
                published_at: None,
            }
        }
    }
}

/// Checks for a newer release using `tauri-plugin-updater`.
///
/// Never panics and never returns `Err` to the caller so offline operation always continues.
pub async fn check(app: &AppHandle) -> (UpdateCheckResult, Option<String>) {
    let current = env!("CARGO_PKG_VERSION");
    let updater = match app.updater() {
        Ok(u) => u,
        Err(err) => {
            let reason = err.to_string();
            return (
                map_check_outcome(current, Err(reason.clone())),
                Some(reason),
            );
        }
    };

    match updater.check().await {
        Ok(Some(update)) => {
            let date_str = update.date.map(|d| d.to_string());
            let res = map_check_outcome(
                current,
                Ok(Some((
                    update.version.clone(),
                    update.body.clone(),
                    date_str,
                ))),
            );
            (res, None)
        }
        Ok(None) => (map_check_outcome(current, Ok(None)), None),
        Err(err) => {
            let reason = err.to_string();
            (
                map_check_outcome(current, Err(reason.clone())),
                Some(reason),
            )
        }
    }
}

/// Stops the supervised `cemp-mcp` process first (preventing Windows file locks),
/// downloads and verifies the signed update, emits progress events, and restarts the app.
pub async fn install(app: &AppHandle, supervisor: &ServerSupervisor) -> Result<(), String> {
    supervisor.stop().await?;

    let updater = app
        .updater()
        .map_err(|e| format!("Updater initialization failed: {e}"))?;
    let update = updater
        .check()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?
        .ok_or_else(|| "No update available".to_string())?;

    let app_handle = app.clone();
    let mut downloaded: u64 = 0;

    update
        .download_and_install(
            move |chunk_length, content_length| {
                downloaded = downloaded.saturating_add(chunk_length as u64);
                let _ = app_handle.emit(
                    "cemp://update-progress",
                    UpdateProgressEvent {
                        downloaded,
                        total: content_length,
                    },
                );
            },
            || {},
        )
        .await
        .map_err(|e| format!("Failed to download and install update: {e}"))?;

    app.restart();
}

#[cfg(test)]
mod tests {
    use super::map_check_outcome;

    #[test]
    fn maps_available_update() {
        let res = map_check_outcome(
            "0.1.0",
            Ok(Some((
                "0.2.0".to_string(),
                Some("Bug fixes".to_string()),
                Some("2026-12-01T00:00:00Z".to_string()),
            ))),
        );
        assert!(res.available);
        assert!(!res.offline);
        assert_eq!(res.current_version, "0.1.0");
        assert_eq!(res.latest_version.as_deref(), Some("0.2.0"));
        assert_eq!(res.notes.as_deref(), Some("Bug fixes"));
        assert_eq!(res.published_at.as_deref(), Some("2026-12-01T00:00:00Z"));
    }

    #[test]
    fn maps_up_to_date() {
        let res = map_check_outcome("0.1.0", Ok(None));
        assert!(!res.available);
        assert!(!res.offline);
        assert_eq!(res.latest_version, None);
    }

    #[test]
    fn maps_offline_error_safely() {
        let res = map_check_outcome("0.1.0", Err("dns timeout".to_string()));
        assert!(!res.available);
        assert!(res.offline);
        assert_eq!(res.feed_status, "offline");
        assert_eq!(res.latest_version, None);
    }

    #[test]
    fn maps_inaccessible_private_feed_distinct_from_up_to_date() {
        let res_404 = map_check_outcome(
            "0.4.0",
            Err("HTTP status client error (404 Not Found) for url".to_string()),
        );
        assert!(!res_404.available);
        assert!(res_404.offline);
        assert_eq!(res_404.feed_status, "feed_inaccessible");
        assert!(res_404
            .feed_detail
            .as_deref()
            .unwrap()
            .contains("Not Found"));

        let res_401 = map_check_outcome(
            "0.4.0",
            Err("HTTP 401 Unauthorized accessing private release".to_string()),
        );
        assert!(!res_401.available);
        assert!(res_401.offline);
        assert_eq!(res_401.feed_status, "auth_required");
    }
}
