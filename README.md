# Pixiu

Pixiu combines NetBird private networking with a Mihomo exit. The desktop, Android and iOS apps share a Rust interface built with Native Shell. The Rust CLI uses the same configuration and desktop service controls.

[Download main builds](https://github.com/cute-rui/Pixiu/releases/tag/prerelease) · [Setup and CLI](native/README.md) · [Builds and tests](https://github.com/cute-rui/Pixiu/actions/workflows/native.yml)

![Pixiu desktop dashboard with network controls, traffic and DNS policy](native/docs/dashboard.png)

## Install

Check the download against `SHA256SUMS`. Keep all files in the extracted folder together. Desktop packages include the headless NetBird and Mihomo programs. The only packaged user interface is Pixiu.

| System | Download | Start |
| --- | --- | --- |
| Linux x86-64 | `pixiu-linux-amd64.tar.gz` | Open `pixiu-ui` with GTK 4.14+ and a Chinese font installed |
| macOS Apple Silicon | `pixiu-darwin-arm64.tar.gz` | Open `Pixiu.app`. The CLI is in `Contents/MacOS` |
| Windows x86-64 | `pixiu-windows-amd64.zip` | Open `pixiu-ui.exe` |
| Android | `pixiu-android-arm64-v8a.apk` or `pixiu-android-x86_64.apk` | Use arm64 on most phones. Both APKs are signed |
| iOS device | `Pixiu-unsigned.ipa` | Sign the app and its packet tunnel extension with your provisioning profiles |
| iOS Simulator | `Pixiu-simulator.zip` | Install the extracted app on an Apple Silicon simulator |

Desktop builds have no publisher signature or notarization. Android uses application ID `io.github.cute_rui.pixiu`. Back up your configuration before replacing an existing client. For iOS, use matching App Group and Network Extensions entitlements in both targets. Simulator builds can render the interface but cannot provide a device VPN.

Use **设置 → 检查更新** or `pixiu upgrade --check` to look up a newer package for this device on GitHub Releases. The version includes the first seven characters of the commit hash. Installation remains manual.

## Traffic

The private network keeps overlay prefixes and selected non-default routes. The public exit follows the profile's rules, including rule providers and domain policies. The mobile VPN owns the tunnel, protects outgoing sockets from recapture and passes private DNS suffixes to NetBird. On desktop the runtime copy excludes private routes and peer endpoints from the Mihomo TUN. New desktop profiles start in local proxy mode on port 7890. Enable TUN explicitly if you want system-wide routing.

## Source and CI

- [native](native) contains the application, platform hosts, Rust CLI, packaging and smoke tests. The shared Rust code owns navigation, profiles and policy editing.
- [bridge](bridge) and [netbird](netbird) contain the existing mobile packet path. [android-client](android-client) supplies the service library. [ios-client](ios-client) supplies the network extension, SDK integration and service models.
- The [native workflow](.github/workflows/native.yml) runs the shared tests, the upstream compatibility suite, desktop binary tests and mobile simulator checks. Release jobs validate the file list and checksums before updating the main prerelease. The [Android exit test](.github/workflows/android-ss.yml) exercises the signed APK against the configured CI peer on demand.

The root [license](LICENSE) contains NetBird's BSD-3-Clause text and its AGPL exceptions for the server components. Each vendored source tree retains its upstream license. See also [Mihomo's GPL-3.0 license](native/LICENSE-Mihomo.txt).
