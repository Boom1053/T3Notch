#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use chrono::Utc;
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::{path::PathBuf, time::Duration};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, PhysicalPosition, PhysicalSize, State, WebviewWindow};
use tokio::sync::Mutex;
use uuid::Uuid;

struct Api {
    client: Client,
    session: Mutex<Option<Session>>,
}
#[derive(Clone)]
struct Session {
    endpoint: Url,
    token: String,
}
fn endpoint(port: u16) -> Url {
    Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap()
}
fn runtime_port() -> Option<u16> {
    let p = PathBuf::from(std::env::var_os("USERPROFILE")?)
        .join(".t3")
        .join("userdata")
        .join("server-runtime.json");
    let v: Value = serde_json::from_slice(&std::fs::read(p).ok()?).ok()?;
    v.get("port")
        .or_else(|| v.pointer("/server/port"))?
        .as_u64()?
        .try_into()
        .ok()
}
async fn request(api: &Api, s: &Session, url: Url, body: Option<Value>) -> Result<Value, String> {
    if url.origin() != s.endpoint.origin() {
        return Err("Invalid API origin".into());
    }
    let req = match body {
        Some(b) => api.client.post(url).json(&b),
        None => api.client.get(url),
    };
    let response = req.bearer_auth(&s.token).send().await.map_err(|e| {
        if e.is_timeout() {
            "T3 Code request timed out".into()
        } else {
            "Cannot connect to T3 Code".to_string()
        }
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("T3 Code returned HTTP {status}"));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| "Could not read response".to_string())?;
    if bytes.is_empty() {
        Ok(json!({"ok":true}))
    } else {
        serde_json::from_slice(&bytes).map_err(|_| "Invalid T3 Code response".into())
    }
}
async fn mint() -> Result<String, String> {
    let mut cmd = tokio::process::Command::new("cmd.exe");
    cmd.args(["/d", "/s", "/c", "t3 auth session issue --token-only"]);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000);
    }
    cmd.kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(15), cmd.output())
        .await
        .map_err(|_| "Token command timed out".to_string())?
        .map_err(|_| "T3 CLI unavailable".to_string())?;
    if !output.status.success() {
        return Err("Unable to issue local T3 session; start T3 Code or enter a token".into());
    }
    let token = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty() && !s.starts_with('['))
        .unwrap_or("")
        .to_owned();
    if token.is_empty() || token.chars().any(char::is_whitespace) {
        return Err("T3 CLI did not return a token".into());
    }
    Ok(token)
}
#[tauri::command]
async fn connect(api: State<'_, Api>, token: Option<String>) -> Result<Value, String> {
    let mut ports = vec![3773];
    if let Some(p) = runtime_port() {
        if p != 3773 {
            ports.push(p);
        }
    }
    let mut selected = None;
    for p in ports {
        let e = endpoint(p);
        if let Ok(r) = api
            .client
            .get(e.join(".well-known/t3/environment").unwrap())
            .timeout(Duration::from_secs(2))
            .send()
            .await
        {
            if r.status().is_success() {
                if let Ok(v) = r.json::<Value>().await {
                    if v.get("environmentId").is_some() || v.get("auth").is_some() {
                        selected = Some((e, v));
                        break;
                    }
                }
            }
        }
    }
    let (e, descriptor) = selected.ok_or("Start T3 Code; no local server found")?;
    let t = match token {
        Some(t) if !t.trim().is_empty() => t.trim().to_owned(),
        _ => mint().await?,
    };
    let s = Session {
        endpoint: e,
        token: t,
    };
    let shell = request(
        &api,
        &s,
        s.endpoint.join("api/orchestration/shell").unwrap(),
        None,
    )
    .await?;
    *api.session.lock().await = Some(s);
    Ok(json!({"descriptor":descriptor,"shell":shell}))
}
async fn session(api: &Api) -> Result<Session, String> {
    api.session
        .lock()
        .await
        .clone()
        .ok_or("Not connected".into())
}
#[tauri::command]
async fn shell(api: State<'_, Api>) -> Result<Value, String> {
    let s = session(&api).await?;
    request(
        &api,
        &s,
        s.endpoint.join("api/orchestration/shell").unwrap(),
        None,
    )
    .await
}
#[tauri::command]
async fn detail(api: State<'_, Api>, thread_id: String) -> Result<Value, String> {
    let s = session(&api).await?;
    let mut u = s.endpoint.join("api/orchestration/threads/").unwrap();
    u.path_segments_mut()
        .map_err(|_| "Invalid path")?
        .pop_if_empty()
        .push(&thread_id);
    request(&api, &s, u, None).await
}
#[tauri::command]
async fn dispatch(
    api: State<'_, Api>,
    thread_id: String,
    action: String,
    request_id: Option<String>,
    decision: Option<String>,
    answers: Option<Value>,
    turn_id: Option<String>,
) -> Result<Value, String> {
    let s = session(&api).await?;
    let mut b = json!({"commandId":Uuid::new_v4().to_string(),"threadId":thread_id,"createdAt":Utc::now().to_rfc3339()});
    match action.as_str() {
        "approval" => {
            let d = decision.ok_or("Missing decision")?;
            if !["accept", "acceptForSession", "decline", "cancel"].contains(&d.as_str()) {
                return Err("Invalid decision".into());
            }
            b["type"] = json!("thread.approval.respond");
            b["requestId"] = json!(request_id.ok_or("Missing request ID")?);
            b["decision"] = json!(d);
        }
        "input" => {
            b["type"] = json!("thread.user-input.respond");
            b["requestId"] = json!(request_id.ok_or("Missing request ID")?);
            b["answers"] = answers.filter(Value::is_object).ok_or("Missing answers")?;
        }
        "interrupt" => {
            b["type"] = json!("thread.turn.interrupt");
            if let Some(t) = turn_id {
                b["turnId"] = json!(t);
            }
        }
        _ => return Err("Invalid action".into()),
    }
    let r = request(
        &api,
        &s,
        s.endpoint.join("api/orchestration/dispatch").unwrap(),
        Some(b),
    )
    .await?;
    if r.get("accepted") == Some(&json!(false)) || r.get("ok") == Some(&json!(false)) {
        return Err("T3 Code rejected the action".into());
    }
    Ok(r)
}
#[tauri::command]
fn fit(window: WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    let monitor = window
        .current_monitor()
        .map_err(|e| e.to_string())?
        .or(window.primary_monitor().map_err(|e| e.to_string())?)
        .ok_or("No display")?;
    let scale = monitor.scale_factor();
    let w = (width.clamp(200., 540.) * scale).round() as u32;
    let h = (height.clamp(32., 860.) * scale).round() as u32;
    let w = w.min(monitor.size().width);
    let h = h.min(monitor.size().height);
    window
        .set_size(PhysicalSize::new(w, h))
        .map_err(|e| e.to_string())?;
    window
        .set_position(PhysicalPosition::new(
            monitor.position().x + (monitor.size().width as i32 - w as i32) / 2,
            monitor.position().y,
        ))
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn main() {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .expect("HTTP client");
    tauri::Builder::default()
        .manage(Api {
            client,
            session: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            connect, shell, detail, dispatch, fit
        ])
        .setup(|app| {
            let show = MenuItem::with_id(app, "show", "Show T3Notch", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit T3Notch", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("T3Notch")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                        }
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            if let Some(w) = app.get_webview_window("main") {
                let _ = fit(w.clone(), 436., 32.);
                w.show()?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("T3Notch failed");
}
