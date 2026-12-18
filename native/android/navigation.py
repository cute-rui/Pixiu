"""Drive the new activity through Android's accessibility tree on the CI emulator."""
from pathlib import Path
import os
import re
import subprocess
import time
import xml.etree.ElementTree as ET


def adb(*args):
    return subprocess.check_output(["adb", *map(str, args)], timeout=20)


def screen():
    adb("shell", "uiautomator", "dump", "/sdcard/window.xml")
    return ET.fromstring(adb("exec-out", "cat", "/sdcard/window.xml"))


def press(node):
    left, top, right, bottom = map(int, re.findall(r"\d+", node.get("bounds")))
    adb("shell", "input", "tap", (left + right)//2, (top + bottom)//2)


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
                press(node)
            return
    raise RuntimeError(f"Missing Android control: {label}")


def check_scenes():
    find("应用分流", True)
    find("快捷情景")
    find("仅包含", True)
    find("尚未选择应用，当前仍由 VPN 接管全部应用。")
    # AOSP images ship different sets of launchers. Pick one visible system app.
    for node in screen().iter("node"):
        if any(node.get(k) in {"Calculator", "Calendar", "Camera", "Clock", "Contacts",
                               "Files", "Gallery", "Messaging", "Phone", "Settings", "Browser"}
               for k in ("text", "content-desc")):
            press(node)
            break
    else:
        raise RuntimeError("Expected a selectable launcher app")
    find("当前仅包含 1 个应用")
    Path("native-android-catalog.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("保存当前", True)
    find("保存当前应用分流")
    entry = next(n for n in screen().iter("node") if n.get("class") == "android.widget.EditText")
    press(entry)
    time.sleep(0.5)
    adb("shell", "input", "text", "Work")
    # A single tap must submit even while the soft keyboard is open.
    find("确认保存", True)
    find("快捷情景")
    find("Work")
    find("全部", True)
    find("全部应用经过 VPN。切换模式可单独选择应用。")
    adb("shell", "am", "force-stop", "io.github.cute_rui.pixiu")
    adb("shell", "am", "start", "-W", "-n", "io.github.cute_rui.pixiu/io.netbird.client.PixiuActivity")
    find("分流", True)
    find("应用分流", True)
    find("Work", True)
    find("当前仅包含 1 个应用")
    Path("native-android-apps.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("删除情景", True)
    find("确认", True)
    find("当前仅包含 1 个应用")
    find("保存常用组合，例如办公或旅行。")


if __name__ == "__main__":
    find("出口流量")
    find("连接网络")
    Path("native-android.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("出口", True)
    find("导入订阅")
    find("添加节点")
    Path("native-android-nodes.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("NetBird", True)
    find("连接内网")
    Path("native-android-exits.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("Mihomo", True)
    find("导入订阅")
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
    find("系统内存")
    find("Pixiu CPU")
    readings = [node.get(k, "") for node in screen().iter("node") for k in ("text", "content-desc")]
    if not any("GiB" in s and "MiB" in s for s in readings) or sum("%" in s for s in readings) < 2:
        raise RuntimeError("Missing RAM or CPU readings on the dashboard")
    Path("native-android-resources.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("分流", True)
    find("转发模式")
    Path("native-android-policy.png").write_bytes(adb("exec-out", "screencap", "-p"))
    check_scenes()
    find("设置", True)
    find(os.environ["PIXIU_VERSION_NAME"])
    find("检查更新")
    Path("native-android-settings.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("活动连接", True)
    find("活跃连接")
    find("设置", True)
    find("网络账户")
