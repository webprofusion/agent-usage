use super::{cli, json_file, newest_first};
use crate::usage::{Meter, Pool, Quota, Reading, date};
use serde_json::Value;
use std::{io::Read, path::Path, process::Command, time::Duration};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub fn read(home: &Path) -> Option<Reading> {
    let desktop = desktop(home);
    if desktop
        .as_ref()
        .is_some_and(|d| !d.stale(chrono::Utc::now()))
    {
        return desktop;
    }
    headless(home).or(desktop)
}

fn headless(home: &Path) -> Option<Reading> {
    let bundled = home
        .join(".gemini/bin")
        .join(format!("agy{}", std::env::consts::EXE_SUFFIX));
    let path = if bundled.is_file() {
        bundled
    } else {
        cli::executable("agy")?
    };
    let mut version = Command::new(&path);
    version.arg("--version");
    let args = cli::run(version, "", |stdout| {
        let mut s = String::new();
        stdout.take(1024).read_to_string(&mut s).ok()?;
        usage_args(s.trim())
    })?;
    let mut cmd = Command::new(path);
    cmd.args(args);
    let data = cli::run(cmd, "", |stdout| {
        serde_json::from_reader::<_, Value>(stdout.take(4 * 1024 * 1024)).ok()
    })?;
    parse_cli(&data)
}

// Never pass a slash command to a version where it might be interpreted as a prompt.
fn usage_args(version: &str) -> Option<&'static [&'static str]> {
    let mut parts = version.trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse::<u32>().ok();
    let v = (next()?, next()?, next()?);
    if parts.next().is_some() {
        return None;
    }
    match v {
        (1, 5, 20..=21) => Some(&[
            "-p",
            "/usage",
            "--output-format",
            "json",
            "--print-timeout",
            "12s",
        ]),
        v if v >= (1, 5, 22) => Some(&["usage", "--json"]),
        _ => None,
    }
}

fn parse_cli(data: &Value) -> Option<Reading> {
    if data.get("status").is_some_and(|s| s != "SUCCESS")
        || data["num_turns"].as_u64().is_some_and(|n| n != 0)
    {
        return None;
    }
    let summary = data.pointer("/command/data").unwrap_or(data);
    let mut reading = parse(summary, &Value::Null)?;
    reading.source = Some("Google · Antigravity CLI");
    reading.plan = summary["plan_name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    Some(reading)
}

fn desktop(home: &Path) -> Option<Reading> {
    let dir = home.join(".gemini/antigravity/daemon");
    let mut system = System::new();
    for file in newest_first(&dir, ".json") {
        let Some(hub) = json_file(&file) else {
            continue;
        };
        let (Some(pid), Some(port), Some(csrf)) = (
            hub["pid"].as_u64().and_then(|p| u32::try_from(p).ok()),
            hub["httpPort"].as_u64().and_then(|p| u16::try_from(p).ok()),
            hub["csrfToken"].as_str(),
        ) else {
            continue;
        };
        if file.file_name()?.to_str()? != format!("hub_{port}.json") || port < 1024 {
            continue;
        }
        // Desktop can leave stale hub records behind. Require its live language server.
        let pid = Pid::from_u32(pid);
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            ProcessRefreshKind::new().with_exe(UpdateKind::Always),
        );
        let Some(exe) = system.process(pid).and_then(|p| p.exe()) else {
            continue;
        };
        if !exe.file_stem()?.to_str()?.starts_with("language_server")
            || !exe.to_string_lossy().to_lowercase().contains("antigravity")
        {
            continue;
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(6)))
            .build()
            .into();
        let rpc = |method: &str| -> Option<Value> {
            let url = format!(
                "http://127.0.0.1:{port}/exa.language_server_pb.LanguageServerService/{method}"
            );
            let mut response = agent
                .post(url)
                .header("X-Codeium-Csrf-Token", csrf)
                .header("Connect-Protocol-Version", "1")
                .content_type("application/json")
                .send("{}")
                .ok()?;
            serde_json::from_slice(&response.body_mut().read_to_vec().ok()?).ok()
        };
        let summary = rpc("RetrieveUserQuotaSummary").unwrap_or_default();
        let status = rpc("GetUserStatus").unwrap_or_default();
        return parse(&summary["response"], &status["userStatus"]);
    }
    None
}

fn parse(summary: &Value, status: &Value) -> Option<Reading> {
    let plan = status
        .pointer("/planStatus/planInfo/planName")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut pools = vec![];
    for group in summary["groups"].as_array().into_iter().flatten() {
        let name = group["displayName"]
            .as_str()
            .or_else(|| group["name"].as_str())
            .unwrap_or("Models")
            .to_owned();
        let models = group["description"]
            .as_str()
            .and_then(|s| s.strip_prefix("Models within this group: "))
            .map(|list| list.split(", ").map(String::from).collect())
            .unwrap_or_default();
        let mut pool = Pool {
            name,
            models,
            ..Default::default()
        };
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let quota = match bucket["window"].as_str() {
                Some("5h") => Quota::Session,
                Some("weekly") => Quota::Weekly,
                Some("daily") => Quota::Daily,
                Some("monthly") => Quota::Monthly,
                _ => Quota::Other(
                    bucket["displayName"]
                        .as_str()
                        .or_else(|| bucket["name"].as_str())
                        .unwrap_or("Quota")
                        .into(),
                ),
            };
            if let Some(meter) = fraction(quota, bucket) {
                pool.meters.push(meter)
            }
        }
        pool.meters.sort_by_key(|m| m.quota != Quota::Session);
        if !pool.meters.is_empty() {
            pools.push(pool)
        }
    }
    if pools.is_empty() {
        for entry in status
            .pointer("/cascadeModelConfigData/clientModelConfigs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(name) = entry["label"].as_str()
                && let Some(meter) = fraction(Quota::Other("Quota".into()), &entry["quotaInfo"])
            {
                pools.push(Pool {
                    name: name.into(),
                    meters: vec![meter],
                    ..Default::default()
                })
            }
        }
    }
    if pools.is_empty() {
        return None;
    }
    Some(Reading::new(plan.into(), pools))
}

fn fraction(quota: Quota, value: &Value) -> Option<Meter> {
    let reset = date(&value["resetTime"])
        .or_else(|| date(&value["reset_time"]))
        .filter(|at| at.timestamp() > 0);
    // Protobuf omits a zero scalar. Treat it as zero only for a bucket with a reset.
    let left = match value
        .get("remainingFraction")
        .or_else(|| value.get("remaining_fraction"))
    {
        Some(n) => n.as_f64()?,
        None if reset.is_some() => 0.,
        _ => return None,
    };
    Meter::new(quota, left * 100., reset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cli_format_handles_empty_reset_and_rejects_unknown_versions() {
        assert!(usage_args("1.1.0").is_none());
        assert!(usage_args("unknown").is_none());
        assert_eq!(usage_args("1.5.20").unwrap()[1], "/usage");
        assert_eq!(usage_args("v1.5.22").unwrap(), ["usage", "--json"]);
        let data = json!({"status":"SUCCESS","num_turns":0,"command":{"name":"usage","data":{
            "groups":[{"name":"Gemini","buckets":[{"window":"weekly","remaining_fraction":0.42,"reset_time":"2027-01-01T00:00:00Z"},
                {"window":"5h","remaining_fraction":1,"reset_time":"1970-01-01T00:00:00Z"}]}]}}});
        let result = parse_cli(&data).unwrap();
        assert_eq!(result.pools[0].name, "Gemini");
        let meters = &result.pools[0].meters;
        assert_eq!(meters[0].reset, None);
        assert_eq!(meters[1].left, 42.);
        assert!(meters[1].reset.is_some());
    }

    #[test]
    #[ignore = "uses the installed agy CLI and current login"]
    fn installed_client() {
        let data = headless(&dirs::home_dir().unwrap()).expect("No standalone CLI data");
        assert!(!data.pools[0].meters.is_empty());
    }

    #[test]
    fn groups_remain_independent_and_five_hour_window_comes_first() {
        let summary = json!({"groups":[{"displayName":"Gemini","description":"Models within this group: A, B","buckets":[{"window":"weekly","remainingFraction":0.25},{"window":"5h","remainingFraction":0.9}]},{"displayName":"Other","buckets":[{"window":"5h","remainingFraction":1}]}]});
        let data = parse(
            &summary,
            &json!({"planStatus":{"planInfo":{"planName":"Pro"}}}),
        )
        .unwrap();
        assert_eq!(data.plan, "Pro");
        assert_eq!(data.pools.len(), 2);
        assert_eq!(data.pools[0].models, ["A", "B"]);
        assert_eq!(data.pools[0].meters[0].left, 90.);
        assert_eq!(data.pools[0].meters[1].left, 25.);
        assert_eq!(data.pools[1].meters[0].left, 100.);
    }

    #[test]
    fn fallback_handles_protobuf_zero_and_skips_unknown() {
        let status = json!({"cascadeModelConfigData":{"clientModelConfigs":[{"label":"A","quotaInfo":{"resetTime":"2027-01-01T00:00:00Z"}},{"label":"B","quotaInfo":{}}]}});
        let data = parse(&Value::Null, &status).unwrap();
        assert_eq!(data.pools.len(), 1);
        assert_eq!(data.pools[0].meters[0].left, 0.);
    }
}
