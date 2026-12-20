# Agent Usage changelog

## [0.1.2](https://github.com/webprofusion/agent-usage/releases/tag/v0.1.2) · 20 December 2026

- The dashboard and tray now flag exhausted quotas as **100% used**. When a weekly or other shared limit runs out, the five-hour session shows **Blocked** in place of its unused balance.
- Limits on individual models affect only those models. The Windows tray tooltip puts warnings first, even if the affected model group is last on the dashboard.
- Reset dates, sample timestamps and the last check now show the local UTC offset for each event. Short countdowns round up to the next minute.
- Copilot now keeps the exact reset time when GitHub supplies a timestamp in its fallback date field. After a reset, the previous credit or request balance disappears while the app checks for new data.

## [0.1.1](https://github.com/webprofusion/agent-usage/releases/tag/v0.1.1) · 18 December 2026

- Opening Agent Usage again brings the existing dashboard forward, even after you close it to the tray. Starting in tray mode leaves a running copy undisturbed.

## [0.1.0](https://github.com/webprofusion/agent-usage/releases/tag/v0.1.0) · 18 December 2026

- First release for Windows, macOS and Linux. Compare remaining usage and reset times for Codex, Claude, GitHub Copilot and Google Antigravity in one dashboard.
- Check balances from the tray, refresh on demand and see when readings are old or offline. The app also checks for updates automatically.
