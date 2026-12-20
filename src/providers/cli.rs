use super::{json_file, newest_first};
use crate::usage::{Meter, Pool, Quota, Reading, Stamp, date, title};
use serde_json::Value;
use std::{
    env,
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use wait_timeout::ChildExt;

pub(super) fn executable(name: &str) -> Option<PathBuf> {
    which::which(name).ok().or_else(|| {
        ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
            .iter()
            .map(|p| Path::new(p).join(name))
            .find(|p| p.is_file())
    })
}

// Keep stdin open until the JSON-RPC reply. Never forward a client's stderr or raw response.
pub(super) fn run<T: Send + 'static>(
    mut cmd: Command,
    input: &str,
    read: impl FnOnce(ChildStdout) -> Option<T> + Send + 'static,
) -> Option<T> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .current_dir(dirs::home_dir()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(read(stdout));
    });
    if !input.is_empty() {
        let _ = child.stdin.as_mut().unwrap().write_all(input.as_bytes());
    } else {
        drop(child.stdin.take());
    }
    let result = rx.recv_timeout(Duration::from_secs(15)).ok().flatten();
    drop(child.stdin.take());
    if !matches!(child.wait_timeout(Duration::from_millis(800)), Ok(Some(_))) {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn codex_path(home: &Path) -> Option<PathBuf> {
    if let Some(path) = env::var_os("AGENT_USAGE_CODEX") {
        return Some(path.into());
    }
    #[cfg(target_os = "linux")]
    for path in [
        home.join(".local/bin/codex"),
        home.join(".npm-global/bin/codex"),
    ] {
        if path.is_file() {
            return Some(path);
        }
    }
    #[cfg(windows)]
    {
        let mut ps = Command::new(
            Path::new(&env::var_os("SystemRoot")?)
                .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        );
        ps.args(["-NoProfile","-NonInteractive","-Command","[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-AppxPackage OpenAI.Codex).InstallLocation"]);
        if let Some(path) = run(ps, "", |mut stdout| {
            let mut text = String::new();
            stdout.read_to_string(&mut text).ok()?;
            let root = Path::new(text.trim().trim_start_matches('\u{feff}'));
            let exe = root.join("app/resources/codex.exe");
            (root.is_absolute() && exe.is_file()).then_some(exe)
        }) {
            return Some(path);
        }
        let npm = home.join("AppData/Roaming/npm/node_modules/@openai/codex");
        let target = format!("{}-pc-windows-msvc", env::consts::ARCH);
        for root in [
            npm.join(format!(
                "node_modules/@openai/codex-win32-{}",
                if cfg!(target_arch = "aarch64") {
                    "arm64"
                } else {
                    "x64"
                }
            )),
            npm,
        ] {
            let path = root.join("vendor").join(&target).join("codex/codex.exe");
            if path.is_file() {
                return Some(path);
            }
        }
    }
    #[cfg(target_os = "macos")]
    for root in [PathBuf::from("/Applications"), home.join("Applications")] {
        let exe = root.join("Codex.app/Contents/Resources/codex");
        if exe.is_file() {
            return Some(exe);
        }
    }
    executable("codex")
}

const REQUEST: &str = concat!(
    "{\"id\":1,\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"agent_usage\",\"version\":\"",
    env!("CARGO_PKG_VERSION"),
    "\"}}}\n",
    "{\"method\":\"initialized\"}\n",
    "{\"id\":2,\"method\":\"account/rateLimits/read\"}\n"
);

pub fn codex(home: &Path) -> Option<Reading> {
    let mut cmd = Command::new(codex_path(home)?);
    cmd.arg("app-server");
    let result = run(cmd, REQUEST, |stdout| {
        for line in BufReader::new(stdout.take(8 * 1024 * 1024))
            .lines()
            .map_while(Result::ok)
        {
            if let Ok(mut msg) = serde_json::from_str::<Value>(&line)
                && msg["id"] == 2
            {
                return Some(msg["result"].take());
            }
        }
        None
    })?;
    let mut reading = parse_codex(&result)?;
    let root = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    if let Some(cache) = json_file(root.join("models_cache.json"))
        && let Some(list) = cache["models"].as_array()
    {
        reading.pools[0].models = list
            .iter()
            .filter(|v| v["visibility"] == "list")
            .filter_map(|v| Some(v["display_name"].as_str()?.to_owned()))
            .collect();
    }
    Some(reading)
}

fn parse_codex(result: &Value) -> Option<Reading> {
    let main = &result["rateLimits"];
    let mut limits = vec![main];
    if let Some(map) = result["rateLimitsByLimitId"].as_object() {
        limits.extend(
            map.iter()
                .filter(|(id, _)| **id != main["limitId"].as_str().unwrap_or("codex"))
                .map(|(_, v)| v),
        );
    }
    let mut pools = vec![];
    for limit in limits {
        let mut pool = Pool {
            limit_reached: limit["spendControlReached"] == true
                || limit["rateLimitReachedType"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()),
            ..Default::default()
        };
        if limit != main {
            pool.name = limit["limitName"]
                .as_str()
                .or(limit["limitId"].as_str())
                .unwrap_or("Additional limit")
                .into();
        }
        for key in ["primary", "secondary"] {
            let w = &limit[key];
            let quota = match w["windowDurationMins"].as_u64() {
                Some(300) => Quota::Session,
                Some(10080) => Quota::Weekly,
                Some(1440) => Quota::Daily,
                Some(m) if m % 60 == 0 => Quota::Other(format!("{} hours", m / 60)),
                Some(m) => Quota::Other(format!("{m} min")),
                None => Quota::Other(title(&Value::from(key))),
            };
            let reset = w["resetsAt"]
                .as_i64()
                .and_then(|s| Stamp::from_timestamp(s, 0));
            if let Some(m) = w["usedPercent"]
                .as_f64()
                .and_then(|n| Meter::new(quota, 100. - n, reset))
            {
                pool.meters.push(m)
            }
        }
        if !pool.meters.is_empty() || pool.limit_reached {
            pools.push(pool)
        }
    }
    if pools.is_empty() {
        return None;
    }
    Some(Reading::new(title(&main["planType"]), pools))
}

pub fn copilot(home: &Path) -> Option<Reading> {
    let mut cmd = Command::new(executable("gh")?);
    cmd.args(["api", "--hostname", "github.com", "/copilot_internal/user"])
        .env("GH_PROMPT_DISABLED", "1");
    let data = run(cmd, "", |s| {
        serde_json::from_reader(s.take(1024 * 1024)).ok()
    })?;
    let mut reading = parse_copilot(&data)?;
    // Only the first session.start event is needed. Do not load conversation messages.
    for path in newest_first(&home.join(".copilot/session-state"), "")
        .into_iter()
        .take(12)
    {
        if let Ok(file) = File::open(path.join("events.jsonl"))
            && let Some(Ok(line)) = BufReader::new(file.take(64 * 1024)).lines().next()
            && let Ok(event) = serde_json::from_str::<Value>(&line)
            && event["type"] == "session.start"
            && let Some(model) = event["data"]["selectedModel"].as_str()
            && !reading.pools[0].models.iter().any(|m| m == model)
        {
            reading.pools[0].models.push(model.to_owned());
        }
    }
    Some(reading)
}

fn parse_copilot(data: &Value) -> Option<Reading> {
    let q = &data["quota_snapshots"]["premium_interactions"];
    let plan = title(&data["copilot_plan"])
        .trim_start_matches("Individual ")
        .to_owned();
    let reset = ["quota_reset_date_utc", "quota_reset_date"]
        .into_iter()
        .find_map(|key| {
            let value = &data[key];
            date(value).or_else(|| {
                let day = value.as_str()?.parse::<chrono::NaiveDate>().ok()?;
                Some(day.and_hms_opt(0, 0, 0)?.and_utc())
            })
        });
    let mut pool = Pool::default();
    let unit = if q["token_based_billing"] == true || data["token_based_billing"] == true {
        "AI credits"
    } else {
        "premium requests"
    };
    let note = if q["unlimited"] == true {
        format!("Unlimited {unit}")
    } else {
        let total = q["entitlement"].as_f64().filter(|n| *n > 0.)?;
        let n = q["quota_remaining"].as_f64().or(q["remaining"].as_f64());
        let fraction = q["percent_remaining"]
            .as_f64()
            .or_else(|| Some(n? / total * 100.))?;
        pool.meters
            .push(Meter::new(Quota::Monthly, fraction, reset)?);
        match n {
            Some(n) if n.fract() != 0. => format!("{n:.1} of {total:.0} {unit} left"),
            Some(n) => format!("{n:.0} of {total:.0} {unit} left"),
            None => format!("{total:.0} {unit} included"),
        }
    };
    let mut reading = Reading::new(plan, vec![pool]);
    reading.note = note;
    Some(reading)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::MeterState;
    use serde_json::json;

    #[test]
    fn codex_handshake_reports_the_package_version() {
        let init: Value = serde_json::from_str(REQUEST.lines().next().unwrap()).unwrap();
        assert_eq!(
            init["params"]["clientInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
    }

    #[test]
    fn codex_uses_actual_window_lengths_and_separate_limits() {
        let main = json!({"limitId":"codex","planType":"plus","primary":{"windowDurationMins":300,"usedPercent":32,"resetsAt":1800000000},"secondary":{"windowDurationMins":10080,"usedPercent":100}});
        let data=parse_codex(&json!({"rateLimits":main,"rateLimitsByLimitId":{"codex":main,"other":{"limitId":"other","primary":{"usedPercent":0,"windowDurationMins":15}}}})).unwrap();
        assert_eq!(data.plan, "Plus");
        assert_eq!(data.pools.len(), 2);
        let meters = &data.pools[0].meters;
        assert_eq!(meters[0].quota, Quota::Session);
        assert_eq!(meters[0].left, 68.);
        assert_eq!(meters[0].reset.unwrap().timestamp(), 1800000000);
        assert_eq!(meters[1].quota, Quota::Weekly);
        assert_eq!(meters[1].left, 0.);
        let now = Stamp::from_timestamp(1799999999, 0).unwrap();
        assert_eq!(data.pools[0].state(&meters[0], now), MeterState::Blocked);
        assert_eq!(data.pools[1].meters[0].quota.label(), "15 min");
    }

    #[test]
    fn codex_reports_explicit_limits_even_without_an_empty_window() {
        let data = parse_codex(&json!({"rateLimits": {
            "spendControlReached":true,
            "primary":{"windowDurationMins":300,"usedPercent":20}
        }}))
        .unwrap();
        let pool = &data.pools[0];
        assert_eq!(pool.state(&pool.meters[0], data.at), MeterState::Blocked);
        let data =
            parse_codex(&json!({"rateLimits":{"rateLimitReachedType":"usage_limit"}})).unwrap();
        assert!(data.pools[0].account_blocked(data.at));
    }

    #[test]
    fn copilot_preserves_offsets_and_prefers_the_utc_field() {
        let mut data = json!({
            "quota_reset_date_utc": "2027-01-01T00:00:00Z",
            "quota_reset_date": "2027-01-01T11:30:00+08:00",
            "quota_snapshots":{"premium_interactions":{"entitlement":300,"remaining":0}}
        });
        let reset = |data: &Value| {
            parse_copilot(data).unwrap().pools[0].meters[0]
                .reset
                .unwrap()
        };
        assert_eq!(reset(&data).timestamp(), 1798761600);
        data["quota_reset_date_utc"] = Value::Null;
        assert_eq!(reset(&data).timestamp(), 1798761600 + 3 * 3600 + 1800);
    }

    #[test]
    fn copilot_uses_provider_percentage_and_distinguishes_units() {
        let mut data = json!({"copilot_plan":"individual_pro","quota_reset_date":"2027-01-01","quota_snapshots":{"premium_interactions":{"token_based_billing":true,"entitlement":100,"quota_remaining":99.8,"percent_remaining":99.6}}});
        let reading = parse_copilot(&data).unwrap();
        assert_eq!(reading.plan, "Pro");
        assert!(reading.note.contains("AI credits"));
        let meter = &reading.pools[0].meters[0];
        assert_eq!(meter.percent(), "99.6%");
        assert_eq!(meter.reset.unwrap().timestamp(), 1798761600);
        data["quota_snapshots"]["premium_interactions"] =
            json!({"entitlement":300,"remaining":150});
        let reading = parse_copilot(&data).unwrap();
        assert_eq!(reading.pools[0].meters[0].left, 50.);
        assert!(reading.note.contains("premium requests"));
    }

    #[test]
    fn missing_quota_is_not_free_capacity() {
        assert!(parse_codex(&json!({"rateLimits":{"primary":null}})).is_none());
        assert!(parse_copilot(&json!({"quota_snapshots":{"premium_interactions":{"entitlement":0,"percent_remaining":100}}})).is_none());
    }
}
