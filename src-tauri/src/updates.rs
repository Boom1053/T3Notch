use reqwest::Client;
use semver::Version;
use serde_json::{json, Value};
use std::time::Duration;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;
#[derive(Default)]
pub struct Updates {
    pub update: Option<Update>,
    pub bytes: Option<Vec<u8>>,
}
fn release_tag(value: &Value, prerelease: bool, current: &Version) -> Option<(Version, String)> {
    if value["draft"].as_bool().unwrap_or(true)
        || (!prerelease && value["prerelease"].as_bool().unwrap_or(true))
    {
        return None;
    }
    let tag = value["tag_name"].as_str()?;
    let version = Version::parse(tag.strip_prefix("windows-v")?).ok()?;
    if &version <= current || (!prerelease && !version.pre.is_empty()) {
        return None;
    }
    if !value["assets"]
        .as_array()?
        .iter()
        .any(|a| a["name"] == "latest.json")
    {
        return None;
    }
    Some((version, tag.to_owned()))
}
#[tauri::command]
pub async fn check_updates(
    app: AppHandle,
    state: State<'_, Mutex<Updates>>,
    prerelease: bool,
) -> Result<Value, String> {
    let mut s = state.lock().await;
    let current =
        Version::parse(env!("CARGO_PKG_VERSION")).map_err(|_| "Invalid application version")?;
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("T3Notch-Windows")
        .build()
        .map_err(|_| "Update client unavailable")?;
    let releases: Value = client
        .get("https://api.github.com/repos/Boom1053/T3Notch/releases?per_page=30")
        .send()
        .await
        .map_err(|_| "Unable to check releases")?
        .error_for_status()
        .map_err(|_| "GitHub update feed unavailable")?
        .json()
        .await
        .map_err(|_| "Invalid release feed")?;
    let newest = releases
        .as_array()
        .ok_or("Invalid release feed")?
        .iter()
        .filter_map(|r| release_tag(r, prerelease, &current))
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((version, tag)) = newest else {
        s.update = None;
        s.bytes = None;
        return Ok(json!({"status":"up-to-date","current":current.to_string()}));
    };
    let endpoint =
        format!("https://github.com/Boom1053/T3Notch/releases/download/{tag}/latest.json")
            .parse()
            .map_err(|_| "Invalid update URL")?;
    let expected = version.clone();
    let update = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|_| "Invalid update endpoint")?
        .version_comparator(move |old, remote| remote.version == expected && remote.version > old)
        .build()
        .map_err(|_| "Updater unavailable")?
        .check()
        .await
        .map_err(|_| "Unable to validate release manifest")?
        .ok_or("Release manifest version does not match tag")?;
    if s.update.as_ref().map(|u| u.version.as_str()) != Some(update.version.as_str()) {
        s.bytes = None;
    }
    let data = json!({"status":if s.bytes.is_some(){"ready"}else{"available"},"current":current.to_string(),"version":update.version,"notes":update.body});
    s.update = Some(update);
    Ok(data)
}
#[tauri::command]
pub async fn download_update(state: State<'_, Mutex<Updates>>) -> Result<Value, String> {
    let mut s = state.lock().await;
    if s.bytes.is_none() {
        let u = s.update.as_ref().ok_or("Check for an update first")?;
        let bytes = u
            .download(|_, _| {}, || {})
            .await
            .map_err(|_| "Download or signature verification failed")?;
        s.bytes = Some(bytes);
    }
    Ok(json!({"status":"ready","version":s.update.as_ref().map(|u|&u.version)}))
}
#[tauri::command]
pub async fn install_update(state: State<'_, Mutex<Updates>>) -> Result<(), String> {
    let s = state.lock().await;
    let u = s.update.as_ref().ok_or("No update selected")?;
    let b = s.bytes.as_ref().ok_or("Download the update first")?;
    u.install(b)
        .map_err(|_| "Update installation failed".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_inherited_tags() {
        let r = json!({"draft":false,"prerelease":false,"tag_name":"v9.0.0","assets":[{"name":"latest.json"}]});
        assert!(release_tag(&r, true, &Version::parse("0.2.0").unwrap()).is_none());
    }
    #[test]
    fn windows_release_channel() {
        let r = json!({"draft":false,"prerelease":true,"tag_name":"windows-v1.0.0-beta.1","assets":[{"name":"latest.json"}]});
        let v = Version::parse("0.2.0").unwrap();
        assert!(release_tag(&r, false, &v).is_none());
        assert!(release_tag(&r, true, &v).is_some());
    }
}
