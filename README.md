# T3Notch for Windows

**Your agents, under the notch.**

A Windows-only fork of [T3Notch](https://github.com/zortos293/T3Notch), bringing the original dynamic notch experience for [T3 Code](https://github.com/pingdotgg/t3code) to Windows desktops and dedicated servers.

![Windows](https://img.shields.io/badge/Windows-x64-0078D4?logo=windows)
![Rust](https://img.shields.io/badge/Rust-000000?logo=rust)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri)
![Status](https://img.shields.io/badge/status-in%20development-orange)

## Project status

The Windows rewrite is in development. This project targets Windows exclusively and will not maintain the original macOS application. Inherited source files are reference material until the Windows implementation replaces them. No Windows installer is available yet.

## Target platforms

- Windows Server 2025 with Desktop Experience (x64)
- Windows 11 (x64)
- Windows Server 2022 and Windows 10 (compatibility to be tested)
- Interactive local desktop and Remote Desktop sessions

## Feature parity goals

- Original notch shape, layout, colors, typography and animations
- Collapsed pill, hover expansion and attention states
- Live provider/model, activity feed, task list and elapsed time
- Multiple agents grouped by machine and project
- Approval and question responses, interruption and completion review
- Local and remote T3 Code connections and secure credentials
- Completion celebrations and merge notifications
- Settings, onboarding, display selection and startup at login
- Windows installers and signed release updates

## Architecture

The target is Rust with Tauri 2, WebView2 and native Win32 window handling where required. The application will use T3 Code's existing orchestration HTTP API and Windows credential protection.

The overlay requires an interactive Windows session, not Server Core or a Session 0 service.

## Installation

Windows builds are not yet available. Future installers and portable builds, if provided, will be published through [GitHub Releases](https://github.com/Boom1053/T3Notch/releases). Inherited macOS release tags are not Windows releases.

## Upstream tracking

Original project: [zortos293/T3Notch](https://github.com/zortos293/T3Notch).

Reference baseline: [f334abd225cd872b87b72a351800bc06ba064a7d](https://github.com/zortos293/T3Notch/commit/f334abd225cd872b87b72a351800bc06ba064a7d).

To check for upstream changes locally:

```powershell
git remote add upstream https://github.com/zortos293/T3Notch.git
git fetch upstream --no-tags
git log --oneline f334abd225cd872b87b72a351800bc06ba064a7d..upstream/main
```

Skip the first command if the upstream remote already exists. Review and adapt changes for Windows rather than merging the macOS implementation into this fork.

## Attribution

Original T3Notch by zortos293. This independent Windows project is not affiliated with or endorsed by T3 Code. The upstream repository has no declared license at the recorded baseline; redistribution of its code or assets requires appropriate permission outside GitHub's permitted fork functionality.
