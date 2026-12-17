"""Drive the new activity through Android's accessibility tree on the CI emulator."""
from pathlib import Path
import re
import subprocess
import time
import xml.etree.ElementTree as ET


def adb(*args):
    return subprocess.check_output(["adb", *map(str, args)], timeout=20)


def screen():
    adb("shell", "uiautomator", "dump", "/sdcard/window.xml")
    return ET.fromstring(adb("exec-out", "cat", "/sdcard/window.xml"))


def find(label, tap=False):
    for _ in range(12):
        time.sleep(0.7)
        try:
            ui = screen()
        except (ET.ParseError, subprocess.CalledProcessError):
            continue
        for node in ui.iter("node"):
            if " ".join(label.split()) not in [" ".join(node.get(k,"").split()) for k in ("text","content-desc")]:
                continue
            if tap:
                left, top, right, bottom = map(int, re.findall(r"\d+", node.get("bounds")))
                adb("shell", "input", "tap", (left + right)//2, (top + bottom)//2)
            return
    raise RuntimeError(f"Missing Android control: {label}")


# A rendered title alone does not mean that the Rust engine can talk to the VPN host.
find("已刷新")
find("流量路径")
Path("native-android.png").write_bytes(adb("exec-out", "screencap", "-p"))
find("节点", True)
find("订阅与出口")
find("分流", True)
find("上游 DNS")
find("连接", True)
find("已刷新")
find("↓ 0 B    ↑ 0 B")
find("工具", True)
find("保存黑名单", True)
find("黑名单已保存")
find("完整 NetBird 客户端", True)
time.sleep(1)
top = adb("shell", "dumpsys", "activity", "activities").decode()
assert any("ResumedActivity" in line and ".MainActivity" in line for line in top.splitlines())
adb("shell", "input", "keyevent", "BACK")
find("Wi-Fi 黑名单")
