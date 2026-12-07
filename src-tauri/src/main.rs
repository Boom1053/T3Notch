#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod merges;
mod remote;
mod rpc;
mod updates;
mod window;
use chrono::Utc;
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::{path::PathBuf, time::Duration};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Emitter;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tokio::sync::Mutex;
use uuid::Uuid;

struct Api {
    client: Client,
    session: Mutex<Option<Session>>,
    remotes: Mutex<Result<BTreeMap<String, remote::Remote>, String>>,
    relay_session: Mutex<Option<remote::connect_session::ConnectSession>>,
    oauth_pending: Mutex<Option<remote::oauth::Pending>>,
    poll_health: Mutex<BTreeMap<String, PollHealth>>,
    renewal_lock: Mutex<()>,
}
#[derive(Clone)]
struct PollHealth {
    failures: u32,
    retry: std::time::Instant,
    error: String,
}
fn retry_delay(failures: u32) -> Duration {
    Duration::from_secs((1u64 << failures.min(5)).min(30))
}
#[derive(Clone)]
struct Session {
    endpoint: Url,
    token: String,
    remote: Option<remote::Remote>,
    descriptor: Value,
}
#[cfg(test)]
#[test]
fn remote_poll_backoff_is_bounded() {
    assert_eq!(retry_delay(1), Duration::from_secs(2));
    assert_eq!(retry_delay(3), Duration::from_secs(8));
    assert_eq!(retry_delay(u32::MAX), Duration::from_secs(30));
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
    let method = if body.is_some() { "POST" } else { "GET" };
    let req = match body {
        Some(b) => api.client.post(url.clone()).json(&b),
        None => api.client.get(url.clone()),
    };
    let req = req.header("Accept", "application/json");
    let req = if url.path().starts_with("/api/orchestration/") {
        req.header("x-t3-orchestration-protocol", "2")
    } else {
        req
    };
    let req = if let Some(r) = &s.remote {
        r.authorize(method, &url, req)?
    } else {
        req.bearer_auth(&s.token)
    };
    let response = req.send().await.map_err(|e| {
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
    let mut ports = Vec::new();
    if let Some(p) = runtime_port() {
        if p != 0 {
            ports.push(p);
        }
    }
    if !ports.contains(&3773) {
        ports.push(3773);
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
    let environment_id = descriptor["environmentId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Missing local environment identity")?;
    let manual = token
        .filter(|t| !t.trim().is_empty())
        .map(|t| t.trim().to_owned());
    let automatic = manual.is_none();
    let mut warning = None;
    let cached = if automatic {
        match remote::load_local_token(environment_id) {
            Ok(t) => t,
            Err(e) => {
                warning = Some(e);
                None
            }
        }
    } else {
        None
    };
    let reused = cached.is_some();
    let mut s = Session {
        endpoint: e,
        token: match manual.or(cached) {
            Some(t) => t,
            None => mint().await?,
        },
        remote: None,
        descriptor: descriptor.clone(),
    };
    let url = s.endpoint.join("api/orchestration/shell").unwrap();
    let shell = match request(&api, &s, url.clone(), None).await {
        Err(e)
            if automatic
                && reused
                && (e.starts_with("T3 Code returned HTTP 401")
                    || e.starts_with("T3 Code returned HTTP 403")) =>
        {
            s.token = mint().await?;
            request(&api, &s, url, None).await?
        }
        other => other?,
    };
    if let Err(e) = remote::save_local_token(environment_id, &s.token) {
        warning = Some(e);
    }
    *api.session.lock().await = Some(s);
    Ok(json!({"descriptor":descriptor,"shell":shell,"credentialWarning":warning}))
}
async fn session(api: &Api, machine_id: Option<&str>) -> Result<Session, String> {
    if let Some(id) = machine_id.filter(|x| *x != "local") {
        let guard = api.remotes.lock().await;
        let r = guard
            .as_ref()
            .map_err(Clone::clone)?
            .get(id)
            .filter(|r| r.enabled)
            .ok_or("Machine unavailable")?
            .clone();
        return remote_session(r);
    }
    api.session
        .lock()
        .await
        .clone()
        .ok_or("Not connected".into())
}
fn remote_session(r: remote::Remote) -> Result<Session, String> {
    let endpoint = Url::parse(&r.endpoint).map_err(|_| "Invalid remote endpoint")?;
    Ok(Session {
        endpoint,
        token: String::new(),
        descriptor: json!({"environmentId":r.id,"label":r.label}),
        remote: Some(r),
    })
}
#[tauri::command]
async fn machines(api: State<'_, Api>) -> Result<Value, String> {
    let g = api.remotes.lock().await;
    Ok(json!(g
        .as_ref()
        .map_err(Clone::clone)?
        .iter()
        .map(|(path, r)| {
            let mut v = r.public();
            v["environmentId"] = json!(r.id);
            v["id"] = json!(path);
            v["source"] = json!(if path.starts_with("relay:") {
                "relay"
            } else {
                "direct"
            });
            v
        })
        .collect::<Vec<_>>()))
}
#[tauri::command]
async fn pair_machine(
    api: State<'_, Api>,
    link: String,
    code: Option<String>,
    insecure: bool,
) -> Result<Value, String> {
    let mut r = remote::pair(&api.client, &link, code.as_deref(), insecure).await?;
    let mut g = api.remotes.lock().await;
    let mut next = g.as_ref().map_err(Clone::clone)?.clone();
    if let Some(previous) = next.get(&r.id) {
        r.enabled = previous.enabled;
    }
    let result = r.public();
    next.insert(r.id.clone(), r);
    remote::save(&next)?;
    *g = Ok(next);
    Ok(result)
}
#[tauri::command]
async fn relay_status(api: State<'_, Api>) -> Result<Value, String> {
    let mut session = api.relay_session.lock().await;
    if session.as_ref().is_some_and(|s| s.is_expired()) {
        *session = None;
    }
    let mut warning = None;
    if session.is_none() {
        match remote::oauth::load() {
            Ok(Some(account)) => {
                match remote::connect_session::ConnectSession::begin_oauth(&api.client, account)
                    .await
                {
                    Ok(s) => *session = Some(s),
                    Err(e) => warning = Some(e),
                }
            }
            Ok(None) => {}
            Err(e) => warning = Some(e),
        }
    }
    let mut result=session.as_ref().map(|s| s.public_status()).unwrap_or_else(|| json!({"configured":remote::connect_session::configured(),"active":false,"environments":[]}));
    if let Some(e) = warning {
        result["warning"] = json!(e);
    }
    Ok(result)
}
#[tauri::command]
async fn oauth_begin(api: State<'_, Api>) -> Result<Value, String> {
    let mut pending = api.oauth_pending.lock().await;
    let config = remote::connect_config::ConnectConfig::from_environment()?;
    let flow = remote::oauth::Pending::begin(&api.client, &config).await?;
    let status = flow.public();
    *pending = Some(flow);
    Ok(status)
}
#[tauri::command]
async fn oauth_poll(api: State<'_, Api>) -> Result<Value, String> {
    let mut pending = api.oauth_pending.lock().await;
    let flow = pending.as_mut().ok_or("No sign-in in progress")?;
    let config = remote::connect_config::ConnectConfig::from_environment()?;
    match flow.poll(&api.client, &config).await {
        Ok(remote::oauth::Progress::Waiting) => Ok(flow.public()),
        Ok(remote::oauth::Progress::Granted(account)) => {
            *pending = None;
            let mut current = api.relay_session.lock().await;
            let session =
                remote::connect_session::ConnectSession::begin_oauth(&api.client, account).await?;
            let status = session.public_status();
            *current = Some(session);
            Ok(status)
        }
        Err(e) => {
            *pending = None;
            Err(e)
        }
    }
}
#[tauri::command]
async fn oauth_cancel(api: State<'_, Api>) -> Result<(), String> {
    *api.oauth_pending.lock().await = None;
    Ok(())
}
#[tauri::command]
async fn oauth_open(api: State<'_, Api>) -> Result<(), String> {
    let pending = api.oauth_pending.lock().await;
    let status = pending.as_ref().ok_or("No sign-in in progress")?.public();
    let url = status["verificationUriComplete"]
        .as_str()
        .or_else(|| status["verificationUri"].as_str())
        .ok_or("No authorization URL")?;
    shell_open(url)
}
#[tauri::command]
async fn relay_refresh(api: State<'_, Api>) -> Result<Value, String> {
    let mut session = api.relay_session.lock().await;
    let s = session.as_mut().ok_or("No authorized T3 Connect session")?;
    s.refresh().await?;
    Ok(s.public_status())
}
#[tauri::command]
async fn relay_begin(api: State<'_, Api>, token: String) -> Result<Value, String> {
    let mut current = api.relay_session.lock().await;
    if let Some(session) = current.as_mut() {
        session.authorize_relay(token).await?;
        return Ok(session.public_status());
    }
    let session = remote::connect_session::ConnectSession::begin(&api.client, token).await?;
    let status = session.public_status();
    *current = Some(session);
    Ok(status)
}
#[tauri::command]
async fn relay_pair(api: State<'_, Api>, id: String) -> Result<Value, String> {
    let mut session = api.relay_session.lock().await;
    let mut r = session
        .as_mut()
        .ok_or("No authorized T3 Connect session")?
        .connect(&id)
        .await?;
    let mut g = api.remotes.lock().await;
    let mut next = g.as_ref().map_err(Clone::clone)?.clone();
    let path = format!("relay:{}", r.id);
    if let Some(previous) = next.get(&path) {
        r.enabled = previous.enabled;
    }
    let mut result = r.public();
    result["id"] = json!(path);
    result["source"] = json!("relay");
    next.insert(path, r);
    remote::save(&next)?;
    *g = Ok(next);
    Ok(result)
}
#[tauri::command]
async fn relay_end(api: State<'_, Api>) -> Result<Value, String> {
    *api.oauth_pending.lock().await = None;
    let mut session = api.relay_session.lock().await;
    let mut guard = api.remotes.lock().await;
    let mut next = guard.as_ref().map_err(Clone::clone)?.clone();
    next.retain(|path, _| !path.starts_with("relay:"));
    remote::save(&next)?;
    remote::oauth::clear()?;
    *guard = Ok(next);
    *session = None;
    Ok(json!({"configured":remote::connect_session::configured(),"active":false,"environments":[]}))
}
#[tauri::command]
async fn machine_change(
    api: State<'_, Api>,
    id: String,
    enabled: Option<bool>,
    remove: bool,
) -> Result<(), String> {
    let mut g = api.remotes.lock().await;
    let mut next = g.as_ref().map_err(Clone::clone)?.clone();
    if remove {
        next.remove(&id);
    } else if let Some(r) = next.get_mut(&id) {
        r.enabled = enabled.unwrap_or(r.enabled);
    } else {
        return Err("Machine not found".into());
    }
    remote::save(&next)?;
    *g = Ok(next);
    Ok(())
}
#[tauri::command]
async fn world(api: State<'_, Api>) -> Result<Value, String> {
    let mut sessions: Vec<(String, Session)> = Vec::new();
    if let Some(s) = api.session.lock().await.clone() {
        sessions.push(("local".into(), s));
    }
    let mut vault_error = None;
    match &*api.remotes.lock().await {
        Ok(m) => {
            for (path, r) in m.iter().filter(|(_, r)| r.enabled) {
                if let Ok(s) = remote_session(r.clone()) {
                    sessions.push((path.clone(), s));
                }
            }
            sessions.sort_by_key(|(path, _)| {
                if path == "local" {
                    0
                } else if path.starts_with("relay:") {
                    2
                } else {
                    1
                }
            });
        }
        Err(e) => vault_error = Some(e.clone()),
    }
    let api = &*api;
    {
        let mut health = api.poll_health.lock().await;
        health.retain(|id, _| sessions.iter().any(|(key, _)| key == id));
    }
    let values = futures_util::future::join_all(sessions.iter().map(|(id, s)| async move {
        let remote = id != "local";
        let previous = api.poll_health.lock().await.get(id).cloned();
        if remote {
            if let Some(h) = previous
                .as_ref()
                .filter(|h| h.retry > std::time::Instant::now())
            {
                return json!({"id":id,"descriptor":s.descriptor,"error":h.error,"retrying":true});
            }
        }
        let mut current = s.clone();
        if s.remote.as_ref().is_some_and(|r| r.expires_at <= Utc::now().timestamp() + 300) {
            let _renewal=api.renewal_lock.lock().await;
            if let Ok(latest)=session(api,Some(id)).await {
                current=latest;
                if let Some(old)=current.remote.as_ref().filter(|r|r.expires_at>Utc::now().timestamp()&&r.expires_at<=Utc::now().timestamp()+300) {
                    if let Ok(Ok(mut renewed))=tokio::time::timeout(Duration::from_secs(8),old.renew(&api.client)).await {
                        let mut g=api.remotes.lock().await;
                        if let Ok(mut next)=g.as_ref().cloned() {
                            if let Some(stored)=next.get(id).filter(|r|r.enabled&&r.same_credential(old)) {
                                renewed.enabled=stored.enabled;
                                next.insert(id.clone(),renewed.clone());
                                if remote::save(&next).is_ok() {
                                    *g=Ok(next);
                                    if let Ok(s)=remote_session(renewed){current=s;}
                                } else {
                                    // The server may have rotated the old token already. Keep the
                                    // newly authorized session in memory and surface persistence failure.
                                    *g=Ok(next);
                                    return json!({"id":id,"descriptor":s.descriptor,"error":"Renewed credential could not be saved; retry after fixing the Windows vault"});
                                }
                            }
                        }
                    }
                }
            }
        }
        if id.starts_with("relay:")
            && current.remote
                .as_ref()
                .is_some_and(|r| r.expires_at <= Utc::now().timestamp() + 60)
        {
            let refresh = tokio::time::timeout(Duration::from_secs(8), async {
                let mut auth = api.relay_session.lock().await;
                if auth.is_none() {
                    if let Some(account) = remote::oauth::load()? {
                        *auth = Some(
                            remote::connect_session::ConnectSession::begin_oauth(
                                &api.client,
                                account,
                            )
                            .await?,
                        );
                    }
                }
                let a = auth
                    .as_mut()
                    .ok_or("Sign in to T3 Connect to renew this machine")?;
                let mut renewed = a
                    .connect(
                        &s.descriptor["environmentId"]
                            .as_str()
                            .ok_or("Missing relay identity")?,
                    )
                    .await?;
                let mut g = api.remotes.lock().await;
                let mut next = g.as_ref().map_err(Clone::clone)?.clone();
                let old = next
                    .get(id)
                    .filter(|r| r.enabled && current.remote.as_ref().is_some_and(|c|r.same_credential(c)))
                    .ok_or("Machine changed during renewal")?;
                renewed.enabled = old.enabled;
                next.insert(id.clone(), renewed.clone());
                remote::save(&next)?;
                *g = Ok(next);
                remote_session(renewed)
            })
            .await;
            if let Ok(Ok(renewed)) = refresh {
                current = renewed;
            }
        }
        let result = tokio::time::timeout(
            Duration::from_secs(if remote { 3 } else { 8 }),
            request(
                api,
                &current,
                current.endpoint.join("api/orchestration/shell").unwrap(),
                None,
            ),
        )
        .await
        .unwrap_or_else(|_| Err("T3 Code request timed out".into()));
        match result {
            Ok(shell) => {
                api.poll_health.lock().await.remove(id);
                json!({"id":id,"descriptor":s.descriptor,"shell":shell})
            }
            Err(error) => {
                if remote {
                    let failures = previous.map(|h| h.failures).unwrap_or(0).saturating_add(1);
                    api.poll_health.lock().await.insert(
                        id.clone(),
                        PollHealth {
                            failures,
                            retry: std::time::Instant::now() + retry_delay(failures),
                            error: error.clone(),
                        },
                    );
                }
                json!({"id":id,"descriptor":s.descriptor,"error":error})
            }
        }
    }))
    .await;
    Ok(json!({"machines":values,"vaultError":vault_error}))
}
#[tauri::command]
async fn shell(api: State<'_, Api>) -> Result<Value, String> {
    let s = session(&api, None).await?;
    request(
        &api,
        &s,
        s.endpoint.join("api/orchestration/shell").unwrap(),
        None,
    )
    .await
}
#[tauri::command]
async fn detail(
    api: State<'_, Api>,
    thread_id: String,
    machine_id: Option<String>,
) -> Result<Value, String> {
    let s = session(&api, machine_id.as_deref()).await?;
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
    machine_id: Option<String>,
    protocol_v2: Option<bool>,
) -> Result<Value, String> {
    let s = session(&api, machine_id.as_deref()).await?;
    if protocol_v2.unwrap_or(false) {
        let command = rpc::command(
            &thread_id,
            &Uuid::new_v4().to_string(),
            &action,
            request_id,
            decision,
            answers,
            turn_id,
        )?;
        let mut check_url = s
            .endpoint
            .join("api/orchestration/threads/")
            .map_err(|_| "Invalid thread endpoint")?;
        check_url
            .path_segments_mut()
            .map_err(|_| "Invalid thread path")?
            .pop_if_empty()
            .push(&thread_id);
        let snapshot = request(&api, &s, check_url, None).await?;
        rpc::validate_command(&command, &snapshot["projection"])?;
        let ticket_url = s
            .endpoint
            .join("api/auth/websocket-ticket/rpc")
            .map_err(|_| "Invalid ticket endpoint")?;
        let req = api
            .client
            .post(ticket_url.clone())
            .header("Accept", "application/json");
        let req = if let Some(r) = &s.remote {
            r.authorize("POST", &ticket_url, req)?
        } else {
            req.bearer_auth(&s.token)
        };
        let response = req
            .send()
            .await
            .map_err(|_| "Could not request command ticket")?;
        if !response.status().is_success() {
            return Err(format!("T3 Code ticket HTTP {}", response.status()));
        }
        let data: Value = response
            .json()
            .await
            .map_err(|_| "Invalid command ticket response")?;
        let ticket = data["ticket"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Missing command ticket")?;
        let proof_url = s.endpoint.join("ws").map_err(|_| "Invalid RPC endpoint")?;
        let proof = s
            .remote
            .as_ref()
            .map(|r| r.websocket_proof(&proof_url, ticket))
            .transpose()?;
        let result = rpc::call(
            &s.endpoint,
            ticket,
            proof.as_deref(),
            "orchestration.dispatchCommand",
            command,
        )
        .await?;
        if result["sequence"].as_u64().is_none() {
            return Err("T3 Code did not return a command sequence".into());
        }
        return Ok(result);
    }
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
fn fit(
    window: WebviewWindow,
    width: f64,
    height: f64,
    display: Option<String>,
) -> Result<(), String> {
    let preferred = display.and_then(|name| {
        window
            .available_monitors()
            .ok()?
            .into_iter()
            .find(|m| m.name() == Some(&name))
    });
    let monitor = preferred
        .or(window
            .current_monitor()
            .map_err(|e| e.to_string())?
            .or(window.primary_monitor().map_err(|e| e.to_string())?))
        .ok_or("No display")?;
    let scale = monitor.scale_factor();
    let w = (width.clamp(200., 540.) * scale).round() as u32;
    let h = (height.clamp(32., 860.) * scale).round() as u32;
    let frame_w = ((540. * scale).round() as u32).min(monitor.size().width);
    let frame_h = ((860. * scale).round() as u32).min(monitor.size().height);
    let w = w.min(frame_w);
    let h = h.min(frame_h);
    let size = PhysicalSize::new(frame_w, frame_h);
    let pos = PhysicalPosition::new(
        monitor.position().x + (monitor.size().width as i32 - frame_w as i32) / 2,
        monitor.position().y,
    );
    if window.outer_size().map_err(|e| e.to_string())? != size {
        window.set_size(size).map_err(|e| e.to_string())?;
    }
    if window.outer_position().map_err(|e| e.to_string())? != pos {
        window.set_position(pos).map_err(|e| e.to_string())?;
    }
    window::apply_region(&window, w, h, scale, ((frame_w - w) / 2) as i32)?;
    window
        .set_ignore_cursor_events(height <= 32.)
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[tauri::command]
fn displays(window: WebviewWindow) -> Result<Vec<String>, String> {
    Ok(window
        .available_monitors()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|m| m.name().cloned())
        .collect())
}
#[tauri::command]
async fn open_thread(
    api: State<'_, Api>,
    machine_id: Option<String>,
    thread_id: String,
    desktop: bool,
) -> Result<(), String> {
    let s = session(&api, machine_id.as_deref()).await?;
    let base = if machine_id
        .as_deref()
        .is_some_and(|id| id.starts_with("relay:"))
    {
        Url::parse("https://app.t3.codes/").unwrap()
    } else {
        s.endpoint.clone()
    };
    let mut u = base.join("threads/").map_err(|_| "Invalid thread URL")?;
    u.path_segments_mut()
        .map_err(|_| "Invalid path")?
        .pop_if_empty()
        .push(
            s.descriptor["environmentId"]
                .as_str()
                .ok_or("Missing environment identity")?,
        )
        .push(&thread_id);
    if desktop && s.remote.is_none() {
        let mut cmd = tokio::process::Command::new("tasklist.exe");
        cmd.args(["/FO", "CSV", "/NH"]).creation_flags(0x08000000);
        if let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(2), cmd.output()).await {
            if String::from_utf8_lossy(&out.stdout).lines().any(|line| {
                let name = line.split(',').next().unwrap_or("").trim_matches('"');
                ["T3 Code.exe", "T3 Code (Beta).exe", "T3 Code (Nightly).exe"]
                    .iter()
                    .any(|x| name.eq_ignore_ascii_case(x))
            }) && shell_open("t3code://").is_ok()
            {
                return Ok(());
            }
        }
    }
    shell_open(u.as_str())
}
fn shell_open(url: &str) -> Result<(), String> {
    use std::ffi::c_void;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            op: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }
    let wide: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    let op: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if code > 32 {
        Ok(())
    } else {
        Err("Windows could not open T3 Code".into())
    }
}
#[tauri::command]
fn autostart(enabled: Option<bool>) -> Result<bool, String> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let hk = RegKey::predef(HKEY_CURRENT_USER);
    let (run, _) = hk
        .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        .map_err(|_| "Cannot access startup settings")?;
    if let Some(e) = enabled {
        if e {
            let path = std::env::current_exe().map_err(|_| "Cannot locate application")?;
            run.set_value("T3Notch", &format!("\"{}\"", path.display()))
                .map_err(|_| "Cannot register startup")?;
        } else if let Err(e) = run.delete_value("T3Notch") {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err("Cannot remove startup entry".into());
            }
        }
    }
    Ok(run.get_value::<String, _>("T3Notch").is_ok())
}
fn show_control_window(app: &AppHandle, mode: &str) -> Result<(), String> {
    let (label, file, title, width, height) = match mode {
        "settings" => ("settings", "settings.html", "T3Notch Settings", 510., 720.),
        "walkthrough" => (
            "walkthrough",
            "walkthrough.html",
            "Welcome to T3Notch",
            560.,
            490.,
        ),
        _ => return Err("Unknown control window".into()),
    };
    if let Some(w) = app.get_webview_window(label) {
        w.show().map_err(|e| e.to_string())?;
        return w.set_focus().map_err(|e| e.to_string());
    }
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(file.into()))
        .title(title)
        .inner_size(width, height)
        .min_inner_size(420., 350.)
        .center()
        .resizable(true)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[tauri::command]
async fn open_control(app: AppHandle, mode: String) -> Result<(), String> {
    show_control_window(&app, &mode)
}
#[tauri::command]
fn close_control(window: WebviewWindow) -> Result<(), String> {
    if !matches!(window.label(), "settings" | "walkthrough") {
        return Err("Not a control window".into());
    }
    window.close().map_err(|e| e.to_string())
}
#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
#[tauri::command]
fn open_startup_settings() -> Result<(), String> {
    shell_open("ms-settings:startupapps")
}
#[tauri::command]
fn attention_sound() {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBeep(kind: u32) -> i32;
    }
    unsafe {
        MessageBeep(0x30);
    }
}
fn main() {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .expect("HTTP client");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = show_control_window(&app, "settings");
            });
        }))
        .manage(Mutex::new(merges::Watcher::default()))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Mutex::new(updates::Updates::default()))
        .manage(Api {
            client,
            session: Mutex::new(None),
            remotes: Mutex::new(remote::load()),
            relay_session: Mutex::new(None),
            oauth_pending: Mutex::new(None),
            poll_health: Mutex::new(BTreeMap::new()),
            renewal_lock: Mutex::new(()),
        })
        .invoke_handler(tauri::generate_handler![
            connect,
            shell,
            detail,
            dispatch,
            fit,
            world,
            machines,
            pair_machine,
            relay_status,
            oauth_begin,
            oauth_poll,
            oauth_cancel,
            oauth_open,
            relay_refresh,
            relay_begin,
            relay_pair,
            relay_end,
            machine_change,
            displays,
            open_thread,
            autostart,
            attention_sound,
            open_control,
            close_control,
            app_version,
            open_startup_settings,
            window::cursor_near,
            merges::watch_merges,
            merges::reset_merge_watch,
            updates::check_updates,
            updates::download_update,
            updates::install_update
        ])
        .setup(|app| {
            let show = MenuItem::with_id(app, "show", "Show T3Notch", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit T3Notch", true, None::<&str>)?;
            let settings = MenuItem::with_id(app, "settings", "Settings...", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &settings, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("T3Notch")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "quit" => app.exit(0),
                    "settings" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = show_control_window(&app, "settings");
                        });
                    }
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.emit("show-notch", ());
                        }
                    }
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            if let Some(w) = app.get_webview_window("main") {
                let _ = fit(w.clone(), 436., 32., None);
                w.show()?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "walkthrough" && matches!(event, tauri::WindowEvent::Destroyed) {
                let _ = window
                    .app_handle()
                    .emit_to("main", "walkthrough-closed", ());
            }
        })
        .run(tauri::generate_context!())
        .expect("T3Notch failed");
}
