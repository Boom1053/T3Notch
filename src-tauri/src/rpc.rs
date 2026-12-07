use futures_util::{SinkExt, StreamExt};
use reqwest::Url;
use serde_json::{json, Value};
use std::time::Duration;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
};

pub fn command(
    thread: &str,
    command_id: &str,
    action: &str,
    request_id: Option<String>,
    decision: Option<String>,
    answers: Option<Value>,
    run_id: Option<String>,
) -> Result<Value, String> {
    if thread.is_empty() || command_id.is_empty() {
        return Err("Missing command identity".into());
    }
    let mut value = json!({"commandId":command_id,"threadId":thread});
    match action {
        "approval" => {
            let d = decision
                .filter(|d| {
                    [
                        "accept",
                        "acceptForSession",
                        "acceptAlways",
                        "decline",
                        "cancel",
                    ]
                    .contains(&d.as_str())
                })
                .ok_or("Invalid approval decision")?;
            value["type"] = json!("runtime-request.respond");
            value["requestId"] = json!(request_id
                .filter(|s| !s.is_empty())
                .ok_or("Missing request ID")?);
            value["decision"] = json!(d);
        }
        "input" => {
            value["type"] = json!("runtime-request.respond");
            value["requestId"] = json!(request_id
                .filter(|s| !s.is_empty())
                .ok_or("Missing request ID")?);
            value["answers"] = answers.filter(Value::is_object).ok_or("Missing answers")?;
        }
        "interrupt" => {
            value["type"] = json!("run.interrupt");
            value["runId"] = json!(run_id
                .filter(|s| !s.is_empty())
                .ok_or("Missing active run ID")?);
        }
        _ => return Err("Invalid action".into()),
    }
    Ok(value)
}

pub fn validate_command(command: &Value, projection: &Value) -> Result<(), String> {
    let thread_id = command["threadId"]
        .as_str()
        .ok_or("Missing thread identity")?;
    if projection["thread"]["id"] != thread_id {
        return Err("Thread identity changed".into());
    }
    match command["type"].as_str() {
        Some("run.interrupt") => {
            let run_id = command["runId"].as_str().ok_or("Missing run identity")?;
            let active = projection["runs"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| {
                    r["id"] == run_id
                        && matches!(
                            r["status"].as_str(),
                            Some("preparing" | "starting" | "running" | "waiting")
                        )
                });
            if !active {
                return Err("Run is no longer active".into());
            }
        }
        Some("runtime-request.respond") => {
            let id = command["requestId"].as_str().ok_or("Missing request ID")?;
            let pending = projection["runtimeRequests"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["id"] == id && r["status"] == "pending")
                .ok_or("Request is no longer pending")?;
            if pending["responseCapability"]["type"] != "live" {
                return Err("Respond to this request in T3 Code".into());
            }
            if command.get("decision").is_some()
                && !matches!(
                    pending["kind"].as_str(),
                    Some(
                        "command" | "file-read" | "file-change" | "mcp-elicitation" | "permission"
                    )
                )
            {
                return Err("Request is not an approval".into());
            }
            if command.get("answers").is_some() && pending["kind"] != "user_input" {
                return Err("Request is not a user question".into());
            }
            if let Some(item) = projection["turnItems"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|i| i["requestId"] == id)
            {
                if let Some(decision) = command["decision"].as_str() {
                    if let Some(options) = item["options"].as_array().filter(|v| !v.is_empty()) {
                        if !options.iter().any(|o| o["decision"] == decision) {
                            return Err("Approval option is no longer available".into());
                        }
                    }
                }
                if let (Some(answers), Some(questions)) =
                    (command["answers"].as_object(), item["questions"].as_array())
                {
                    if answers
                        .keys()
                        .any(|key| !questions.iter().any(|q| q["id"] == key.as_str()))
                    {
                        return Err("Answer does not match current questions".into());
                    }
                    for q in questions {
                        let id = q["id"].as_str().ok_or("Invalid question identity")?;
                        let required = q["required"].as_bool().unwrap_or(true);
                        let answer = answers.get(id);
                        let values = match answer {
                            None => Vec::new(),
                            Some(Value::String(v)) if q["multiSelect"] != true => vec![v.as_str()],
                            Some(Value::Array(v)) if q["multiSelect"] == true => v
                                .iter()
                                .map(|s| s.as_str().ok_or("Invalid selection"))
                                .collect::<Result<Vec<_>, _>>()?,
                            _ => return Err("Invalid answer type".into()),
                        };
                        let mut unique = std::collections::BTreeSet::new();
                        let nonempty = values.iter().filter(|v| !v.trim().is_empty()).count();
                        if (required && nonempty == 0)
                            || (q["multiSelect"] == true
                                && nonempty > 0
                                && nonempty < (q["minSelections"].as_u64().unwrap_or(1) as usize))
                        {
                            return Err("Question requires more selections".into());
                        }
                        if q["allowCustomAnswer"] != true {
                            if let Some(options) = q["options"].as_array().filter(|v| !v.is_empty())
                            {
                                if values.iter().filter(|v| !v.trim().is_empty()).any(|v| {
                                    !options.iter().any(|o| {
                                        o["value"].as_str().or_else(|| o["label"].as_str())
                                            == Some(*v)
                                    })
                                }) {
                                    return Err("Answer option is no longer available".into());
                                }
                            }
                        }
                        if values.iter().any(|v| !unique.insert(*v)) {
                            return Err("Duplicate answer selection".into());
                        }
                    }
                }
            }
        }
        _ => return Err("Unsupported command".into()),
    }
    Ok(())
}

fn response(message: &Value, id: &str) -> Option<Result<Value, String>> {
    if message["requestId"] != id || message["_tag"] != "Exit" {
        return None;
    }
    Some(match message["exit"]["_tag"].as_str() {
        Some("Success") => Ok(message["exit"].get("value").cloned().unwrap_or(Value::Null)),
        Some("Failure") => Err("T3 Code rejected the command".into()),
        _ => Err("Invalid T3 Code command response".into()),
    })
}

pub async fn call(
    endpoint: &Url,
    ticket: &str,
    dpop: Option<&str>,
    method: &str,
    payload: Value,
) -> Result<Value, String> {
    let mut url = endpoint.join("ws").map_err(|_| "Invalid RPC endpoint")?;
    let scheme = match endpoint.scheme() {
        "http" => "ws",
        "https" => "wss",
        _ => return Err("Invalid RPC scheme".into()),
    };
    url.set_scheme(scheme).map_err(|_| "Invalid RPC scheme")?;
    url.query_pairs_mut()
        .append_pair("wsTicket", ticket)
        .append_pair("orchestrationProtocol", "2");
    let result = tokio::time::timeout(Duration::from_secs(12), async {
        let mut request = url
            .as_str()
            .into_client_request()
            .map_err(|_| "Invalid RPC request")?;
        if let Some(proof) = dpop {
            request
                .headers_mut()
                .insert("dpop", proof.parse().map_err(|_| "Invalid RPC proof")?);
        }
        let (mut socket, _) = connect_async(request)
            .await
            .map_err(|_| "Cannot open T3 Code command socket")?;
        let id = "1";
        socket
            .send(Message::Text(
                json!({"_tag":"Request","id":id,"tag":method,"payload":payload,"headers":[]})
                    .to_string()
                    .into(),
            ))
            .await
            .map_err(|_| "Could not send command")?;
        while let Some(frame) = socket.next().await {
            let frame = frame.map_err(|_| "T3 Code command connection closed")?;
            match frame {
                Message::Text(text) => {
                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    if let Some(result) = response(&value, id) {
                        return result;
                    }
                    if let Some(values) = value.as_array() {
                        for value in values {
                            if let Some(result) = response(value, id) {
                                return result;
                            }
                        }
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        Err("T3 Code did not confirm the command".into())
    })
    .await;
    result.map_err(|_| "T3 Code command timed out; check the app before retrying".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_isolated_remote_pairing() {
        let Some(port) = std::env::var("T3NOTCH_TEST_REMOTE_PORT").ok() else {
            return;
        };
        let code = std::env::var("T3NOTCH_TEST_PAIR_CODE").expect("Missing isolated pairing code");
        tauri::async_runtime::block_on(async {
            let endpoint = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
            let client = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(8))
                .build()
                .unwrap();
            let r = crate::remote::pair(&client, endpoint.as_str(), Some(&code), false)
                .await
                .expect("Isolated T3 remote pairing failed");
            let r = r
                .renew(&client)
                .await
                .expect("Real DPoP environment session renewal failed");
            let shell_url = endpoint.join("api/orchestration/shell").unwrap();
            let shell: Value = r
                .authorize(
                    "GET",
                    &shell_url,
                    client
                        .get(shell_url.clone())
                        .header("x-t3-orchestration-protocol", "2"),
                )
                .unwrap()
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            assert_eq!(shell["schemaVersion"], 2);
            let ticket_url = endpoint.join("api/auth/websocket-ticket/rpc").unwrap();
            let ticket_response = r
                .authorize("POST", &ticket_url, client.post(ticket_url.clone()))
                .unwrap()
                .send()
                .await
                .unwrap();
            assert!(
                ticket_response.status().is_success(),
                "DPoP ticket status {}",
                ticket_response.status()
            );
            let data: Value = ticket_response.json().await.unwrap();
            let ticket = data["ticket"].as_str().expect("Missing isolated ticket");
            let proof = r
                .websocket_proof(&endpoint.join("ws").unwrap(), ticket)
                .unwrap();
            let result = call(
                &endpoint,
                ticket,
                Some(&proof),
                "orchestration.getThreadTitles",
                json!({"threadIds":[]}),
            )
            .await
            .expect("Isolated DPoP RPC failed");
            assert!(result.is_object());
            // Use only the explicitly isolated test project; never launch a provider.
            let project = shell["projects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["title"] == "T3Notch smoke test")
                .expect("Isolated project missing");
            let project_id = project["id"].as_str().expect("Missing project identity");
            let thread_id = uuid::Uuid::new_v4().to_string();
            let create = json!({"type":"thread.create","commandId":uuid::Uuid::new_v4().to_string(),"threadId":thread_id,"projectId":project_id,"title":"T3Notch transport smoke","createdBy":"user","creationSource":"web","modelSelection":{"instanceId":"codex","model":"gpt-5.4"},"runtimeMode":"approval-required","interactionMode":"default","branch":null,"worktreePath":null});
            for payload in [
                create,
                json!({"type":"thread.delete","commandId":uuid::Uuid::new_v4().to_string(),"threadId":thread_id,"onlyIfUnused":true}),
            ] {
                let data: Value = r
                    .authorize("POST", &ticket_url, client.post(ticket_url.clone()))
                    .unwrap()
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .json()
                    .await
                    .unwrap();
                let ticket = data["ticket"].as_str().unwrap();
                let proof = r
                    .websocket_proof(&endpoint.join("ws").unwrap(), ticket)
                    .unwrap();
                let result = call(
                    &endpoint,
                    ticket,
                    Some(&proof),
                    "orchestration.dispatchCommand",
                    payload,
                )
                .await
                .expect("Isolated mutation rejected");
                assert!(result["sequence"].as_u64().is_some());
            }
            if let Ok(root) = std::env::var("T3NOTCH_TEST_PROVIDER_ROOT") {
                use std::os::windows::process::CommandExt;
                assert!(
                    root.chars().all(|c| c.is_ascii_alphanumeric()
                        || matches!(c, ':' | '\\' | '/' | '_' | '-' | '.' | ' '))
                        && project_id.chars().all(
                            |c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.')
                        ),
                    "Invalid isolated CLI path or project identity"
                );
                let title = "T3Notch isolated interrupt test";
                let cli=format!("t3 thread start --base-dir \"{root}\" --provider codex --model gpt-5.4 --title \"{title}\" \"{project_id}\" \"Do not access files or run commands. Write the numbers one through one hundred as plain words, one per line.\"");
                let out = std::process::Command::new("cmd.exe")
                    .args(["/d", "/s", "/c"])
                    .raw_arg(&cli)
                    .output()
                    .expect("Could not invoke T3 CLI");
                assert!(
                    out.status.success(),
                    "Isolated provider thread start failed: exit {:?}",
                    out.status.code()
                );
                let mut selected = None;
                for _ in 0..25 {
                    let shell: Value = r
                        .authorize(
                            "GET",
                            &shell_url,
                            client
                                .get(shell_url.clone())
                                .header("x-t3-orchestration-protocol", "2"),
                        )
                        .unwrap()
                        .send()
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap()
                        .json()
                        .await
                        .unwrap();
                    if let Some(t) = shell["threads"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|t| t["title"] == title)
                    {
                        if let (Some(id), Some(run)) = (t["id"].as_str(), t["activeRunId"].as_str())
                        {
                            selected = Some((id.to_owned(), run.to_owned()));
                            break;
                        }
                        if t["status"] == "failed" {
                            panic!("Isolated provider could not start");
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                let (id, run) = selected.expect("No live provider run available to interrupt");
                let mut detail = endpoint.join("api/orchestration/threads/").unwrap();
                detail.path_segments_mut().unwrap().pop_if_empty().push(&id);
                let snapshot: Value = r
                    .authorize(
                        "GET",
                        &detail,
                        client
                            .get(detail.clone())
                            .header("x-t3-orchestration-protocol", "2"),
                    )
                    .unwrap()
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .json()
                    .await
                    .unwrap();
                let action = command(
                    &id,
                    &uuid::Uuid::new_v4().to_string(),
                    "interrupt",
                    None,
                    None,
                    None,
                    Some(run.clone()),
                )
                .unwrap();
                validate_command(&action, &snapshot["projection"])
                    .expect("Live interrupt preflight failed");
                let data: Value = r
                    .authorize("POST", &ticket_url, client.post(ticket_url.clone()))
                    .unwrap()
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .json()
                    .await
                    .unwrap();
                let ticket = data["ticket"].as_str().unwrap();
                let proof = r
                    .websocket_proof(&endpoint.join("ws").unwrap(), ticket)
                    .unwrap();
                let result = call(
                    &endpoint,
                    ticket,
                    Some(&proof),
                    "orchestration.dispatchCommand",
                    action,
                )
                .await
                .expect("Real interrupt rejected");
                assert!(result["sequence"].as_u64().is_some());
                let mut interrupted = false;
                for _ in 0..40 {
                    let s: Value = r
                        .authorize(
                            "GET",
                            &detail,
                            client
                                .get(detail.clone())
                                .header("x-t3-orchestration-protocol", "2"),
                        )
                        .unwrap()
                        .send()
                        .await
                        .unwrap()
                        .error_for_status()
                        .unwrap()
                        .json()
                        .await
                        .unwrap();
                    if s["projection"]["runs"].as_array().unwrap().iter().any(|x| {
                        x["id"] == run
                            && matches!(x["status"].as_str(), Some("interrupted" | "cancelled"))
                    }) {
                        interrupted = true;
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                assert!(interrupted, "Server did not confirm interrupted run");
                println!("ISOLATED_LIVE_INTERRUPT_OK");
            }
            if std::env::var_os("T3NOTCH_TEST_PROVIDER_QUESTIONS").is_some() {
                let id = uuid::Uuid::new_v4().to_string();
                let title = "T3Notch isolated question test";
                let create = json!({"type":"thread.create","commandId":uuid::Uuid::new_v4().to_string(),"threadId":id,"projectId":project_id,"title":title,"createdBy":"user","creationSource":"web","modelSelection":{"instanceId":"codex","model":"gpt-5.4"},"runtimeMode":"approval-required","interactionMode":"plan","branch":null,"worktreePath":null,"initialMessage":{"messageId":uuid::Uuid::new_v4().to_string(),"text":"For this isolated smoke test, use your request_user_input tool to ask me which color I prefer: Blue or Green. Do not access files, run commands or use any other tools. Wait for the answer, then reply with the chosen color only.","attachments":[]}});
                let dispatch = |payload: Value| {
                    let r = &r;
                    let client = &client;
                    let ticket_url = &ticket_url;
                    let endpoint = &endpoint;
                    async move {
                        let data: Value = r
                            .authorize("POST", &ticket_url, client.post(ticket_url.clone()))
                            .unwrap()
                            .send()
                            .await
                            .unwrap()
                            .error_for_status()
                            .unwrap()
                            .json()
                            .await
                            .unwrap();
                        let ticket = data["ticket"].as_str().unwrap();
                        let proof = r
                            .websocket_proof(&endpoint.join("ws").unwrap(), ticket)
                            .unwrap();
                        call(
                            endpoint,
                            ticket,
                            Some(&proof),
                            "orchestration.dispatchCommand",
                            payload,
                        )
                        .await
                    }
                };
                dispatch(create)
                    .await
                    .expect("Isolated question thread creation rejected");
                let mut url = endpoint.join("api/orchestration/threads/").unwrap();
                url.path_segments_mut().unwrap().pop_if_empty().push(&id);
                let fetch = || async {
                    r.authorize(
                        "GET",
                        &url,
                        client
                            .get(url.clone())
                            .header("x-t3-orchestration-protocol", "2"),
                    )
                    .unwrap()
                    .send()
                    .await
                    .unwrap()
                    .error_for_status()
                    .unwrap()
                    .json::<Value>()
                    .await
                    .unwrap()
                };
                let mut answered = None;
                for _ in 0..60 {
                    let snapshot = fetch().await;
                    let p = &snapshot["projection"];
                    if let Some(req) =
                        p["runtimeRequests"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .find(|r| {
                                r["status"] == "pending"
                                    && r["kind"] == "user_input"
                                    && r["responseCapability"]["type"] == "live"
                            })
                    {
                        let rid = req["id"].as_str().unwrap();
                        let item = p["turnItems"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .find(|i| i["requestId"] == rid)
                            .expect("Missing question item");
                        let mut answers = serde_json::Map::new();
                        for q in item["questions"].as_array().expect("Missing question list") {
                            let qid = q["id"].as_str().unwrap();
                            let options = q["options"]
                                .as_array()
                                .expect("No choices in isolated smoke question");
                            let choice = options
                                .first()
                                .and_then(|o| o["value"].as_str().or_else(|| o["label"].as_str()))
                                .expect("Missing choice");
                            answers.insert(
                                qid.into(),
                                if q["multiSelect"] == true {
                                    json!([choice])
                                } else {
                                    json!(choice)
                                },
                            );
                        }
                        let c = command(
                            &id,
                            &uuid::Uuid::new_v4().to_string(),
                            "input",
                            Some(rid.to_owned()),
                            None,
                            Some(Value::Object(answers)),
                            None,
                        )
                        .unwrap();
                        validate_command(&c, p).expect("Real question preflight failed");
                        let result = dispatch(c).await.expect("Real question response rejected");
                        assert!(result["sequence"].as_u64().is_some());
                        answered = Some(rid.to_owned());
                        break;
                    }
                    if p["runs"].as_array().into_iter().flatten().any(|r| {
                        matches!(
                            r["status"].as_str(),
                            Some("completed" | "failed" | "interrupted" | "cancelled")
                        )
                    }) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                let rid =
                    answered.expect("Provider did not emit a live question in the isolated run");
                let mut resolved = false;
                for _ in 0..20 {
                    let s = fetch().await;
                    if s["projection"]["runtimeRequests"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|r| r["id"] == rid && r["status"] != "pending")
                    {
                        resolved = true;
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                assert!(resolved, "Server did not confirm question resolution");
                println!("ISOLATED_LIVE_QUESTION_OK");
            }
        });
    }

    #[test]
    fn live_read_only_rpc() {
        if std::env::var_os("T3NOTCH_LIVE_TEST").is_none() {
            return;
        }
        tauri::async_runtime::block_on(async {
            let token = crate::mint().await.expect("local session issuance failed");
            let endpoint = crate::endpoint(crate::runtime_port().unwrap_or(3773));
            let client = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap();
            let data: Value = client
                .post(endpoint.join("api/auth/websocket-ticket/rpc").unwrap())
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            let ticket = data["ticket"].as_str().expect("missing websocket ticket");
            let result = call(
                &endpoint,
                ticket,
                None,
                "orchestration.getThreadTitles",
                json!({"threadIds":[]}),
            )
            .await
            .expect("read-only RPC failed");
            assert!(result.is_object());
        });
    }

    #[test]
    fn isolated_websocket_command_roundtrip() {
        tauri::async_runtime::block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint =
                Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
            let expected = command(
                "thread",
                "command",
                "approval",
                Some("request".into()),
                Some("decline".into()),
                None,
                None,
            )
            .unwrap();
            let copy = expected.clone();
            let server = tokio::spawn(async move {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_hdr_async(stream, |request: &tokio_tungstenite::tungstenite::handshake::server::Request, response: tokio_tungstenite::tungstenite::handshake::server::Response| {
                    assert_eq!(request.uri().path(), "/ws");
                    assert!(request.uri().query().unwrap().contains("orchestrationProtocol=2"));
                    assert_eq!(request.headers().get("dpop").unwrap(), "test-proof");
                    Ok(response)
                }).await.unwrap();
                let message = socket.next().await.unwrap().unwrap();
                let request: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
                assert_eq!(request["tag"], "orchestration.dispatchCommand");
                assert_eq!(request["payload"], copy);
                socket
                    .send(Message::Text(
                        json!({"_tag":"Exit","requestId":"unrelated","exit":{"_tag":"Success"}})
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                socket.send(Message::Text(json!({"_tag":"Exit","requestId":request["id"],"exit":{"_tag":"Success","value":{"sequence":42}}}).to_string().into())).await.unwrap();
            });
            assert_eq!(
                call(
                    &endpoint,
                    "synthetic-ticket",
                    Some("test-proof"),
                    "orchestration.dispatchCommand",
                    expected
                )
                .await
                .unwrap(),
                json!({"sequence":42})
            );
            server.await.unwrap();
        });
    }

    #[test]
    fn preflight_checks_current_approval_options_and_question_shape() {
        let mut p = json!({"thread":{"id":"t"},"runtimeRequests":[{"id":"a","status":"pending","kind":"permission","responseCapability":{"type":"live"}},{"id":"q","status":"pending","kind":"user_input","responseCapability":{"type":"live"}}],"turnItems":[{"requestId":"a","options":[{"decision":"decline"}]},{"requestId":"q","questions":[{"id":"x","multiSelect":true,"minSelections":2,"options":[{"label":"one"},{"label":"two"}]}]}]});
        let c = command(
            "t",
            "c",
            "approval",
            Some("a".into()),
            Some("accept".into()),
            None,
            None,
        )
        .unwrap();
        assert!(validate_command(&c, &p).is_err());
        let c = command(
            "t",
            "c",
            "input",
            Some("q".into()),
            None,
            Some(json!({"x":["one","two"]})),
            None,
        )
        .unwrap();
        assert!(validate_command(&c, &p).is_ok());
        p["turnItems"][1]["questions"][0]["options"][1]["label"] = json!("three");
        assert!(validate_command(&c, &p).is_err());
        let c = command(
            "t",
            "c",
            "input",
            Some("q".into()),
            None,
            Some(json!({"x":["one","one"]})),
            None,
        )
        .unwrap();
        assert!(validate_command(&c, &p).is_err());
    }
    #[test]
    fn command_preflight_rejects_stale_and_wrong_targets() {
        let mut projection = json!({"thread":{"id":"t"},"runs":[{"id":"r","status":"running"}],
            "runtimeRequests":[{"id":"p","status":"pending","kind":"permission","responseCapability":{"type":"live"}}]});
        let interrupt = command("t", "c", "interrupt", None, None, None, Some("r".into())).unwrap();
        assert!(validate_command(&interrupt, &projection).is_ok());
        let approval = command(
            "t",
            "c",
            "approval",
            Some("p".into()),
            Some("accept".into()),
            None,
            None,
        )
        .unwrap();
        assert!(validate_command(&approval, &projection).is_ok());
        let input = command(
            "t",
            "c",
            "input",
            Some("p".into()),
            None,
            Some(json!({"q":"a"})),
            None,
        )
        .unwrap();
        assert!(validate_command(&input, &projection).is_err());
        projection["runtimeRequests"][0]["responseCapability"]["type"] = json!("not_resumable");
        assert!(validate_command(&approval, &projection).is_err());
        projection["runtimeRequests"][0]["status"] = json!("resolved");
        assert!(validate_command(&approval, &projection).is_err());
        projection["runs"][0]["status"] = json!("completed");
        assert!(validate_command(&interrupt, &projection).is_err());
        projection["thread"]["id"] = json!("other");
        assert!(validate_command(&approval, &projection).is_err());
    }
    #[test]
    fn command_contract() {
        assert_eq!(
            command("t", "c", "interrupt", None, None, None, Some("r".into())).unwrap(),
            json!({"commandId":"c","threadId":"t","type":"run.interrupt","runId":"r"})
        );
        assert!(command("t", "c", "interrupt", None, None, None, None).is_err());
        assert_eq!(
            command(
                "t",
                "c",
                "approval",
                Some("p".into()),
                Some("decline".into()),
                None,
                None
            )
            .unwrap()["type"],
            "runtime-request.respond"
        );
        assert!(command(
            "t",
            "c",
            "approval",
            Some("p".into()),
            Some("unknown".into()),
            None,
            None
        )
        .is_err());
        assert_eq!(
            command(
                "t",
                "c",
                "input",
                Some("p".into()),
                None,
                Some(json!({"q":"a"})),
                None
            )
            .unwrap()["answers"],
            json!({"q":"a"})
        );
    }
    #[test]
    fn only_matching_terminal_response_confirms() {
        assert!(response(
            &json!({"_tag":"Exit","requestId":"2","exit":{"_tag":"Success"}}),
            "1"
        )
        .is_none());
        assert!(response(
            &json!({"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure"}}),
            "1"
        )
        .unwrap()
        .is_err());
        assert_eq!(response(&json!({"_tag":"Exit","requestId":"1","exit":{"_tag":"Success","value":{"ok":true}}}),"1").unwrap().unwrap(),json!({"ok":true}));
    }
}
