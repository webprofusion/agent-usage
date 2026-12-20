#[path = "icons.rs"]
mod icons;

use crate::{
    Event,
    usage::{ALL, MeterState, Pool, Provider, Quota, Reading, Stamp},
};
use async_channel::Sender;
use chrono::{Local, Utc};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px, relative, rgb, svg};

const BG: u32 = 0x101418;
const CARD: u32 = 0x191f25;
const BORDER: u32 = 0x2c343e;
const TEXT: u32 = 0xf0f4f8;
const MUTED: u32 = 0xa0aebc;
const GREEN: u32 = 0x61dbb8;
const AMBER: u32 = 0xf4bc68;
const RED: u32 = 0xff827d;

fn row() -> Div {
    div().flex().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn label(text: impl Into<gpui::SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .text_color(rgb(color))
        .child(text.into())
}
fn dot(color: u32) -> Div {
    div().rounded_full().size(px(7.)).bg(rgb(color))
}

struct Entry {
    provider: Provider,
    data: Option<Reading>,
    pending: bool,
    failed: bool,
    open: bool,
    attempted: Option<Stamp>,
}

struct Summary {
    text: String,
    warning: bool,
}

impl Entry {
    fn summary(&self, now: Stamp, compact: bool) -> Vec<Summary> {
        let name = self.provider.name();
        let status = |message: &str| {
            vec![Summary {
                text: format!("{name}  {message}"),
                warning: false,
            }]
        };
        let Some(data) = self.data.as_ref() else {
            return status(if self.pending {
                "Checking"
            } else {
                "Unavailable"
            });
        };
        if self.failed {
            return status("Offline");
        }
        let age = if data.stale(now) {
            format!(" (old · {})", data.age(now))
        } else {
            String::new()
        };
        let mut lines = vec![];
        for pool in &data.pools {
            let group = if pool.name.is_empty() {
                name.to_owned()
            } else if compact && self.provider == Provider::Antigravity {
                match pool.name.as_str() {
                    "Gemini Models" => "Gemini".into(),
                    "Claude and GPT models" => "AG Claude/GPT".into(),
                    _ => pool.name.clone(),
                }
            } else {
                format!("{name} · {}", pool.name)
            };
            let mut windows = Vec::new();
            for meter in &pool.meters {
                let label = match (&meter.quota, compact) {
                    (Quota::Session, false) => "session",
                    (Quota::Weekly, false) => "week",
                    (Quota::Monthly, false) => "month",
                    (Quota::Daily, false) => "day",
                    (Quota::Session, true) => "5h",
                    (Quota::Weekly, true) => "wk",
                    (Quota::Monthly, true) => "mo",
                    (q, _) => q.label(),
                };
                let state = pool.state(meter, now);
                let text = match state {
                    MeterState::Reset => format!("{label} reset"),
                    MeterState::Exhausted => format!("{label} 100% used"),
                    MeterState::Blocked => format!("{label} blocked"),
                    MeterState::Available if compact => format!("{} {label}", meter.percent()),
                    MeterState::Available => format!("{} {label} remaining", meter.percent()),
                };
                windows.push(Summary {
                    text,
                    warning: matches!(state, MeterState::Blocked | MeterState::Exhausted),
                });
            }
            if pool.account_blocked(now) {
                windows.push(Summary {
                    text: "Account limit reached".into(),
                    warning: true,
                });
            }
            if windows.is_empty() {
                windows.push(Summary {
                    text: data.note.clone(),
                    warning: false,
                });
            }
            for pair in windows.chunks(2) {
                let mut text = format!("{group}{age}  {}", pair[0].text);
                if let Some(second) = pair.get(1) {
                    text.push_str(if compact { "  " } else { ":  " });
                    text.push_str(&second.text);
                }
                lines.push(Summary {
                    text,
                    warning: pair.iter().any(|w| w.warning),
                });
            }
        }
        lines
    }

    fn due(&self, now: Stamp) -> bool {
        let Some(last) = self.attempted else {
            return true;
        };
        let elapsed = (now - last).num_seconds();
        if !(0..300).contains(&elapsed) {
            return true;
        }
        let Some(data) = &self.data else {
            return elapsed >= 120;
        };
        if data
            .pools
            .iter()
            .flat_map(|p| &p.meters)
            .any(|m| m.reset.is_some_and(|r| r > last && r <= now))
        {
            return true;
        }
        (self.failed || data.stale(now)) && elapsed >= 120
    }
}

pub struct Dashboard {
    pub update_status: crate::updates::Status,
    rows: [Entry; 4],
    tx: Sender<Event>,
    tray: bool,
    checked: Option<Stamp>,
    connecting: bool,
    login_failed: bool,
}

impl Dashboard {
    pub fn new(tx: Sender<Event>, tray: bool) -> Self {
        Self {
            update_status: crate::updates::Status::Idle,
            rows: ALL.map(|provider| Entry {
                provider,
                data: None,
                pending: false,
                failed: false,
                open: false,
                attempted: None,
            }),
            tx,
            tray,
            checked: None,
            connecting: false,
            login_failed: false,
        }
    }
    pub fn loading(&self) -> bool {
        self.rows.iter().any(|r| r.pending)
    }
    pub fn refresh(&mut self, force: bool, now: Stamp) -> Vec<Provider> {
        let mut work = Vec::new();
        for entry in &mut self.rows {
            if entry.pending
                || (entry.provider == Provider::Claude && self.connecting)
                || (!force && !entry.due(now))
            {
                continue;
            }
            entry.attempted = Some(now);
            entry.pending = true;
            work.push(entry.provider);
        }
        if !work.is_empty() {
            self.checked = Some(now);
        }
        work
    }
    pub fn end_login(&mut self, success: bool) {
        self.connecting = false;
        self.login_failed = !success;
        self.rows[Provider::Claude as usize].attempted = None;
    }
    pub fn received(&mut self, p: Provider, data: Option<Reading>) {
        let entry = &mut self.rows[p as usize];
        entry.pending = false;
        if let (Some(last), Some(next)) = (&entry.data, &data)
            && last.at > next.at
        {
            entry.failed = true;
            return;
        }
        entry.failed = data.is_none();
        if data.is_some() {
            entry.data = data;
        }
    }
    pub fn tray_lines(&self) -> Vec<String> {
        let now = Utc::now();
        self.rows
            .iter()
            .flat_map(|row| row.summary(now, false))
            .map(|line| line.text)
            .collect()
    }
    pub fn tooltip(&self) -> String {
        if !cfg!(windows) {
            return self.tray_lines().join("\n");
        }
        let now = Utc::now();
        let mut tip = String::new();
        // Windows NOTIFYICONDATA reserves one of the 128 UTF-16 units for NUL.
        // Prioritize a warning even when it belongs to a later model group.
        let mut lines = [
            Provider::Claude,
            Provider::Codex,
            Provider::Copilot,
            Provider::Antigravity,
        ]
        .into_iter()
        .filter_map(|p| {
            self.rows[p as usize]
                .summary(now, p != Provider::Claude)
                .into_iter()
                .min_by_key(|line| !line.warning)
        })
        .collect::<Vec<_>>();
        lines.sort_by_key(|line| !line.warning);
        for line in lines {
            if tip.encode_utf16().count()
                + usize::from(!tip.is_empty())
                + line.text.encode_utf16().count()
                <= 127
            {
                if !tip.is_empty() {
                    tip.push('\n')
                }
                tip.push_str(&line.text);
            }
        }
        tip
    }

    fn header(&self) -> impl IntoElement {
        let tx = self.tx.clone();
        let loading = self.loading();
        let status = if loading {
            "Checking providers…".into()
        } else {
            self.checked
                .map(|t| format!("Checked {}", t.with_timezone(&Local).format("%H:%M UTC%:z")))
                .unwrap_or_default()
        };
        row()
            .justify_between()
            .flex_none()
            .py(px(22.))
            .child(
                row()
                    .gap(px(13.))
                    .child(
                        svg()
                            .data(icons::BRAND)
                            .size(px(31.))
                            .text_color(rgb(GREEN)),
                    )
                    .child(label("Usage remaining", 25., TEXT).font_weight(FontWeight::SEMIBOLD)),
            )
            .child(
                row().gap(px(16.)).child(label(status, 13., MUTED)).child(
                    row()
                        .id("refresh")
                        .cursor_pointer()
                        .gap_2()
                        .px(px(14.))
                        .py(px(8.))
                        .border_1()
                        .border_color(rgb(0x394651))
                        .rounded(px(8.))
                        .bg(rgb(0x222b33))
                        .hover(|s| s.bg(rgb(0x30404a)))
                        .child(
                            svg()
                                .data(icons::REFRESH)
                                .size(px(17.))
                                .text_color(rgb(TEXT)),
                        )
                        .child(label("Refresh", 14., TEXT).font_weight(FontWeight::MEDIUM))
                        .on_click(move |_, _, _| {
                            let _ = tx.try_send(Event::Refresh);
                        }),
                ),
            )
    }

    fn card(&self, i: usize, now: Stamp, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entry = &self.rows[i];
        let p = entry.provider;
        let mut identity = col().gap(px(6.)).min_w_0();
        let mut title = row()
            .gap_2()
            .child(label(p.name(), 17., TEXT).font_weight(FontWeight::SEMIBOLD));
        let mut body = col().flex_1().min_w_0().gap(px(11.));
        let mut detail = col()
            .gap_2()
            .border_t_1()
            .border_color(rgb(BORDER))
            .pt(px(13.));
        if let Some(data) = &entry.data {
            if !data.plan.is_empty() {
                title = title.child(
                    label(data.plan.clone(), 12., 0xc6d1dd)
                        .font_weight(FontWeight::MEDIUM)
                        .px(px(7.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .bg(rgb(0x303944)),
                );
            }
            let mut preview = data.pools.iter().flat_map(|pool| &pool.models);
            let model = preview.next().cloned();
            let extra = preview.count();
            let mut caption = match model {
                Some(m) if extra > 0 => format!("{m}  +{extra}"),
                Some(m) => m,
                _ => data.source.unwrap_or(p.source()).to_string(),
            };
            if p == Provider::Copilot && !data.pools[0].models.is_empty() {
                caption = format!("Recent · {caption}");
            }
            let stale = data.stale(now);
            let (color, status) = if entry.failed {
                (RED, format!("Offline · {}", data.age(now)))
            } else if stale {
                (AMBER, format!("Old sample · {}", data.age(now)))
            } else if p == Provider::Claude && data.source.is_some() {
                (GREEN, format!("Sample · {}", data.age(now)))
            } else {
                (GREEN, data.age(now))
            };
            identity = identity
                .child(title)
                .child(label(caption, 13., MUTED).truncate().max_w(px(199.)))
                .child(row().gap(px(7.)).child(dot(color)).child(label(
                    status,
                    12.,
                    if color == GREEN { MUTED } else { color },
                )));
            detail = detail.child(label(
                format!(
                    "{}   ·   {}",
                    data.source.unwrap_or(p.source()),
                    data.at.with_timezone(&Local).format("%b %-d, %H:%M UTC%:z")
                ),
                13.,
                MUTED,
            ));
            if !data.note.is_empty() && p == Provider::Claude {
                detail = detail.child(label(data.note.clone(), 13., MUTED));
            }
            for pool in &data.pools {
                let mut group = col().gap(px(6.));
                if !pool.name.is_empty() {
                    group = group.child(
                        label(pool.name.clone(), 13., 0xcbd6e2).font_weight(FontWeight::SEMIBOLD),
                    );
                }
                body = body.child(group.child(meters(pool, now, stale || entry.failed)));
                if !pool.models.is_empty() {
                    let kind = match p {
                        Provider::Copilot => "Recent CLI selections",
                        Provider::Codex | Provider::Claude => "Cached models",
                        _ => pool.name.as_str(),
                    };
                    detail = detail.child(label(
                        format!("{kind}   ·   {}", pool.models.join("   /   ")),
                        14.,
                        TEXT,
                    ));
                }
            }
            if !data.note.is_empty()
                && p == Provider::Copilot
                && !data.pools[0].meters.iter().any(|m| m.expired(now))
            {
                body = body.child(label(data.note.clone(), 14., TEXT));
            }
        } else {
            identity = identity.child(title).child(label(
                if entry.pending {
                    "Checking…"
                } else {
                    "Unavailable"
                },
                13.,
                AMBER,
            ));
            body = body.child(label(
                if entry.pending {
                    "Reading usage…"
                } else {
                    p.help()
                },
                14.,
                MUTED,
            ));
            detail = detail.child(label(p.source(), 13., MUTED));
        }
        if p == Provider::Claude
            && (self.connecting
                || entry.failed
                || entry.data.as_ref().is_none_or(|d| d.source.is_some()))
        {
            let status = if self.connecting {
                "Finish signing in through Claude Code in your browser."
            } else if self.login_failed {
                "Sign-in failed. Check that Claude Code is installed and try again."
            } else {
                "Use a separate Claude Code profile for live subscription limits."
            };
            let mut controls = row().gap_3();
            if !self.connecting && !entry.pending {
                controls = controls.child(
                    label("Connect Claude", 14., GREEN)
                        .id("claude-login")
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(rgb(BG))
                        .hover(|s| s.bg(rgb(BORDER)))
                        .on_click(cx.listener(|ui, _, _, cx| {
                            cx.stop_propagation();
                            if ui.connecting {
                                return;
                            }
                            ui.connecting = true;
                            let tx = ui.tx.clone();
                            std::thread::spawn(move || {
                                let _ = tx.try_send(Event::ClaudeConnected(
                                    crate::providers::connect_claude().is_some(),
                                ));
                            });
                            cx.notify();
                        })),
                );
            }
            if !entry.pending {
                let hint = if self.connecting || self.login_failed {
                    status
                } else {
                    "Refresh live limits with a separate sign-in."
                };
                body = body.child(controls.child(label(hint, 12., MUTED)));
            }
            detail = detail.child(label(status, 13., MUTED));
        }
        col()
            .id(("provider", i))
            .cursor_pointer()
            .w_full()
            .flex_none()
            .px(px(20.))
            .py(px(14.))
            .gap(px(14.))
            .rounded(px(13.))
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(CARD))
            .hover(|s| s.border_color(rgb(0x4a5966)).bg(rgb(0x1e252c)))
            .child(
                row()
                    .gap(px(19.))
                    .child(
                        row()
                            .w(px(242.))
                            .flex_none()
                            .gap(px(13.))
                            .child(icons::mark(p))
                            .child(identity),
                    )
                    .child(body)
                    .child(
                        svg()
                            .data(if entry.open {
                                icons::DOWN
                            } else {
                                icons::RIGHT
                            })
                            .size(px(17.))
                            .text_color(rgb(MUTED)),
                    ),
            )
            .when(entry.open, |s| s.child(detail))
            .on_click(cx.listener(move |ui, _, _, cx| {
                ui.rows[i].open = !ui.rows[i].open;
                cx.notify();
            }))
    }
}

fn meters(pool: &Pool, now: Stamp, stale: bool) -> Div {
    let mut result = col().gap_3();
    for pair in pool.meters.chunks(2) {
        let mut line = row().gap(px(26.));
        for m in pair {
            let state = pool.state(m, now);
            let (balance, text_color) = match state {
                MeterState::Available => (m.percent(), TEXT),
                MeterState::Blocked => ("Blocked".into(), if stale { MUTED } else { RED }),
                MeterState::Exhausted => ("100% used".into(), if stale { MUTED } else { RED }),
                MeterState::Reset => ("—".into(), MUTED),
            };
            let color = if stale {
                0x91a1b5
            } else if m.left <= 10. {
                RED
            } else if m.left < 35. {
                AMBER
            } else {
                GREEN
            };
            let mut gauge = col()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(
                    row()
                        .justify_between()
                        .child(label(m.quota.label().to_owned(), 14., 0xd2dbe4))
                        .child(label(balance, 17., text_color).font_weight(FontWeight::SEMIBOLD)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(7.))
                        .bg(rgb(0x343f49))
                        .rounded_full()
                        .when(state == MeterState::Available, |s| {
                            s.child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(color))
                                    .w(relative(m.left as f32 / 100.)),
                            )
                        }),
                );
            if state != MeterState::Blocked && m.reset.is_some() {
                gauge = gauge.child(label(
                    m.reset_text(now),
                    12.,
                    if state == MeterState::Reset {
                        AMBER
                    } else {
                        MUTED
                    },
                ));
            }
            line = line.child(gauge);
        }
        result = result.child(line);
    }
    if pool.account_blocked(now) {
        result = result.child(label(
            "Account limit reached",
            14.,
            if stale { MUTED } else { RED },
        ));
    }
    result
}

impl Render for Dashboard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Utc::now();
        let tx = self.tx.clone();
        let updater = tx.clone();
        let url = self.update_status.release_url();
        let cards = (0..4).map(|i| self.card(i, now, cx)).collect::<Vec<_>>();
        col()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .px(px(25.))
            .text_size(px(14.))
            .child(self.header())
            .child(
                col()
                    .id("usage")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(px(11.))
                    .children(cards),
            )
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .py(px(12.))
                    .child(label(
                        if self.tray {
                            "Refreshes every 5 min   ·   Close to tray"
                        } else {
                            "Tray unavailable   ·   Close to quit"
                        },
                        12.,
                        MUTED,
                    ))
                    .child(
                        row()
                            .gap_2()
                            .child(label(concat!("v", env!("CARGO_PKG_VERSION")), 12., MUTED))
                            .child(
                                label(
                                    self.update_status.label(),
                                    13.,
                                    if url.is_some() { GREEN } else { MUTED },
                                )
                                .id("updates")
                                .cursor_pointer()
                                .py_1()
                                .hover(|s| s.text_color(rgb(TEXT)))
                                .on_click(move |_, _, cx| {
                                    if let Some(link) = &url {
                                        cx.open_url(link)
                                    } else {
                                        let _ = updater.try_send(Event::CheckUpdates);
                                    }
                                }),
                            ),
                    )
                    .child(
                        label("Quit", 13., MUTED)
                            .id("quit")
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .hover(|s| s.text_color(rgb(TEXT)))
                            .on_click(move |_, _, _| {
                                let _ = tx.try_send(Event::Quit);
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::Meter;
    use chrono::Duration;

    fn sample() -> Reading {
        let pool = Pool {
            meters: vec![
                Meter::new(Quota::Session, 24., None).unwrap(),
                Meter::new(Quota::Weekly, 65., None).unwrap(),
            ],
            ..Default::default()
        };
        Reading::new("Max".into(), vec![pool])
    }

    #[test]
    fn tray_prioritizes_an_exhausted_group_and_keeps_other_sessions_available() {
        let mut ui = Dashboard::new(async_channel::unbounded().0, true);
        for p in ALL {
            ui.received(p, Some(sample()));
        }
        let mut data = sample();
        data.pools[0].name = "Gemini Models".into();
        let mut blocked = sample().pools.remove(0);
        blocked.name = "Claude and GPT models".into();
        blocked.meters[0].left = 98.;
        blocked.meters[1].left = 0.;
        data.pools.push(blocked);
        ui.received(Provider::Antigravity, Some(data));
        let lines = ui.tray_lines().join("\n");
        assert!(lines.contains("Gemini Models  24% session remaining"));
        assert!(lines.contains("Claude and GPT models  session blocked:  week 100% used"));
        assert!(!lines.contains("98%"));
        let tip = ui.tooltip();
        assert!(tip.contains("100% used"));
        assert!(!tip.contains("98%"));
        if cfg!(windows) {
            assert!(tip.starts_with("AG Claude/GPT  5h blocked  wk 100% used"));
            assert!(tip.encode_utf16().count() <= 127);
        }
    }

    #[test]
    fn tray_retires_an_exhaustion_warning_at_reset() {
        let mut ui = Dashboard::new(async_channel::unbounded().0, true);
        let mut data = sample();
        let reset = data.at + Duration::minutes(2);
        data.pools[0].meters[1] = Meter::new(Quota::Weekly, 0., Some(reset)).unwrap();
        ui.received(Provider::Claude, Some(data));
        let entry = &ui.rows[Provider::Claude as usize];
        let before = entry.summary(reset - Duration::seconds(1), false);
        assert!(before[0].warning);
        assert!(!before[0].text.contains("24%"));
        let after = entry.summary(reset, false);
        assert!(!after[0].warning);
        assert!(after[0].text.contains("week reset"));
        assert!(after[0].text.contains("old"));
    }

    #[test]
    fn tray_uses_the_actual_window_and_fits_the_windows_limit() {
        let mut ui = Dashboard::new(async_channel::unbounded().0, true);
        for p in ALL {
            ui.received(p, Some(sample()));
        }
        let mut monthly = sample();
        monthly.pools[0].meters = vec![Meter::new(Quota::Monthly, 65., None).unwrap()];
        ui.received(Provider::Copilot, Some(monthly));
        let tip = ui.tooltip();
        assert!(tip.contains("Claude  24% session remaining:  65% week remaining"));
        assert!(
            ui.tray_lines()
                .iter()
                .any(|line| line.contains("65% month remaining"))
        );
        if cfg!(windows) {
            assert!(tip.encode_utf16().count() <= 127);
        }
    }

    #[test]
    fn schedule_handles_resets_failures_and_login_independently() {
        let mut ui = Dashboard::new(async_channel::unbounded().0, true);
        let now = Utc::now();
        ui.refresh(true, now);
        assert!(ui.refresh(true, now).is_empty());
        ui.received(Provider::Claude, Some(sample()));
        ui.received(Provider::Copilot, None);
        let mut reset = sample();
        reset.pools[0].meters[0].reset = Some(now + Duration::seconds(28));
        ui.received(Provider::Codex, Some(reset));
        assert_eq!(
            ui.refresh(false, now + Duration::seconds(30)),
            [Provider::Codex]
        );
        assert_eq!(
            ui.refresh(false, now + Duration::minutes(2)),
            [Provider::Copilot]
        );
        ui.end_login(true);
        assert_eq!(
            ui.refresh(false, now + Duration::minutes(2)),
            [Provider::Claude]
        );
    }

    #[test]
    fn stale_history_cannot_replace_newer_live_data() {
        let mut ui = Dashboard::new(async_channel::unbounded().0, true);
        let now = Utc::now();
        ui.refresh(true, now);
        let mut history = sample();
        history.at = now - Duration::hours(2);
        ui.received(Provider::Claude, Some(sample()));
        ui.received(Provider::Claude, Some(history));
        assert!(ui.rows[Provider::Claude as usize].data.as_ref().unwrap().at >= now);
        assert_eq!(
            ui.refresh(false, now + Duration::minutes(2)),
            [Provider::Claude]
        );
    }

    #[test]
    fn failed_refresh_keeps_and_marks_last_reading() {
        let mut ui = Dashboard::new(async_channel::unbounded().0, true);
        ui.refresh(true, Utc::now());
        for p in ALL {
            ui.received(p, Some(Reading::new("Plus".into(), vec![Pool::default()])))
        }
        assert!(!ui.loading());
        ui.refresh(true, Utc::now());
        ui.received(Provider::Codex, None);
        assert!(ui.rows[0].failed);
        assert_eq!(ui.rows[0].data.as_ref().unwrap().plan, "Plus");
        assert!(ui.tooltip().contains("Offline"));
    }
}
