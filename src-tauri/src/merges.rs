use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use tauri::State;
use tokio::sync::Mutex;
#[derive(Clone)]
struct Watch {
    root: String,
    branch: String,
    first: Instant,
    ahead: bool,
    last_forge: Option<Instant>,
}
pub struct Watcher {
    watches: HashMap<String, Watch>,
    reported: HashSet<String>,
    started: i64,
    forge_backoff: Option<Instant>,
}
impl Default for Watcher {
    fn default() -> Self {
        Self {
            watches: HashMap::new(),
            reported: HashSet::new(),
            started: chrono::Utc::now().timestamp(),
            forge_backoff: None,
        }
    }
}
async fn run(exe: &str, root: &str, args: &[&str]) -> Option<String> {
    if !std::path::Path::new(root).is_absolute() {
        return None;
    }
    let mut p = tokio::process::Command::new(exe);
    p.current_dir(root)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .creation_flags(0x08000000)
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(6), p.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
async fn inspect(root: &str, branch: &str) -> Option<(bool, String)> {
    if branch.starts_with('-') || branch.contains("..") {
        return None;
    }
    let rev = format!("refs/heads/{branch}");
    run(
        "git.exe",
        root,
        &["rev-parse", "--verify", "--quiet", "--end-of-options", &rev],
    )
    .await?;
    let mut bases = Vec::new();
    for b in ["main", "master", "trunk"] {
        let rf = format!("refs/heads/{b}");
        if run(
            "git.exe",
            root,
            &["rev-parse", "--verify", "--quiet", "--end-of-options", &rf],
        )
        .await
        .is_some()
        {
            bases.push(rf);
            break;
        }
    }
    if let Some(r) = run(
        "git.exe",
        root,
        &["symbolic-ref", "refs/remotes/origin/HEAD"],
    )
    .await
    {
        if r.starts_with("refs/remotes/origin/") {
            bases.push(r);
        }
    }
    let mut ahead = false;
    for b in bases {
        if b.rsplit('/').next() == Some(branch) {
            continue;
        }
        let range = format!("{b}..{rev}");
        if let Some(n) = run(
            "git.exe",
            root,
            &["rev-list", "--count", "--end-of-options", &range, "--"],
        )
        .await
        .and_then(|v| v.parse::<u64>().ok())
        {
            if n == 0 {
                return Some((false, b));
            }
            ahead = true;
        }
    }
    if ahead {
        Some((true, String::new()))
    } else {
        None
    }
}
#[tauri::command]
pub async fn watch_merges(
    state: State<'_, Mutex<Watcher>>,
    targets: Vec<Value>,
    forge: bool,
) -> Result<Value, String> {
    let mut w = state.lock().await;
    let now = Instant::now();
    for t in targets.into_iter().take(40) {
        let (Some(id), Some(branch), Some(root)) =
            (t["id"].as_str(), t["branch"].as_str(), t["root"].as_str())
        else {
            continue;
        };
        if branch.starts_with('-')
            || branch.contains("..")
            || ["main", "master", "trunk"].contains(&branch)
        {
            continue;
        }
        let k = format!("{id}:{branch}");
        if !w.reported.contains(&k) && !w.watches.contains_key(&k) && w.watches.len() < 40 {
            w.watches.insert(
                k,
                Watch {
                    root: root.into(),
                    branch: branch.into(),
                    first: now,
                    ahead: false,
                    last_forge: None,
                },
            );
        }
    }
    w.watches
        .retain(|_, x| now.duration_since(x.first) < Duration::from_secs(43200));
    let keys: Vec<_> = w.watches.keys().cloned().collect();
    let mut events = vec![];
    for k in keys {
        let Some(mut v) = w.watches.get(&k).cloned() else {
            continue;
        };
        let mut landed = None;
        if let Some((ahead, base)) = inspect(&v.root, &v.branch).await {
            if ahead {
                v.ahead = true;
            } else if v.ahead {
                landed = Some(base);
            }
        }
        if landed.is_none()
            && forge
            && w.forge_backoff.map(|x| now >= x).unwrap_or(true)
            && v.last_forge
                .map(|x| now.duration_since(x) >= Duration::from_secs(60))
                .unwrap_or(true)
        {
            v.last_forge = Some(now);
            let head = format!("--head={}", v.branch);
            match run(
                "gh.exe",
                &v.root,
                &[
                    "pr",
                    "list",
                    &head,
                    "--state",
                    "merged",
                    "--limit",
                    "1",
                    "--json",
                    "mergedAt,baseRefName",
                ],
            )
            .await
            {
                None => w.forge_backoff = Some(now + Duration::from_secs(900)),
                Some(output) => {
                    if let Ok(a) = serde_json::from_str::<Value>(&output) {
                        if let Some(pr) = a.as_array().and_then(|x| x.first()) {
                            if let Some(date) = pr["mergedAt"]
                                .as_str()
                                .and_then(|x| chrono::DateTime::parse_from_rfc3339(x).ok())
                            {
                                if date.timestamp() > w.started {
                                    landed = pr["baseRefName"].as_str().map(str::to_owned);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(base) = landed {
            w.watches.remove(&k);
            w.reported.insert(k);
            events.push(json!({"branch":v.branch,"base":base}));
        } else {
            w.watches.insert(k, v);
        }
    }
    Ok(json!(events))
}
#[tauri::command]
pub fn reset_merge_watch(state: State<'_, Mutex<Watcher>>) -> Result<(), String> {
    let mut w = state.try_lock().map_err(|_| "Merge check is running")?;
    *w = Watcher::default();
    Ok(())
}
