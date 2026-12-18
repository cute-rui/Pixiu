"""Assemble only the service, its models, and the Pixiu shell in a new project."""
from pathlib import Path
import os
import plistlib
import shutil
import sys

src = Path(__file__).resolve().parent
upstream = src.parents[1] / "ios-client"
host = Path(sys.argv[1])
shell = host / "Shell"
shell.mkdir(parents=True)
for name in ("NetbirdKit", "WireGuardKitC", "NetbirdNetworkExtension", "NetBirdSDK.xcframework"):
    shutil.copytree(upstream / name, host / name, symlinks=True)
for name in ("MainViewModel", "RoutesViewModel", "PeerViewModel", "ServerViewModel"):
    shutil.copy(upstream / "NetBird/Source/App/ViewModels" / (name + ".swift"), shell)
shutil.copy(src / "Pixiu.swift", shell)
shutil.copy(src / "project.yml", host)
shutil.copy(upstream / "NetBird-Bridging-Header.h", host)
shutil.copy(upstream / "NetBird/NetBird.entitlements", host / "Pixiu.entitlements")
(host / "Pixiu.h").write_text((upstream / "NetBird-Bridging-Header.h").read_text() +
                              "\n" + (src / "Pixiu.h").read_text())
(host / "Info.plist").write_bytes(plistlib.dumps({
    "NSAppTransportSecurity": {"NSAllowsLocalNetworking": True},
    "UILaunchScreen": {},
    "PixiuVersion": os.environ["PIXIU_VERSION_NAME"],
}))
provider = host / "NetbirdNetworkExtension/PacketTunnelProvider.swift"
anchor = '        case let s where s.hasPrefix("PixiuSub:"):'
raw = provider.read_text()
if raw.count(anchor) != 1:
    raise RuntimeError("Review provider message dispatch after the upstream update")
provider.write_text(raw.replace(anchor, (src / "ProviderCases.swift.inc").read_text() + anchor) +
                    (src / "Subscription.swift.inc").read_text())
# Use a separate app group so Pixiu cannot touch a NetBird installation.
for pattern in ("*.swift", "*.entitlements", "Info.plist"):
    for file in host.rglob(pattern):
        if "NetBirdSDK.xcframework" not in file.parts:
            file.write_text(file.read_text().replace("group.io.netbird.app", "group.io.github.cute-rui.pixiu"))
