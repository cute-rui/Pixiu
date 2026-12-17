"""Compose a simulator host in a fresh staging directory, never in ios-client."""
from pathlib import Path
import shutil
import sys

root = Path(__file__).resolve().parents[2]
host = Path(sys.argv[1])
shutil.copytree(root / "ios-client", host, symlinks=True, ignore=shutil.ignore_patterns("netbird-core"))
src = root / "native/ios"

def insert(path, anchor, new):
    path = host / path
    raw = path.read_text()
    if raw.count(anchor) != 1:
        raise RuntimeError(f"Review upstream {path.name} before composing the host")
    path.write_text(raw.replace(anchor, new))

view = "NetBird/Source/App/Views/MainView.swift"
insert(view, "                mainContent\n", "                mainContent.overlay(PixiuOverlay())\n")
with (host / view).open("a") as f:
    f.write((src / "Pixiu.swift").read_text())
anchor = '        case let s where s.hasPrefix("PixiuSub:"):'
insert("NetbirdNetworkExtension/PacketTunnelProvider.swift",anchor,(src/"ProviderCases.swift.inc").read_text()+anchor)
with (host / "NetbirdNetworkExtension/PacketTunnelProvider.swift").open("a") as f:
    f.write((src / "Subscription.swift.inc").read_text())
with (host / "NetBird-Bridging-Header.h").open("a") as f:
    f.write("\n"+(src/"Pixiu.h").read_text())
proj = host / "NetBird.xcodeproj/project.pbxproj"
anchor = "PRODUCT_BUNDLE_IDENTIFIER = io.netbird.app;"
raw = proj.read_text()
assert raw.count(anchor) == 2
proj.write_text(raw.replace(anchor,anchor+'\n\t\t\t\tOTHER_LDFLAGS = ("$(inherited)", "$(PROJECT_DIR)/libpixiu_ui.a", "-lc++", "-lz");'))
