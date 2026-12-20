# Agent Usage

**Download the latest release** · [Windows x64 (.exe)](https://github.com/webprofusion/agent-usage/releases/latest/download/Agent-Usage-windows-x64-setup.exe) · [macOS universal (.pkg)](https://github.com/webprofusion/agent-usage/releases/latest/download/Agent-Usage-macos-universal.pkg) · [Linux x64 (.deb)](https://github.com/webprofusion/agent-usage/releases/latest/download/Agent-Usage-linux-x64.deb) · [Linux x64 (.tar.gz)](https://github.com/webprofusion/agent-usage/releases/latest/download/Agent-Usage-linux-x64.tar.gz)

A Rust and [GPUI](https://gpui.rs/docs/) tray app for Windows, macOS and Linux. Compare the percentage **remaining** in each usage window before starting work. A large five-hour balance can still be limited by the weekly allowance. Percentages across services represent different amounts of work.

![Agent Usage on Windows showing remaining quotas and reset times for Codex, Claude, Copilot and Antigravity](docs/agent-usage.png)

## Install and update

See [what changed in each version](CHANGELOG.md) and download the package for your system from [GitHub Releases](https://github.com/webprofusion/agent-usage/releases). Quit the running agent from its tray menu before upgrading.

| System | Package | Installation |
| --- | --- | --- |
| Windows x64 | `windows-x64-setup.exe` | Installs for the current user with a Start menu shortcut and optional desktop shortcut and tray startup. Remove it from Installed apps. |
| macOS 13+ | `macos-universal.pkg` | Installs Agent Usage in Applications. One package includes Apple silicon and Intel binaries. |
| Linux x64 | `linux-x64.deb` or `linux-x64.tar.gz` | The Debian package includes a desktop launcher. The archive contains the executable and needs the system libraries. Release builds target Ubuntu 24.04. Use an X11 or Wayland session with Vulkan and a StatusNotifierItem tray host. |

The Windows and macOS installers are unsigned. The Mac app uses an ad hoc signature and is not notarized. Releases include `SHA256SUMS.txt` for integrity checks.

The app checks [GitHub's public releases API](https://docs.github.com/en/rest/releases/releases#list-releases) on startup and every 24 hours. Use **Check for updates** in the tray or click the update status beside the version in the dashboard. A newer stable version opens its GitHub release page when selected. Installation is manual. The check sends no account data or GitHub credentials.

## Run from a Windows build

The first command opens the dashboard or brings the running copy forward, even if you closed it to the tray. The second starts the app in the tray and leaves an existing instance undisturbed.

```powershell
.\target\release\agent-usage.exe
.\target\release\agent-usage.exe --tray
```

- Left-click the three bars in the tray or menu bar to show the dashboard. The same icon appears on the Windows taskbar while the dashboard is open or minimized. Closing the window leaves the agent running in the tray.
- Hover for remaining percentages. The short Windows tooltip prioritizes limit warnings, then Claude. Right-click for the full breakdown by provider and model group, plus Show, Refresh and Quit.
- **100% used** means a quota is exhausted. When a shared limit such as the weekly allowance runs out, the five-hour session shows **Blocked** in place of its unused balance. Check the exhausted limit for its reset time. A model-specific limit affects only that model, and separate model groups remain independent.
- Click a provider for models and the source timestamp. Scroll to see additional groups. Clock times show your local UTC offset at the displayed instant. Countdowns use elapsed time across daylight-saving changes. A Copilot reset supplied as a date alone is interpreted as midnight UTC.
- Each provider refreshes every five minutes, with two-minute retries for old or missing readings. A known reset triggers a check on the next 30-second tick. Refresh immediately checks any providers that are idle.
- Grey bars mark old or offline readings. The agent keeps the last successful result in memory if a check fails. It flags samples at 30 minutes and hides percentages once a known reset has passed.
- Quit from the window or tray to stop polling. The app leaves login startup settings alone.

## Data sources and setup

With the corresponding CLIs installed and signed in, the desktop apps can stay closed. Each reader uses the provider's own client. Different tools may be signed in to different accounts.

### Connect Claude

If Claude Code already uses your subscription, the dashboard checks it automatically. If Claude Code uses API billing, select **Connect Claude** on the Claude row. Complete the browser sign-in to the Claude subscription within three minutes. The app checks again when sign-in finishes.

Claude Code handles authentication using a [separate configuration directory](https://code.claude.com/docs/en/settings) at `~/.agent-usage/claude`. This leaves the normal CLI profile in place. Closing the browser before completion does not enable the new profile. If the login cannot start, check that a recent native Claude Code CLI is installed and the default browser can open.

### Provider checks

| Provider | Usage and plan | Model information |
| --- | --- | --- |
| ChatGPT / Codex | Starts a short-lived Codex app server and requests [account/rateLimits/read](https://developers.openai.com/codex/app-server/). Reads the plan, window durations, used percentages and reset times. | Visible models in the local Codex cache. |
| Claude | Uses Claude Code's read-only `get_usage` request, with transcript analysis disabled, to fetch subscription windows and reset times. If unavailable, shows a timestamped Claude Desktop sample. | Main models from Claude Code's catalog plus any model-specific limits in the live response. |
| GitHub Copilot | Requires GitHub CLI signed in to github.com. Runs `gh api --hostname github.com /copilot_internal/user` for the plan and monthly premium snapshot. Distinguishes AI credits from premium requests. Some organization seats have no personal quota. | Recent model selections from the first metadata record of up to 12 Copilot CLI sessions. These are historical choices. The billing endpoint gives no model catalog. |
| Google Antigravity | Uses the running desktop service for plan and quota details when available. Otherwise uses the [standalone CLI quota command](https://antigravity.google/docs/cli/commands/usage/) with `agy` 1.5.20 or later. The CLI may omit the plan name. | Separate model groups with a per-model fallback. Compare with [Settings → Models](https://antigravity.google/docs/settings/). |

### Local interfaces

- Codex prefers the Windows Store package or macOS application over the CLI. Set `AGENT_USAGE_CODEX` to the absolute path of a current executable to override detection. The model cache lives under `CODEX_HOME` or `~/.codex`. The dashboard never sends an inference prompt.
- Claude Desktop stores `Claude/plan-usage-history.json` under roaming application data on Windows and Application Support on macOS. Fallback samples use millisecond timestamps, `fh` for five-hour usage and `sd` for seven-day usage. They contain no exact reset times. Rereading a sample preserves its age. Only matching organization metadata is used to label a desktop sample.
- Copilot uses `~/.copilot/session-state` for model metadata. The GitHub CLI handles authentication. Check `gh auth status` if unavailable.
- Antigravity publishes hub records under `~/.gemini/antigravity/daemon`. The reader checks the running process and executable path and sends the local CSRF header only to IPv4 loopback with proxies and redirects disabled.
- Claude's history format, GitHub's internal endpoint and Antigravity's local interface can change. Model caches can outlive an account switch. The app keeps no database, saves no credentials and does not upload usage to a separate service.

## Build and test

Install stable Rust and the [GPUI platform dependencies](https://gpui.rs/docs/installation/). Windows requires MSVC C++ tools and the Windows SDK. macOS requires Xcode. Linux needs the [X11 and Wayland development libraries](https://gpui.rs/docs/platforms/linux/) and OpenSSL headers. Build on the target OS.

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
cargo run --release --locked -- --tray
```

Default tests use synthetic payloads and require no accounts. To separately check the installed Antigravity CLI and Claude reader, run `cargo test --locked installed_client -- --ignored --nocapture`. The Claude check reports which source succeeded. To test the public update endpoint, run `cargo test --locked github_api -- --ignored --nocapture`.

## Create a release

1. Set the package version in `Cargo.toml` to a stable `X.Y.Z` value. Run `cargo check` to refresh `Cargo.lock`. Summarize user-facing changes in [CHANGELOG.md](CHANGELOG.md) and include all three files in the change to `main`.
2. In GitHub Actions, select [Release](.github/workflows/release.yml) and **Run workflow**. Select `main` and enter that version without a leading `v`. From PowerShell with GitHub CLI you can also run `gh workflow run release.yml --ref main -f version=0.1.0` for version 0.1.0.
3. The workflow rejects mismatches and existing tags, runs native tests, and builds all four packages. Once all jobs succeed, it creates `vX.Y.Z` at the selected commit and publishes the packages, SHA-256 checksums and generated release notes. Only the publishing job receives write access. No personal access token is needed.

To build the Windows installer locally, put Inno Setup 6's `ISCC.exe` on PATH and run `.\packaging\windows.ps1`. The [macOS](packaging/macos.sh) and [Linux](packaging/linux.sh) scripts use the prerequisites listed in the workflow. All package outputs go to `dist`.
