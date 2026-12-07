<div align="center">

<img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/icon.png" width="96" alt="Original T3Notch icon">

# T3Notch for Windows

**Your agents, under the notch.**

A Windows-only rewrite of [T3Notch](https://github.com/zortos293/T3Notch) for [T3 Code](https://github.com/pingdotgg/t3code). Monitor coding agents, follow their progress, and respond to requests from a dynamic desktop notch.

![Windows](https://img.shields.io/badge/Windows-x64-0078D4?logo=windows)
![Rust](https://img.shields.io/badge/Rust-000000?logo=rust)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri)
![Version](https://img.shields.io/badge/version-1.0.0--rc.2-orange)
![Status](https://img.shields.io/badge/status-release%20candidate-orange)
![Tests](https://img.shields.io/badge/regression%20tests-56%20passed-brightgreen)
[![Windows CI](https://github.com/Boom1053/T3Notch/actions/workflows/windows-ci.yml/badge.svg)](https://github.com/Boom1053/T3Notch/actions/workflows/windows-ci.yml)

</div>

> **Current version: 1.0.0-rc.2 | Status: Release candidate.** Built and tested on Windows 11 x64. The visual and animation overhaul is implemented, and the local updater-signed installer passed integrity, download, install and uninstall checks. Stable 1.0 is not yet certified.

| Build / release status | Result |
| --- | --- |
| Latest version | 1.0.0-rc.2 |
| Local Windows x64 build | Passed |
| Regression tests | 56 passed (28 JavaScript + 28 Rust test cases; optional integration cases require activation) |
| Browser-based visual smoke test and native clipping | Passed |
| Updater-signed RC2 installer | Built; signature and tamper rejection verified |
| GitHub CI | [RC2 workflow status](https://github.com/Boom1053/T3Notch/actions/runs/47807690787) |
| Public GitHub Release | Not published |

## Download

- [Windows builds on GitHub Actions](https://github.com/Boom1053/T3Notch/actions/workflows/windows-ci.yml) — open the latest successful run and download the **T3Notch-Windows-x64** artifact. GitHub sign-in is required; artifacts expire.
- [RC2 build and artifacts](https://github.com/Boom1053/T3Notch/actions/runs/47807690787) - current release candidate; download once the workflow succeeds.
- [Download previous RC1 CI artifact](https://github.com/Boom1053/T3Notch/actions/runs/47804022263/artifacts/16053091435) - verified successful build; GitHub sign-in required.
- [GitHub Releases](https://github.com/Boom1053/T3Notch/releases) — no public Windows release has been published as of this README update.

The CI download is a ZIP containing the Windows build. Extract it before running the setup executable. CI installers are not Authenticode-signed; Windows may display a publisher warning. Verify the source before installing.

## Getting started

1. Install and start T3 Code on your Windows machine.
2. Download the Windows x64 build, extract the archive, and run the setup executable.
3. Launch T3Notch. It discovers the local T3 Code runtime and displays agent activity.
4. Hover over the notch to expand it. Use the system tray to open Settings or show the notch.
5. In Settings, add remote machines using a T3 Code pairing link or code. T3 Connect account sign-in supports machine discovery; cloud relay connections require additional provider authorization.

## Features

- Dynamic notch with collapsed and expanded states, spring transitions and reduced-motion support.
- Live agent status, provider/model indicators, elapsed time, activity, tasks and context usage.
- Multiple agents organized by machine and project, with attention notifications and completion review.
- Approval and question controls with validation, and agent interruption.
- Local and direct remote T3 Code connections, credential renewal and reconnect backoff.
- T3 Connect browser-based sign-in and linked-machine discovery.
- Merge notifications, celebrations, confetti and walkthrough previews.
- Native Windows settings, system tray, display selection and launch at login.
- DPAPI-protected credentials, NSIS installation and signed updater infrastructure.

## Preview

<sub>Original macOS screenshots from upstream, provided as design references for the Windows port. Click any image to enlarge.</sub>

| Live activity | Multiple agents | Questions |
| :---: | :---: | :---: |
| <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/notch.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/notch.png" width="220" alt="Expanded notch"></a> | <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/agents.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/agents.png" width="220" alt="Agent cards"></a> | <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/question.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/question.png" width="220" alt="Pending question"></a> |

<details>
<summary>More screenshots (6)</summary>

| Collapsed notch | Finished agent | Merge celebration |
| :---: | :---: | :---: |
| <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/pill.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/pill.png" width="220" alt="Collapsed notch"></a> | <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/done.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/done.png" width="220" alt="Finished agent"></a> | <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/merged.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/merged.png" width="220" alt="Merge celebration"></a> |

| Settings | Quick Start | Connection check |
| :---: | :---: | :---: |
| <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/settings.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/settings.png" width="220" alt="Settings"></a> | <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/quickstart.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/quickstart.png" width="220" alt="Quick Start"></a> | <a href="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/quickstart-check.png"><img src="https://raw.githubusercontent.com/zortos293/T3Notch/f334abd225cd872b87b72a351800bc06ba064a7d/docs/quickstart-check.png" width="220" alt="Connection check"></a> |

</details>

## Compatibility

| Platform | Status |
| --- | --- |
| Windows 11 x64 | Primary tested platform |
| Windows 10 x64 | Targeted; runtime testing deferred |
| Windows Server 2025 x64 (Desktop Experience) | Targeted; runtime testing deferred |

Requires an interactive Windows desktop and WebView2. Server Core and Session 0 services are not supported by the overlay.

## Release candidate verification

| Check | Result |
| --- | --- |
| Regression suite | 56 test cases passed in the release candidate run; optional integration checks require explicit activation |
| Local connection and direct remote RPC | Verified on Windows 11 |
| Remote credential renewal | Verified against an isolated T3 Code server |
| Agent interruption | Server confirmed interruption in an isolated run |
| Signed updater download and tamper rejection | Verified with RC2 in a private loopback test |
| Installation, upgrade and uninstall | RC2 install/uninstall passed; earlier v0.7.0 to v0.9.0 upgrade passed; encrypted credentials preserved |
| T3 Connect account sign-in and discovery | Verified |
| Cloud relay pairing | Blocked by the provider's separate audience-bound JWT requirement |
| Live approval and question responses | Not fully verified; isolated question test did not emit a request |
| Visual and animation parity | Source-aligned notch geometry, card dimensions, spring transitions, task/prompt animations, celebrations and native clipping verified. Exact Mac pixel comparison, substitute Windows fonts and Grok icon remain outstanding. |
| Public update installation and relaunch | Pending |

Windows 10 and Server 2025 runtime verification are the final compatibility stage. See the [changelog](CHANGELOG.md) for earlier milestones.

## Build from source

Install Node.js, the Rust MSVC toolchain, Visual Studio C++ Build Tools and WebView2. Then run:

```powershell
git clone https://github.com/Boom1053/T3Notch.git
cd T3Notch
npm ci
npm run check
node --test Tests/windows.test.cjs
node Tests/visual-smoke.cjs
npm test
npm run build
```

The x64 NSIS installer is generated under:

```text
src-tauri/target/release/bundle/nsis/
```

For local development, use `npm run dev`.

## T3 Connect

Open **Settings > T3 Connect > Sign in with T3 Connect** and approve the browser authorization. The application stores its own account credentials using Windows DPAPI. It does not import another application's saved credentials.

Account authorization enables machine discovery. Production relay connections additionally require a provider-issued T3 relay session JWT. An authorized temporary token can be supplied through the advanced relay controls; direct pairing remains available independently. Signing out removes relay paths while preserving direct machine profiles.

Custom deployments can override the public provider configuration through T3CODE_CLERK_PUBLISHABLE_KEY, T3CODE_CLERK_CLI_OAUTH_CLIENT_ID, T3CODE_CLERK_JWT_TEMPLATE and T3CODE_RELAY_URL.

## Releases and security

Windows releases use the `windows-v` tag prefix and are designed to include an installer, updater signature, SHA-256 checksum and latest.json. The signing workflow requires the repository's authorized updater key and password. The key is never committed. Updater signatures are distinct from Windows Authenticode signatures.

## Upstream and attribution

Original project: [zortos293/T3Notch](https://github.com/zortos293/T3Notch). Reference baseline: [f334abd](https://github.com/zortos293/T3Notch/commit/f334abd225cd872b87b72a351800bc06ba064a7d).

This independent Windows-only rewrite is not affiliated with or endorsed by T3 Code. The macOS application is not maintained in this fork. The upstream repository has no declared license at the recorded baseline; redistribution of upstream code or assets requires appropriate permission outside GitHub's permitted fork functionality.

Upstream changes are reviewed and adapted for Windows rather than merging the macOS implementation.
