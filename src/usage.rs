use chrono::{DateTime, Local, Utc};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Codex,
    Claude,
    Copilot,
    Antigravity,
}

pub const ALL: [Provider; 4] = [
    Provider::Codex,
    Provider::Claude,
    Provider::Copilot,
    Provider::Antigravity,
];

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
            Self::Copilot => "Copilot",
            Self::Antigravity => "Antigravity",
        }
    }
    pub fn source(self) -> &'static str {
        match self {
            Self::Codex => "ChatGPT · Codex app server",
            Self::Claude => "Claude Code · Subscription usage",
            Self::Copilot => "GitHub · GitHub CLI",
            Self::Antigravity => "Google · Antigravity",
        }
    }
    pub fn help(self) -> &'static str {
        match self {
            Self::Codex => "Sign in to Codex Desktop or update the Codex CLI.",
            Self::Claude => "Claude Code needs a subscription sign-in to check usage.",
            Self::Copilot => "Check GitHub CLI access with gh auth status.",
            Self::Antigravity => {
                "Sign in to the Antigravity CLI (agy) or open Antigravity Desktop."
            }
        }
    }
}

pub type Stamp = DateTime<Utc>;

#[derive(Debug)]
pub struct Meter {
    pub label: String,
    pub left: f64,
    pub reset: Option<Stamp>,
}

impl Meter {
    pub fn new(label: &str, left: f64, reset: Option<Stamp>) -> Option<Self> {
        (0.0..=100.0).contains(&left).then(|| Self {
            label: label.to_owned(),
            left,
            reset,
        })
    }

    pub fn percent(&self) -> String {
        match self.left {
            n if n > 0.0 && n < 0.1 => "<0.1%".into(),
            n if n > 99.9 && n < 100.0 => ">99.9%".into(),
            n if n.fract() == 0.0 => format!("{n:.0}%"),
            n => format!("{n:.1}%"),
        }
    }

    pub fn reset_text(&self, now: Stamp) -> String {
        let Some(at) = self.reset else {
            return String::new();
        };
        let mins = ((at - now).num_seconds() + 59) / 60;
        if at <= now {
            return "Reset passed".into();
        }
        if mins >= 1440 {
            format!(
                "Resets {}",
                at.with_timezone(&Local).format("%b %-d · %H:%M")
            )
        } else if mins >= 60 {
            format!("Resets in {}h {}m", mins / 60, mins % 60)
        } else {
            format!("Resets in {}m", mins.max(1))
        }
    }
}

#[derive(Debug, Default)]
pub struct Pool {
    pub name: String,
    pub meters: Vec<Meter>,
    pub models: Vec<String>,
}

#[derive(Debug)]
pub struct Reading {
    pub source: Option<&'static str>,
    pub plan: String,
    pub at: Stamp,
    pub pools: Vec<Pool>,
    pub note: String,
}

impl Reading {
    pub fn new(plan: String, pools: Vec<Pool>) -> Self {
        Self {
            source: None,
            plan,
            at: Utc::now(),
            pools,
            note: String::new(),
        }
    }
    pub fn stale(&self, now: Stamp) -> bool {
        (now - self.at).num_minutes() >= 30
            || self
                .pools
                .iter()
                .flat_map(|p| &p.meters)
                .any(|m| m.reset.is_some_and(|t| t <= now))
    }
    pub fn age(&self, now: Stamp) -> String {
        match (now - self.at).num_minutes() {
            ..=0 => "Just now".into(),
            m @ 1..60 => format!("{m}m ago"),
            m @ 60..1440 => format!("{}h {}m ago", m / 60, m % 60),
            m => format!("{}d ago", m / 1440),
        }
    }
}

pub fn date(v: &Value) -> Option<Stamp> {
    v.as_str()?.parse().ok()
}

pub fn title(value: &Value) -> String {
    value
        .as_str()
        .unwrap_or("")
        .split(['_', '-'])
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut chars = s.chars();
            format!("{}{}", chars.next().unwrap().to_uppercase(), chars.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_and_sample_age_affect_freshness() {
        let at = Stamp::from_timestamp(1800000000, 0).unwrap();
        let mut data = Reading::new(String::new(), vec![Pool::default()]);
        data.at = at;
        assert!(!data.stale(at));
        assert!(data.stale(at + chrono::Duration::minutes(30)));
        let meter = Meter::new("Weekly", 0., Some(at)).unwrap();
        assert_eq!(meter.reset_text(at), "Reset passed");
        data.pools[0].meters.push(meter);
        assert!(data.stale(at));
    }

    #[test]
    fn never_round_small_balances_to_empty_or_full() {
        assert_eq!(Meter::new("", 0.001, None).unwrap().percent(), "<0.1%");
        assert_eq!(Meter::new("", 99.99, None).unwrap().percent(), ">99.9%");
        assert!(Meter::new("", 101., None).is_none());
    }
}
