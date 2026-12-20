use chrono::{DateTime, Local, TimeZone, Utc};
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

#[derive(Debug, PartialEq, Eq)]
pub enum Quota {
    Session,
    Daily,
    Weekly,
    Monthly,
    Other(String),
    Model(String),
}

impl Quota {
    pub fn label(&self) -> &str {
        match self {
            Self::Session => "5 hours",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
            Self::Other(name) | Self::Model(name) => name,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterState {
    Available,
    Exhausted,
    Blocked,
    Reset,
}

#[derive(Debug)]
pub struct Meter {
    pub quota: Quota,
    pub left: f64,
    pub reset: Option<Stamp>,
}

impl Meter {
    pub fn new(quota: Quota, left: f64, reset: Option<Stamp>) -> Option<Self> {
        (0.0..=100.0)
            .contains(&left)
            .then_some(Self { quota, left, reset })
    }

    pub fn expired(&self, now: Stamp) -> bool {
        self.reset.is_some_and(|at| at <= now)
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
        self.reset_text_in(now, &Local)
    }

    fn reset_text_in(&self, now: Stamp, zone: &impl TimeZone) -> String {
        let Some(at) = self.reset else {
            return String::new();
        };
        if at <= now {
            return "Reset passed".into();
        }
        let remaining = at - now;
        // Round up even when only a fraction of a second remains in a minute.
        let mins = (remaining - chrono::Duration::nanoseconds(1)).num_minutes() + 1;
        if remaining >= chrono::Duration::days(1) {
            let local = at.with_timezone(zone).fixed_offset();
            format!("Resets {}", local.format("%b %-d, %H:%M UTC%:z"))
        } else if mins >= 60 {
            format!("Resets in {}h {}m", mins / 60, mins % 60)
        } else {
            format!("Resets in {mins}m")
        }
    }
}

#[derive(Debug, Default)]
pub struct Pool {
    pub name: String,
    pub meters: Vec<Meter>,
    pub models: Vec<String>,
    pub limit_reached: bool,
}

impl Pool {
    pub fn state(&self, meter: &Meter, now: Stamp) -> MeterState {
        if meter.expired(now) {
            MeterState::Reset
        } else if meter.left == 0. {
            MeterState::Exhausted
        } else if meter.quota == Quota::Session
            && (self.account_blocked(now)
                || self.meters.iter().any(|m| {
                    !matches!(m.quota, Quota::Model(_)) && m.left == 0. && !m.expired(now)
                }))
        {
            MeterState::Blocked
        } else {
            MeterState::Available
        }
    }

    pub fn account_blocked(&self, now: Stamp) -> bool {
        self.limit_reached && !self.meters.iter().any(|m| m.expired(now))
    }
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
                .any(|m| m.expired(now))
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
    use chrono::{Duration, FixedOffset};

    #[test]
    fn reset_uses_the_local_date_and_offset_at_the_reset_instant() {
        let at = date(&Value::from("2027-01-01T05:30:00+05:30")).unwrap();
        assert_eq!(at, "2027-01-01T00:00:00Z".parse::<Stamp>().unwrap());
        let now = at - Duration::days(2);
        let m = Meter::new(Quota::Weekly, 0., Some(at)).unwrap();
        let perth = FixedOffset::east_opt(8 * 3600).unwrap();
        let west = FixedOffset::west_opt(3 * 3600 + 1800).unwrap();
        assert_eq!(
            m.reset_text_in(now, &perth),
            "Resets Jan 1, 08:00 UTC+08:00"
        );
        assert_eq!(
            m.reset_text_in(now, &west),
            "Resets Dec 31, 20:30 UTC-03:30"
        );
    }

    #[test]
    fn countdown_uses_elapsed_time_across_a_repeated_hour() {
        let now = date(&Value::from("2026-11-01T01:30:00-04:00")).unwrap();
        let at = date(&Value::from("2026-11-01T01:30:00-05:00")).unwrap();
        let m = Meter::new(Quota::Weekly, 0., Some(at)).unwrap();
        assert_eq!(m.reset_text(now), "Resets in 1h 0m");
        assert_eq!(
            m.reset_text(now - Duration::milliseconds(1)),
            "Resets in 1h 1m"
        );
        assert_eq!(m.reset_text(at - Duration::milliseconds(1)), "Resets in 1m");
        assert_eq!(m.reset_text(at), "Reset passed");
    }

    #[test]
    fn only_active_shared_limits_block_a_positive_session_balance() {
        let now = Utc::now();
        for quota in [Quota::Daily, Quota::Weekly, Quota::Monthly] {
            let reset = now + Duration::hours(1);
            let mut pool = Pool {
                meters: vec![
                    Meter::new(quota, 0., Some(reset)).unwrap(),
                    Meter::new(Quota::Session, 95., None).unwrap(),
                ],
                ..Default::default()
            };
            assert_eq!(pool.state(&pool.meters[0], now), MeterState::Exhausted);
            assert_eq!(pool.state(&pool.meters[1], now), MeterState::Blocked);
            assert_eq!(pool.state(&pool.meters[0], reset), MeterState::Reset);
            assert_eq!(pool.state(&pool.meters[1], reset), MeterState::Available);
            pool.meters[0].left = 0.001;
            assert_eq!(pool.state(&pool.meters[1], now), MeterState::Available);
        }
    }

    #[test]
    fn reset_and_sample_age_affect_freshness() {
        let at = Stamp::from_timestamp(1800000000, 0).unwrap();
        let mut data = Reading::new(String::new(), vec![Pool::default()]);
        data.at = at;
        assert!(!data.stale(at));
        assert!(data.stale(at + chrono::Duration::minutes(30)));
        let meter = Meter::new(Quota::Weekly, 0., Some(at)).unwrap();
        assert_eq!(meter.reset_text(at), "Reset passed");
        data.pools[0].meters.push(meter);
        assert!(data.stale(at));
    }

    #[test]
    fn never_round_small_balances_to_empty_or_full() {
        assert_eq!(
            Meter::new(Quota::Weekly, 0.001, None).unwrap().percent(),
            "<0.1%"
        );
        assert_eq!(
            Meter::new(Quota::Weekly, 99.99, None).unwrap().percent(),
            ">99.9%"
        );
        assert!(Meter::new(Quota::Weekly, 101., None).is_none());
    }
}
