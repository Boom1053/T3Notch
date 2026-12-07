# Changelog

Historical milestones describe the state at the time of each update. See README.md for current status.

## Version 1.0.0-rc.2 visual milestone

- Fixed 540 by 860 virtual Windows frame with centered, animated native notch region; no full WebView resize per animation frame.
- Source-aligned 436/498/530 pixel notch widths, 152 by 84 agent cards, typography scales, machine details, activity icons, task status icons, prompt cards, context gauge, review bar and provider tints.
- Preserved content during collapse, spring layout, card and task movement, one-shot prompt transition, 18-particle purple merge celebration, and reduced-motion support.
- Settings and Quick Start visual updates with a looping notch hero and chapter transitions.
- Added Edge-based visual geometry and simulated interaction checks to Windows CI.
- Source-level visual comparisons and Windows geometry checks are not pixel-level Mac screenshot validation. Grok uses a generic mark until its appropriate asset is obtained.

## Version 1.0.0-rc.1 release candidate

- Signed updater manifest and download verification passed against an isolated loopback feed; corrupted installer bytes were rejected.
- A real NSIS upgrade from 0.7.0 to 0.9.0, uninstall, and local/account credential preservation passed on Windows 11.
- An isolated real T3 Code server accepted a run interruption and confirmed the run reached an interrupted or cancelled terminal state.
- Notch resizing uses the upstream response and damping constants (0.34 and 0.78) with a bounded spring and native size limits. Agent card elapsed times update independently each second.
- Repeatable opt-in provider tests are available through `Tests/live-remote-smoke.ps1 -ProviderActions` and `-ProviderQuestions`. They create disposable projects and can invoke the configured provider. The question test did not observe a live request and remains a failed release gate, not a verified feature.

**Stable 1.0 release gates:** production relay connection authorization (the current relay exchange requires a provider-issued audience-bound JWT), real approval/denial and question responses, exact visual comparison, public update delivery/relaunch, and Windows 10 and Windows Server 2025 runtime tests. The final two OS targets are intentionally deferred. This candidate is not a certified 1:1 port. It is not publicly published.

## Version 0.9.0 development milestone

- Directly paired and relay-connected environment sessions can renew their own DPoP-bound access tokens before expiration using the server's supported renewal grant. The isolated real-server test exercises renewal, followed by authenticated reads and disposable thread commands.
- Renewal is serialized and checks the stored credential identity before persisting replacements, preventing an in-flight operation from overwriting a newly paired machine.
- Agent deck status dots, phase colors, elapsed-time labels, section dividers and virtual notch sizing follow the upstream view constants.
- The signed release workflow exercises the updater's manifest and download path against a private loopback fixture, including tampered installer rejection. Production update discovery remains HTTPS-only.

The live relay still requires an authorized Clerk template JWT; no attempt is made to extract credentials from T3 Code. Live provider approval/question/interrupt and production GitHub update delivery remain outstanding. Cross-version Windows runtime verification remains deferred.

## Version 0.8.0 development milestone

- Verified real account authorization, persistence across restart, and linked-machine discovery with the production T3 Connect service.
- The production relay rejected CLI OAuth credentials for DPoP exchange. Upstream relay source confirms the connection exchange requires the audience-bound Clerk session template JWT, unlike inventory discovery. The app now distinguishes inventory authorization from relay authorization, retains the account when a separately authorized short-lived token is supplied, and keeps direct pairing available. It never extracts another application's session credentials.
- Direct-to-relay failover now follows the original two-failure threshold (immediate on unauthorized), and recovery requires two successful checks at least 60 seconds apart. Last-known state is displayed read-only during temporary outages.
- Approval options and question answers are validated against the current server projection before dispatch. Prompt drafts are invalidated when the user edits or clears an answer, and stale detail is cleared on a new run.

Real linked-machine inventory discovery is verified; live relay pairing remains blocked without the additional authorized session JWT. Real provider approval, question and interruption end-to-end tests and automatic update delivery remain unverified. Windows 10 and Windows Server 2025 testing remains deferred.

## Version 0.7.0 development milestone

- Independent T3 Connect OAuth device authorization using the upstream public provider configuration; the user approves sign-in in their browser. T3Notch stores only its own access and refresh credentials using Windows DPAPI, not another application's saved login.
- Native sign-in, cancellation, machine discovery, refresh and sign-out controls in Settings. Signing out removes T3 Connect access paths but leaves directly paired machines intact.
- Direct and relay endpoints can coexist for the same environment. A healthy local/direct path is preferred; an available relay path can take over when the preferred path is unavailable. Logical thread identity and review state survive path changes, and cached details are scoped to the selected route.
- Expiring relay machine sessions can renew using the authorized account. Relay threads open through the hosted T3 Code application; local Beta and Nightly desktop executable detection is supported.
- Real isolated T3 Code interoperability smoke test includes creating and deleting a disposable unused thread over authenticated WebSocket RPC, without starting a model or touching existing projects.
- Signed installer integrity and tamper rejection are checked against the public updater key. The signed release workflow includes this check.

The production authorization endpoint accepted a device-flow start during testing. Completing account authorization, relay discovery and live failover still requires the user's browser approval and a linked environment. The current failover policy prefers a healthy path immediately, rather than reproducing the original app's exact timed probe thresholds. Live provider approval/question/interrupt behavior remains to be verified. Updater signatures do not constitute Windows Authenticode signatures. Windows 10 and Windows Server 2025 runtime testing are deferred until core feature validation is complete.

## Version 0.6.0 development milestone

- Direct machine pairing, DPoP-authenticated shell polling, WebSocket ticket issuance and read-only RPC tested against a real isolated T3 Code v0.1.14 server.
- NSIS install/uninstall smoke test passed on Windows 11 for v0.5.0; binary and uninstall registration were checked and the existing encrypted local credential file was unchanged. CI and signed-release workflows now require this test.
- Remote failures have bounded reconnect backoff, and Settings show each machine's actual connection status. Re-pairing preserves the enable/disable preference.
- Local discovery prefers the runtime's configured port; agent cards group by machine identity and project identity rather than their labels. Timing labels reflect the agent phase.
- Optional public relay configuration can be baked into a build or supplied at runtime.

Run the isolated live remote test from the repository root with `powershell -NoProfile -File Tests/live-remote-smoke.ps1` (requires the T3 CLI). It starts a separate temporary loopback server, does not use existing paired machine credentials, and shuts down the test server afterward. The installer smoke test refuses to overwrite an existing installation and never requests app-data removal.

### Stable-release gates

Direct local and remote read-only connectivity are verified on Windows 11. The remaining gates are live approval, question and interrupt behavior on disposable agent runs; native T3 Connect account authorization and relay failover; exact visual comparison; runtime verification on Windows 10 and Windows Server 2025 Desktop Experience; and a signed update roundtrip using the authorized release signing key. An unsigned build is not an Authenticode-signed release. No stable release is claimed until these gates are satisfied.

## Version 0.5.0 development milestone

- Independent native Windows Settings and Quick Start windows, with synchronized notch preferences and milestone previews.
- Six-chapter guided walkthrough with a simulated agent, question response, completion, multi-agent switching, and a real connection check.
- One prompt slide per question, validated multi-select answers, backward navigation, and thread-scoped drafts.
- Pending questions remain visible across runs; commands are tied to the selected thread. The context gauge can use the active provider thread's context snapshot.
- Detail snapshots are reused briefly when the server snapshot sequence is unchanged, reducing redundant local and remote traffic.
- Settings now expose upstream-style groups and explanations, row steppers, machine status, Windows startup settings, and update controls.
- Updated agent deck sizing, prompt animations, and celebration effects.

The 0.4.0 NSIS installer was produced successfully. Native T3 Connect account sign-in still requires a supported authorization flow and the upstream public relay configuration; the temporary authorized-token integration and direct pairing remain available. A build alone does not establish installation, signed update delivery, live approval/interrupt behavior, or compatibility on every Windows target.

## Version 0.4.0 development milestone

- Local session credentials are protected with Windows DPAPI and bound to the discovered T3 environment. Automatic reconnect reuses the verified token, renews rejected credentials, and backs off after connection failures.
- Reviewed completions persist across launches and access paths; new runs can surface independently. Agent priority follows the upstream awareness ordering.
- Protocol 2 actions validate thread identity, live run status, and pending request capability before dispatch. Requests that require the main T3 Code interface remain there.
- Native window resizing uses an eased transition with reduced-motion support. A second T3Notch launch opens the existing instance rather than creating a duplicate.
- The tray Show command opens the notch even when idle.
- Local read-only RPC and an isolated WebSocket command roundtrip are covered by tests.

The 0.3.0 NSIS package was produced successfully. A package being built is not proof of successful installation, removal, Authenticode signing, or update delivery. Native T3 Connect sign-in, live remote action verification, Windows 10/Server 2025 runtime testing, and exact visual parity remain outstanding.

## Version 0.3.0 development milestone

- T3 Code orchestration protocol 2 support: live shell and detail snapshots, WebSocket command dispatch, approval and question responses, run interruption, and ticket-bound authentication for remote connections.
- Updated agent cards, activity rows, context gauge, task completion effects, phase colors, prompt navigation and review bar based on the upstream notch.
- Expanded quick-start walkthrough with multiple simulated agents and a real, read-only connection test.

Local WebSocket transport has been exercised against T3 Code v0.1.14 using a read-only RPC. Action payloads are covered by automated tests; actual approval, question and interrupt actions against a live agent, remote DPoP WebSocket connectivity, native T3 Connect sign-in, exact visual parity and testing on Windows 10 and Windows Server 2025 remain outstanding. This is not a stable release.
