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
    fn signed_installer_integrity() {
        if std::env::var_os("T3NOTCH_SIGNED_SMOKE").is_none() {
            return;
        }
        use base64::{engine::general_purpose::STANDARD, Engine};
        use minisign_verify::{PublicKey, Signature};
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/bundle/nsis");
        let name = format!("T3Notch_{}_x64-setup.exe", env!("CARGO_PKG_VERSION"));
        let bytes = std::fs::read(root.join(&name)).unwrap();
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(root.join("latest.json")).unwrap()).unwrap();
        assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
        let pk = STANDARD
            .decode(config["plugins"]["updater"]["pubkey"].as_str().unwrap())
            .unwrap();
        let sig = STANDARD
            .decode(
                manifest["platforms"]["windows-x86_64"]["signature"]
                    .as_str()
                    .unwrap(),
            )
            .unwrap();
        let public = PublicKey::decode(std::str::from_utf8(&pk).unwrap()).unwrap();
        let signature = Signature::decode(std::str::from_utf8(&sig).unwrap()).unwrap();
        public
            .verify(&bytes, &signature, true)
            .expect("Installer signature does not match the built-in updater key");
        let mut corrupt = bytes;
        corrupt[0] ^= 1;
        assert!(public.verify(&corrupt, &signature, true).is_err());
    }
    #[test]
    fn signed_updater_download_roundtrip() {
        if std::env::var_os("T3NOTCH_SIGNED_SMOKE").is_none() {
            return;
        }
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let key = config["plugins"]["updater"]["pubkey"]
            .as_str()
            .unwrap()
            .to_owned();
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/bundle/nsis");
        let name = format!("T3Notch_{}_x64-setup.exe", env!("CARGO_PKG_VERSION"));
        let bytes = std::fs::read(root.join(&name)).unwrap();
        let mut manifest: Value =
            serde_json::from_slice(&std::fs::read(root.join("latest.json")).unwrap()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        manifest["platforms"]["windows-x86_64"]["url"] =
            json!(format!("http://{address}/installer.exe"));
        let body = serde_json::to_vec(&manifest).unwrap();
        let expected = bytes.clone();
        let server = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(25);
            let mut downloads = 0;
            while downloads < 2 && std::time::Instant::now() < deadline {
                let (mut stream, _) = match listener.accept() {
                    Ok(v) => v,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    Err(e) => panic!("test listener: {e}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                drop(reader);
                let path = first.split_whitespace().nth(1).unwrap_or("");
                let mut corrupt = Vec::new();
                let (content, kind) = if path == "/latest.json" {
                    (&body, "application/json")
                } else if path == "/installer.exe" {
                    downloads += 1;
                    if downloads == 2 {
                        corrupt.extend_from_slice(&bytes);
                        corrupt[0] ^= 1;
                        (&corrupt, "application/octet-stream")
                    } else {
                        (&bytes, "application/octet-stream")
                    }
                } else {
                    panic!("unexpected update request")
                };
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",content.len()).unwrap();
                stream.write_all(content).unwrap();
            }
            assert_eq!(downloads, 2);
        });
        let mut context = mock_context(noop_assets());
        context.config_mut().plugins.0.insert(
            "updater".into(),
            json!({"pubkey":key,"dangerousInsecureTransportProtocol":true}),
        );
        let app = mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        tauri::async_runtime::block_on(async {
            // HTTP is permitted only in this debug-only isolated test; production
            // update discovery still uses the fixed HTTPS GitHub release feed.
            let update = app
                .updater_builder()
                .endpoints(vec![format!("http://{address}/latest.json")
                    .parse()
                    .unwrap()])
                .unwrap()
                .target("windows-x86_64")
                .version_comparator(|_, remote| {
                    remote.version.to_string() == env!("CARGO_PKG_VERSION")
                })
                .build()
                .unwrap()
                .check()
                .await
                .expect("Updater manifest check failed")
                .expect("No test update found");
            let got = update
                .download(|_, _| {}, || {})
                .await
                .expect("Signed updater download rejected");
            assert_eq!(got, expected);
            assert!(
                update.download(|_, _| {}, || {}).await.is_err(),
                "Tampered updater download was accepted"
            );
        });
        server.join().unwrap();
    }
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
