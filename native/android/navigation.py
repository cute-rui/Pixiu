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


def find(label, tap=False, attempts=12):
    for _ in range(attempts):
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


if __name__ == "__main__":
    find("出口流量")
    find("连接网络")
    Path("native-android.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("出口", True)
    find("导入订阅")
    find("添加节点")
    Path("native-android-nodes.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("分流", True)
    find("DNS 解析")
    find("直连", True)
    Path("native-android-apply.png").write_bytes(adb("exec-out", "screencap", "-p"))
    # Confirm a persisted change after destroying the Rust view and host.
    time.sleep(2)
    adb("shell","am","force-stop","io.github.cute_rui.pixiu")
    adb("shell","am","start","-W","-n","io.github.cute_rui.pixiu/io.netbird.client.PixiuActivity")
    find("出口流量")
    adb("shell","input","swipe",150,490,150,170,350)
    find("全部直连")
    find("分流", True)
    find("转发模式")
    Path("native-android-policy.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("设置", True)
    find("活动连接", True)
    find("活跃连接")
    find("设置", True)
    find("网络账户")
