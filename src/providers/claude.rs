use super::{cli, json_file, newest_first};
use crate::usage::{Meter, Pool, Quota, Reading, Stamp, date, title};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

const REQUEST: &str = concat!(
    r#"{"type":"control_request","request_id":"usage","request":{"subtype":"get_usage","skip_behaviors":true}}"#,
    "\n"
);

fn command(home: &Path, isolated: bool) -> Option<Command> {
    let native = home
        .join(".local/bin")
        .join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    let mut cmd = Command::new(if native.is_file() {
        native
    } else {
        cli::executable("claude")?
    });
    if isolated {
        cmd.env("CLAUDE_CONFIG_DIR", home.join(".agent-usage/claude"));
        for var in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_FOUNDRY",
        ] {
            cmd.env_remove(var);
        }
    }
    Some(cmd)
}

// Only called from the explicit Connect action. The CLI owns the browser and profile.
pub fn connect() -> Option<()> {
    let home = dirs::home_dir()?;
    let profile = home.join(".agent-usage/claude");
    std::fs::create_dir_all(&profile).ok()?;
    let mut cmd = command(&home, true)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .current_dir(home)
        .args(["auth", "login", "--claudeai"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    match child.wait_timeout(Duration::from_secs(180)) {
        Ok(Some(status)) if status.success() => std::fs::write(profile.join("connected"), b"").ok(),
        Ok(Some(_)) => None,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

fn live(home: &Path, isolated: bool) -> Option<Reading> {
    let mut cmd = command(home, isolated)?;
    cmd.args([
        "-p",
        "--safe-mode",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--verbose",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
    ]);
    cli::run(cmd, REQUEST, |stdout| {
        for line in BufReader::new(stdout.take(4 * 1024 * 1024))
            .lines()
            .map_while(Result::ok)
        {
            if let Ok(msg) = serde_json::from_str::<Value>(&line)
                && msg["type"] == "control_response"
                && msg["response"]["request_id"] == "usage"
            {
                return parse_live(&msg["response"]["response"]);
            }
        }
        None
    })
}

fn parse_live(data: &Value) -> Option<Reading> {
    if data["rate_limits_available"] == false {
        return None;
    }
    let limits = &data["rate_limits"];
    let meter = |quota, value: &Value| {
        let left = 100. - value["utilization"].as_f64()?;
        Meter::new(quota, left, date(&value["resets_at"]))
    };
    let mut pool = Pool::default();
    for (key, quota) in [("five_hour", Quota::Session), ("seven_day", Quota::Weekly)] {
        pool.meters.extend(meter(quota, &limits[key]));
    }
    for model in limits["model_scoped"].as_array().into_iter().flatten() {
        if let Some(name) = model["display_name"].as_str() {
            pool.meters.extend(meter(Quota::Model(name.into()), model));
        }
    }
    if pool.meters.is_empty() {
        return None;
    }
    Some(Reading::new(title(&data["subscription_type"]), vec![pool]))
}

pub fn read(home: &Path) -> Option<Reading> {
    let profile = home.join(".agent-usage/claude");
    // A cancelled sign-in must not shadow the normal CLI profile.
    let isolated = profile.join("connected").is_file();
    let mut reading = live(home, isolated).or_else(|| {
        let history = json_file(dirs::config_dir()?.join("Claude/plan-usage-history.json"))?;
        let config = json_file(home.join(".claude.json")).unwrap_or_default();
        parse(&history, &config["oauthAccount"])
    })?;
    let root = if isolated && reading.source.is_none() {
        profile
    } else if reading.source.is_none() {
        std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| home.join(".claude"))
    } else {
        home.join(".claude")
    };
    if reading.source.is_none() && reading.plan == "Max" {
        let config = if root == home.join(".claude") {
            home.join(".claude.json")
        } else {
            root.join(".claude.json")
        };
        if let Some(metadata) = json_file(config)
            && let Some(multiplier) = max_multiplier(&metadata["oauthAccount"])
        {
            reading.plan.push_str(&format!(" {multiplier}"));
        }
    }
    let catalog = newest_first(&root.join("cache/model-catalog"), ".json")
        .into_iter()
        .find_map(json_file)
        .unwrap_or_default();
    if let Some(list) = catalog
        .pointer("/catalog/config/models")
        .and_then(Value::as_array)
    {
        reading.pools[0].models = list
            .iter()
            .filter(|m| m["section"] == "main")
            .filter_map(|m| Some(m["name"].as_str()?.to_owned()))
            .collect();
    }
    Some(reading)
}

fn max_multiplier(account: &Value) -> Option<&str> {
    account["organizationRateLimitTier"]
        .as_str()?
        .split('_')
        .next_back()
        .filter(|s| matches!(*s, "5x" | "20x"))
}

fn parse(history: &Value, account: &Value) -> Option<Reading> {
    let sample = history["samples"]
        .as_array()?
        .iter()
        .max_by_key(|s| s["t"].as_i64())?;
    let at = Stamp::from_timestamp_millis(sample["t"].as_i64()?)?;
    let mut pool = Pool::default();
    for (key, quota) in [("fh", Quota::Session), ("sd", Quota::Weekly)] {
        if let Some(meter) = sample["u"][key]
            .as_f64()
            .and_then(|n| Meter::new(quota, 100. - n, None))
        {
            pool.meters.push(meter);
        }
    }
    if pool.meters.is_empty() {
        return None;
    }
    let mut plan = String::new();
    if sample["org"].is_string() && sample["org"] == account["organizationUuid"] {
        plan = title(&account["organizationType"])
            .trim_start_matches("Claude ")
            .to_owned();
        if let Some(multiplier) = max_multiplier(account) {
            plan.push_str(&format!(" {multiplier}"));
        }
    }
    Some(Reading {
        source: Some("Claude Desktop · Local history"),
        plan,
        pools: vec![pool],
        at,
        note: "Live limits unavailable. Showing the last desktop sample.".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::MeterState;
    use serde_json::json;

    #[test]
    fn model_exhaustion_is_local_but_weekly_exhaustion_blocks_the_session() {
        let live = parse_live(&json!({"rate_limits": {
            "five_hour":{"utilization":10},
            "model_scoped":[{"display_name":"Weekly","utilization":100}]
        }}))
        .unwrap();
        let pool = &live.pools[0];
        assert_eq!(pool.state(&pool.meters[0], live.at), MeterState::Available);
        assert_eq!(pool.state(&pool.meters[1], live.at), MeterState::Exhausted);

        let history = json!({"samples":[{"t":1800000000000_i64,"u":{"fh":0,"sd":100}}]});
        let sample = parse(&history, &Value::Null).unwrap();
        let pool = &sample.pools[0];
        assert_eq!(pool.state(&pool.meters[0], sample.at), MeterState::Blocked);
    }

    #[test]
    fn live_subscription_includes_reset_times_and_model_limits() {
        let data = json!({"subscription_type":"max","rate_limits_available":true,
            "rate_limits":{"five_hour":{"utilization":76,"resets_at":"2027-01-01T00:00:00Z"},
                "seven_day":{"utilization":35},"model_scoped":[
                {"display_name":"Opus","utilization":20.5},{"display_name":"Other","utilization":null}]}});
        let reading = parse_live(&data).unwrap();
        assert_eq!(reading.plan, "Max");
        assert!(reading.source.is_none());
        let meters = &reading.pools[0].meters;
        assert_eq!(meters.len(), 3);
        assert_eq!(meters[0].left, 24.);
        assert_eq!(meters[0].reset.unwrap().timestamp(), 1798761600);
        assert_eq!(meters[1].left, 65.);
        assert_eq!(meters[2].quota, Quota::Model("Opus".into()));
        assert_eq!(meters[2].left, 79.5);
        assert!(parse_live(&json!({"rate_limits_available":false,"rate_limits":null})).is_none());
    }

    #[test]
    #[ignore = "uses the locally installed Claude CLI and local desktop history"]
    fn installed_client() {
        let home = dirs::home_dir().unwrap();
        let data = read(&home).expect("No Claude usage source");
        println!("Claude source: {}", data.source.unwrap_or("live"));
        assert!(!data.pools[0].meters.is_empty());
    }

    #[test]
    fn newest_sample_is_used_and_only_matching_plan_is_shown() {
        let history = json!({"samples":[{"org":"a","t":1800000000000_i64,"u":{"fh":3,"sd":81}},{"org":"b","t":100,"u":{"fh":99}}]});
        let mut account = json!({"organizationUuid":"a","organizationType":"claude_max","organizationRateLimitTier":"default_claude_max_5x"});
        let result = parse(&history, &account).unwrap();
        assert_eq!(result.plan, "Max 5x");
        assert_eq!(result.at.timestamp(), 1800000000);
        assert_eq!(result.pools[0].meters[0].left, 97.);
        assert_eq!(result.pools[0].meters[1].left, 19.);
        assert!(result.pools[0].meters[1].reset.is_none());
        account["organizationUuid"] = json!("b");
        assert!(parse(&history, &account).unwrap().plan.is_empty());
    }
}
