"""Drive the new activity through Android's accessibility tree on the CI emulator."""
from pathlib import Path
import json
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


def check_local_groups():
    find("临时规则组", True)
    find("还没有临时规则组")
    for count, (domains, target) in enumerate([("example.org,other.example", "直连"),
                                               ("api.example.org", "拦截")], 1):
        find("新建规则组", True)
        find(target, True)
        if count == 2:
            find("精确匹配", True)
        entry = next(n for n in screen().iter("node") if n.get("class") == "android.widget.EditText")
        press(entry)
        time.sleep(0.5)
        adb("shell", "input", "text", domains)
        if b"mInputShown=true" in adb("shell", "dumpsys", "input_method"):
            adb("shell", "input", "keyevent", "KEYCODE_BACK")
        time.sleep(0.6)
        Path("native-android-group-editor.png").write_bytes(adb("exec-out", "screencap", "-p"))
        adb("shell", "input", "swipe", 150, 473, 150, 185, 350)
        find("保存规则组", True)
        find(f"已启用 {count} 组")
    find("全部停用", True)
    find("已启用 0 组")
    find("全部启用", True)
    find("已启用 2 组")
    find("api.example.org", True)
    find("已启用 1 组")
    find("分流", True)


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


def check_existing_accounts():
    """Seed the previous Pixiu UI's SDK files on the disposable emulator."""
    app = "io.github.cute_rui.pixiu"
    files = f"/data/user/0/{app}/files"
    adb("shell", "am", "force-stop", app)
    # adbd may close the control socket while switching UID. Verify the
    # daemon actually came back as root before touching the test fixtures.
    for _ in range(3):
        subprocess.run(["adb", "root"], timeout=20, check=False)
        time.sleep(1)
        adb("wait-for-device")
        if adb("shell", "id", "-u").strip() == b"0":
            break
    else:
        raise RuntimeError("Could not restart emulator adbd as root")
    uid = adb("shell", "stat", "-c", "%u", files).decode().strip()
    assert uid.isdigit() and int(uid) >= 10000
    profile = "profiles/Work.json"
    docs = {
        "netbird.cfg": {"Name": "Personal", "ManagementURL": {"Scheme": "https", "Host": "home.example.org:8443"}},
        profile: {"Name": "Work", "ManagementURL": {"Scheme": "https", "Host": "mesh.example.org:9443", "Path": "/nb"},
                  "RosenpassEnabled": True, "DisableDNS": True},
        "active_profile.json": {"name": "Work", "username": "android"},
    }
    adb("shell", "mkdir", "-p", files + "/profiles")
    for name, content in docs.items():
        src = Path(os.environ["RUNNER_TEMP"]) / Path(name).name
        src.write_text(json.dumps(content))
        adb("push", src, files + "/" + name)
    adb("shell", "chown", "-R", uid + ":" + uid, files)
    adb("shell", "restorecon", "-RF", files)
    adb("shell", "am", "start", "-W", "-n", app + "/io.netbird.client.PixiuActivity")
    find("设置", True)
    find("管理服务器", True)
    find("Work")
    find("https://mesh.example.org:9443/nb")
    Path("native-android-server.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("设置", True)
    find("连接偏好", True)
    find("Rosenpass 加密")
    find("停用内网 DNS")
    Path("native-android-preferences.png").write_bytes(adb("exec-out", "screencap", "-p"))
    ui = screen()
    for label in ("Rosenpass 加密", "停用内网 DNS"):
        rows = [node for node in ui.iter("node") if node.get("content-desc") == label]
        if not any("已开启" in (child.get("text"), child.get("content-desc"))
                   for row in rows for child in row.iter("node")):
            raise RuntimeError(f"Saved preference did not appear enabled: {label}")
    find("设置", True)
    find("网络账户", True)
    find("Personal", True)
    find("切换至此账户", True)
    find("Personal")
    find("设置", True)
    find("管理服务器", True)
    find("Personal")
    find("https://home.example.org:8443")
    for name in ("netbird.cfg", profile):
        assert json.loads(adb("exec-out", "cat", files + "/" + name)) == docs[name]
    find("出口", True)
    find("导入订阅", True)
    find("发现订阅", True)
    # The test account uses a reserved domain with no subscription. An
    # isolated runner may also return a transient DNS failure.
    for _ in range(10):
        time.sleep(1)
        labels = [node.get(k, "") for node in screen().iter("node") for k in ("text", "content-desc")]
        if any("当前管理域名没有发布订阅" in s or "订阅查询失败" in s for s in labels):
            break
    else:
        raise RuntimeError("Missing SRV lookup result for the test account")
    find("导入并应用")
    print("Existing NetBird accounts retained their addresses and settings across a profile switch")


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
    find("导入订阅", True)
    find("发现订阅")
    find("导入并应用")
    Path("native-android-discovery.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("分流", True)
    find("DNS 解析")
    check_local_groups()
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
    find("临时规则组", True)
    find("已启用 1 组")
    find("api.example.org")
    find("example.org")
    Path("native-android-groups.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("分流", True)
    check_scenes()
    find("设置", True)
    find(os.environ["PIXIU_VERSION_NAME"])
    find("检查更新")
    Path("native-android-settings.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("运行日志", True)
    find("调试模式", True)
    find("调试中 · 点击停止")
    find("设置", True)
    find("运行日志", True)
    find("调试中 · 点击停止")
    Path("native-android-debug.png").write_bytes(adb("exec-out", "screencap", "-p"))
    find("调试中 · 点击停止", True)
    find("清空调试日志")
    find("按应用", True)
    find("系统与未识别")
    find("全部应用", True)
    find("异常", True)
    find("全部", True)
    find("保存文件", True)
    # Verify the Android document picker is opened without publishing a report.
    for _ in range(8):
        time.sleep(0.7)
        if any("documentsui" in n.get("package","") for n in screen().iter("node")):
            break
    else:
        raise RuntimeError("Missing Android report destination picker")
    adb("shell","input","keyevent","KEYCODE_BACK")
    find("复制日志", True)
    find("已复制日志")
    find("清空调试日志", True)
    find("调试模式")
    find("设置", True)
    find("活动连接", True)
    find("活跃连接")
    find("设置", True)
    find("网络账户")
    check_existing_accounts()
