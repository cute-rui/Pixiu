# Pixiu Native

Native Shell 0.10 renders one Rust UI on Linux, Windows, macOS, Android and iOS. The Rust CLI and the GUI use the same profile parser and desktop control code. This workspace builds independently of Verge, the Go CLI and the rolling prerelease. The new artifacts are development builds.

## Trying a CI build

The [NSH prerelease](https://github.com/cute-rui/Pixiu/releases/tag/nsh-prerelease) tracks native builds on `feature/nsh-rust`. Desktop archives include the UI and CLI. Android release splits use the Pixiu signing key and application ID (`io.github.cute_rui.pixiu`), so installing one may replace the main build. Choose arm64-v8a for most phones or x86_64 for an emulator. The debug APK remains a separate Actions artifact. Check the linked run for smoke test results.

Download the artifact for your system from the **native** workflow. On Unix extract the inner tarball too so the executable bits are preserved. Start `pixiu-ui` in the same environment as the CLI. Linux requires GTK 4.14 or newer and a CJK font for the Chinese UI. The macOS and Windows binaries are unsigned.

Install the official NetBird client including its service and Mihomo. Make `netbird`, `netbird-ui` and `mihomo` available on PATH, or set `netbird_binary` and `mihomo_binary` in the shared `pixiu.toml`. On macOS install NetBird.app. The desktop app runs with your privileges. Its tray menu controls both services and can bring the window to the front. Quitting the UI leaves running services alone. For proxy-only operation turn off `tun.enable` before starting Mihomo. TUN mode requires the appropriate OS network privileges. Avoid running two clients on the same ports.

Android's debug APK uses the test application ID `io.netbird.client` with arm64-v8a and x86_64 libraries. It may conflict with an existing installation with that ID. Use a separate device or emulator instead of uninstalling an existing VPN profile. The iOS artifact is an arm64 simulator app. A simulator cannot validate a real packet tunnel. App Store distribution, signing, entitlements and device provisioning are separate from these builds.

## Configuration and controls

- Desktop and CLI read the existing `pixiu.toml` in the OS configuration directory. `pixiu-native/` next to it contains the editable `profile.yaml`, derived `config.yaml`, controller key, process identity and Mihomo log. These files and the full YAML editor can contain secrets. Import only trusted profiles. Do not attach the directory to a bug report.
- Connect NetBird first. The dashboard reads the daemon status. Select a non-default route in 路由. In 节点, import a subscription or add an SS, SOCKS5 or HTTP endpoint. For SS the username field takes the cipher. On desktop start Mihomo and then select the exit. On mobile select the exit after VPN consent. The system VPN owns mobile TUN settings.
- 分流 edits DNS, ordered exceptions, rule mode, hosts, sniffing, rule providers, proxy groups, proxy providers and raw YAML. A quick rule replaces a matching exception and precedes broader rules. Desktop runtime generation excludes the overlay, non-default selected prefixes and IP endpoints, pins overlay nodes to the configured interface and sends the overlay suffix to the system resolver. Reapply after external topology changes. Mobile uses the VPN service's route and DNS ownership.
- 连接 displays live flows and accepts an ID to close a flow. 日志 filters recent output. 工具 manages Wi-Fi restrictions and diagnostics. 完整 NetBird 客户端 keeps onboarding, SSH, native profile management, SSO, policy and platform-specific settings available in their upstream UI. The native controls do not replace the operating system VPN permission screens.
- Desktop subscription discovery uses the management host's `_pixiu._tcp` record. Review the proposed address before importing. A manual import saves a snapshot. `pixiu update` uses `remote` in the TOML file. Keep that field empty when using a manually edited profile exclusively.

## Rust CLI

Run `pixiu --help` or `pixiu COMMAND --help`. The CLI retains the original commands, passes interactive NetBird commands through to the installed binary, and accepts a YAML document or proxy password on standard input.

```sh
pixiu init --yes
pixiu nb status --json
pixiu nb networks list
pixiu discover
pixiu import < profile.yaml
pixiu section dns
pixiu section rules --set < rules.yaml
pixiu nodes
pixiu save work
pixiu profiles
pixiu restore work
pixiu start
pixiu select Pixiu West
pixiu connections
pixiu stop
```

The Wi-Fi guard requires an explicit `--yes` on a blocked network. As with the Go CLI, cron records a schedule for the user to install. Upgrade reports the version and release location. Uninstall removes only the native runtime directory, preserving the shared config. The GUI has no arbitrary shell command field.

## Updating upstream

1. Keep desktop NetBird and Mihomo as independent upstream executables. Update the release checksums in `cli/smoke.sh` when updating the compatibility baseline. The tests run stock binaries and require no VPN credentials.
2. Bump the NSH crates together in `ui/Cargo.toml` and the matching upstream Android Java source revision in the workflow. Regenerate and review the workspace lockfile in CI.
3. Mobile builds still depend on this repository's existing Pixiu-enabled NetBird VPN code and Mihomo bridge. A pristine NetBird checkout alone does not contain the TUN diversion or exit APIs. No files in those trees are edited by this workspace. The SDK scripts add the mobile control entry points to a scratch copy. Android composes the activity, manifest and JNI libraries through an opt-in Gradle init script. iOS stages a scratch Xcode project with a SwiftUI overlay and provider messages. Its composition script fails if the expected host hooks change.
4. Run the native workflow on the candidate branch. Review desktop and emulator screenshots as well as test results. The legacy workflows still own the current published installers. Before promotion test device authentication, consent, split tunneling, MDM, reconnects, SSH, DNS leak behavior, Wi-Fi restrictions and updates with real signed mobile builds.
