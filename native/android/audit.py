"""Check the actual compiled classes/resources, including multidex APKs."""
import sys
from zipfile import ZipFile
from pathlib import Path

for name in sys.argv[1:]:
    with ZipFile(name) as apk:
        dex = b"".join(apk.read(item) for item in apk.namelist() if item.endswith(".dex"))
        for entry in (b"Lio/netbird/client/ui/", b"Lio/netbird/client/MainActivity;",
                      b"Lio/netbird/client/databinding/", b"Lio/netbird/client/QrCodeDialog;",
                      b"Lio/netbird/client/update/", b"Lio/netbird/client/MyApplication;"):
            if entry in dex:
                raise SystemExit("Unexpected old UI in " + name + ": " + entry.decode())
        for required in (b"Lio/netbird/client/PixiuActivity;", b"Lio/netbird/client/tool/VPNService;"):
            assert required in dex, required
        assert not any(x.startswith(("assets/xterm", "res/layout/activity_main", "res/layout/fragment_"))
                       or x.endswith("index.html") for x in apk.namelist())
        abis = [x.split("/")[1] for x in apk.namelist() if x.endswith("/libnsh.so")]
        assert abis and all("lib/"+abi+"/libgojni.so" in apk.namelist() for abi in abis)
        if Path(name).name.startswith("pixiu-android-"):
            assert len(abis) == 1 and abis[0] in name
        print("Pixiu activity, NSH and VPN service verified", name, abis)
