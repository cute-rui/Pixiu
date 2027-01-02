"""End-to-end NetBird + SS smoke test for the signed NSH application in Actions."""
import json
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import time
import uuid
from urllib.parse import urlsplit
from xml.etree import ElementTree as ET

from navigation import adb, find, screen, press

app="io.github.cute_rui.pixiu"
root=Path(os.environ["RUNNER_TEMP"])
data="/data/user/0/"+app

compare=Path("baseline/pixiu-android-x86_64.apk").is_file()
fixture=os.environ.get("PIXIU_RUNNER_EXIT")=="1"
exit_name="runner" if fixture else "sjc"

def framework_pss(pid):
    raw=adb("shell","dumpsys","meminfo",pid).decode()
    # The detail table starts with TOTAL and a number. The summary may
    # instead use TOTAL:, TOTAL PSS:, or TOTAL PSS followed by whitespace.
    total=re.search(r"^\s*TOTAL(?:\s+PSS)?\s*:?\s+(\d+)\b",raw,re.M)
    if not total: return {}
    sample={"PSS":int(total[1])}
    for name in ("Java Heap","Native Heap","Graphics","Code","Private Other"):
        value=re.search(r"^\s*"+name+r"\s*:\s*(\d+)",raw,re.M)
        if value: sample[name]=int(value[1])
    return sample

def kernel_pss(pid):
    raw=adb("shell","cat",f"/proc/{pid}/smaps_rollup").decode()
    return {field.replace("Pss","PSS"):int(n) for field,n in
        re.findall(r"^(Pss|Pss_Anon|Pss_File|SwapPss):\s+(\d+) kB",raw,re.M)}

# Use the same accounting source for both packages and all four samples.
reader=None
def memory(phase):
    global reader
    pid=adb("shell","pidof",app).decode().strip()
    if not pid.isdigit(): raise RuntimeError("Expected one running Pixiu process")
    samples=[]
    for _ in range(10):
        time.sleep(1)
        for read in ([reader] if reader else [framework_pss,kernel_pss]):
            try:
                sample=read(pid)
            except (subprocess.CalledProcessError,subprocess.TimeoutExpired):
                continue
            if sample.get("PSS",0)>0:
                reader=read
                samples.append(sample)
                break
        if len(samples)==5: break
    if len(samples)!=5: raise RuntimeError("Missing five process PSS readings")
    # Never save a heap dump, logcat, or the authenticated UI tree.
    result={key:median(s[key] for s in samples)/1024 for key in set.intersection(*(set(s) for s in samples))}
    print(f"Memory {phase} ({reader.__name__}, MiB, median of five): "+
          ", ".join(f"{k}={result[k]:.1f}" for k in sorted(result)),flush=True)
    return result["PSS"]

def setup(build):
    # Secrets never appear in apk assets, command arguments or screenshots.
    os.umask(0o077)
    adb("shell","settings","put","system","screen_off_timeout","1800000")
    material=dict(line.split("=",1) for line in (root/"device-material").read_text().splitlines() if "=" in line)
    url=urlsplit(material["url"])
    host=url.hostname+":"+str(url.port or (443 if url.scheme=="https" else 80))
    config={"Name":"pixiu-ci","PrivateKey":material["key"],"WgIface":"wt0",
            "ManagementURL":{"Scheme":url.scheme,"Host":host,"Path":url.path,"RawQuery":url.query,
                             "Fragment":url.fragment,"ForceQuery":False,"OmitHost":False}}
    (root/"netbird.cfg").write_text(json.dumps(config))
    prefs=ET.Element("map")
    profile=(root/"sjc-profile.yaml").read_text()
    if "    type: ss" not in profile:
        raise RuntimeError("Missing Shadowsocks test profile")
    if fixture:
        # Give bootstrap a dead first choice. The real SS listener is
        # reachable only via adb reverse, never exposed on the network.
        profile=profile.replace("name: sjc","name: runner").replace("- sjc\n","- runner\n")
        profile=profile.replace("proxies:\n","proxies:\n  - {name: unavailable, type: http, server: 127.0.0.1, port: 1}\n",1)
    if compare:
        # Identical, deterministic rule load. No extra network destinations.
        rules="".join(f"  - DOMAIN,entry-{i}.example.invalid,DIRECT\n" for i in range(6000))
        profile=profile.replace("  - MATCH,Proxy",rules+"  - MATCH,Proxy",1)
        assert "entry-5999.example.invalid" in profile
    ET.SubElement(prefs,"string",name="profile").text=profile.replace("    type: ss","    type: ss\n    ip-version: ipv4",1)
    ET.SubElement(prefs,"string",name="localRules").text=json.dumps([
        {"domains":["api.example.org"],"target":"proxy","exact":True,"enabled":True},
        {"domains":["example.org","other.example"],"target":"reject","exact":False,"enabled":True},
    ])
    ET.ElementTree(prefs).write(root/"pixiu.native.xml", encoding="utf-8", xml_declaration=True)
    adb("install",build+"/pixiu-android-x86_64.apk")
    uid=adb("shell","stat","-c","%u",data).decode().strip()
    assert uid.isdigit() and int(uid)>=10000
    inputs=[("files","netbird.cfg"),("shared_prefs","pixiu.native.xml")]
    if not fixture:
        # Keep the same peer and port. Allow NetBird to negotiate P2P as
        # well as relay when the runner cannot use a forced relay route.
        options=ET.Element("map")
        ET.SubElement(options,"boolean",name="isConnectionForceRelayed",value="false")
        ET.ElementTree(options).write(root/"netbird.xml",encoding="utf-8",xml_declaration=True)
        inputs.append(("shared_prefs","netbird.xml"))
    for folder,filename in inputs:
        target=f"{data}/{folder}"
        adb("shell","mkdir","-p",target)
        adb("push",root/filename,target+"/"+filename)
        adb("shell","chown","-R",uid+":"+uid,target)
        adb("shell","chmod","600",target+"/"+filename)
        adb("shell","restorecon","-RF",target)
    adb("shell","appops","set",app,"ACTIVATE_VPN","allow")
    adb("shell","am","start","-W","-n",app+"/io.netbird.client.PixiuActivity")

def probe():
    token=uuid.uuid4().hex
    # Use the guest shell UID. The VPN owner is intentionally outside the tunnel.
    cmd=(f"(printf 'GET /anything/{token} HTTP/1.0\\r\\nHost:httpbin.org\\r\\nConnection:close\\r\\n\\r\\n'; "
         "sleep 5) | toybox nc -w 10 -q 10 probe.pixiu.test 80")
    try:
        result=subprocess.run(["adb","shell",cmd],capture_output=True,timeout=20)
        return token.encode() in result.stdout
    except subprocess.TimeoutExpired:
        return False

def expect_exit(phase):
    for _ in range(9):
        if probe():
            print(phase, "DNS and HTTP returned the expected token through the SS exit",flush=True)
            return
        time.sleep(2)
    raise RuntimeError(phase+" did not return the token")

def resume_after_loss():
    # Exercise the installed VPN service, not just callback injection. Leave
    # both the app process and its saved exit alone through a radio outage.
    pid=adb("shell","pidof",app).strip()
    find("已连接")
    try:
        adb("shell","cmd","connectivity","airplane-mode","enable")
        find("网络不可用",attempts=12)
        print("Android observed the loss of the physical network",flush=True)
        adb("shell","input","keyevent","KEYCODE_HOME")
        adb("shell","input","keyevent","KEYCODE_SLEEP")
        time.sleep(35)
    finally:
        adb("shell","cmd","connectivity","airplane-mode","disable")
        adb("shell","input","keyevent","KEYCODE_WAKEUP")
        adb("shell","wm","dismiss-keyguard")
    adb("shell","am","start","-W","-n",app+"/io.netbird.client.PixiuActivity")
    find("已连接",attempts=40)
    if not pid or pid!=adb("shell","pidof",app).strip():
        raise RuntimeError("VPN process restarted across radio outage")
    expect_exit("Wake after network loss without reconnecting manually")

def cold_start():
    old_pid=adb("shell","pidof",app).strip()
    adb("shell","input","keyevent","KEYCODE_WAKEUP")
    # Stop the active VPN process and wait for ActivityManager to launch a new one.
    launch=adb("shell","am","start","-S","-W","-n",app+"/io.netbird.client.PixiuActivity")
    new_pid=adb("shell","pidof",app).strip()
    if not new_pid or new_pid==old_pid or b"Status: ok" not in launch:
        raise RuntimeError("Pixiu process did not restart")
    # A restored VPN may already be connecting. Never toggle it off. Emit
    # only known states on failure, never the screen, peer data or logcat.
    known={"已连接","连接网络","正在连接","正在重连","未连接","断开连接","正在断开",
           "网络不可用","等待登录","需要登录","总览","出口","设置"}
    observed=set()
    foreground=False
    for _ in range(24):
        time.sleep(0.7)
        try:
            ui=screen()
        except (ET.ParseError,subprocess.CalledProcessError):
            continue
        nodes=list(ui.iter("node"))
        foreground=any(n.get("package")==app for n in nodes)
        labels={" ".join(n.get(k,"").split()):n for n in nodes for k in ("text","content-desc")}
        observed.update(known.intersection(labels))
        if "已连接" in labels:
            print("Cold start reconnected automatically",flush=True)
            break
        if "连接网络" in labels:
            press(labels["连接网络"])
            break
    else:
        raise RuntimeError(f"Cold start foreground={foreground}, states={sorted(observed)}")
    find("已连接",attempts=40)
    find("出口",True)
    try:
        find("出口已启用",attempts=22)
    finally:
        prefs=ET.fromstring(adb("exec-out","cat",data+"/shared_prefs/netbird.xml"))
        saved=prefs.findtext("./string[@name='pixiu_selected_node']","")
        print("Cold start saved selection matches:",saved==exit_name,flush=True)
    if saved!=exit_name:
        raise RuntimeError("Cold start lost the saved selection")
    print("Cold start retained the selected exit",flush=True)
    expect_exit("Cold start with saved exit")

def switch_back_from_netbird():
    find("出口",True)
    find("NetBird",True)
    # An exit route is optional on the CI account. Never print route names.
    for _ in range(10):
        time.sleep(1)
        ui=screen()
        for node in ui.iter("node"):
            label=node.get("text") or node.get("content-desc","")
            if label=="暂无 NetBird 出口":
                print("No NetBird default route assigned to this peer",flush=True)
                return
            if label.startswith(("IPv4","IPv6")):
                press(node)
                for _ in range(15):
                    time.sleep(1)
                    if any(" ".join(n.get(k,"").split()).startswith("NetBird ·")
                           for n in screen().iter("node") for k in ("text","content-desc")):
                        break
                else:
                    raise RuntimeError("Failed to hand off to a NetBird default route")
                find("Mihomo",True)
                find(exit_name,True)
                expect_exit("NetBird to Mihomo")
                return
    raise RuntimeError("Could not read the NetBird exit list")

def check_node_probe():
    # A connected management session can precede the peer's first handshake.
    # Exercise the visible retry action. Never dump the authenticated UI.
    label="测试节点 "+exit_name
    find(label,True)
    for attempt in range(3):
        for _ in range(10):
            time.sleep(0.8)
            try:
                ui=screen()
            except (ET.ParseError, subprocess.CalledProcessError):
                continue
            control=next((n for n in ui.iter("node") if any(
                n.get(k,"").startswith(label) for k in ("text","content-desc"))),None)
            if control is None:
                continue
            values={" ".join(n.get(k,"").split()).removeprefix(label+" · ")
                    for n in control.iter("node") for k in ("text","content-desc")}
            if any(re.fullmatch(r"[1-9]\d* ms",v) for v in values):
                find("出口已停用")
                print("HTTPS node test succeeded without selecting an exit",flush=True)
                return True
            if "失败" in values or any(v.endswith("超时") for v in values):
                reason=next((code for text,code in (("连接超时","connect-timeout"),
                        ("握手超时","tls-timeout"),("响应超时","response-timeout"),("超时","timeout"))
                        if text in values),"failed")
                for text,code in (("测试站点证书验证失败","tls"),("无法解析节点地址","dns"),
                                  ("连接提前关闭","closed"),("节点连接失败，请检查内网和节点设置","network"),
                                  ("节点配置或测试响应无效","response"),("节点测试未完成，请重试","host")):
                    if any(n.get(k)==text for n in ui.iter("node") for k in ("text","content-desc")):
                        reason=code
                print("HTTPS node test",attempt+1,reason,flush=True)
                if attempt<2:
                    time.sleep(2)
                    press(control)
                    # Until the new measurement completes, the accessibility
                    # label can still describe the last failed measurement.
                    time.sleep(16)
                break
        else:
            raise RuntimeError("No node result in the test button's text or accessibility label")
    return False

def peer_diagnostics():
    # Report only the CI exit's state. Never expose the peer list, logcat,
    # the private endpoint or any account credentials.
    find("内网",True)
    for _ in range(6):
        time.sleep(1)
        ui=screen()
        box=next((n for n in ui.iter("node") if n.get("class")=="android.widget.EditText"),None)
        if box is not None:
            press(box)
            adb("shell","input","text","sjc")
            if b"mInputShown=true" in adb("shell","dumpsys","input_method"):
                adb("shell","input","keyevent","KEYCODE_BACK")
            break
    for _ in range(5):
        time.sleep(1)
        for row in screen().iter("node"):
            if row.get("content-desc","").lower().split(".")[0]!="sjc":
                continue
            values={n.get(k) for n in row.iter("node") for k in ("text","content-desc")}
            for label,state in (("已连接","connected"),("正在连接","connecting"),("空闲","idle"),("未连接","disconnected")):
                if label in values:
                    print("NetBird CI exit peer state:",state,flush=True)
                    return
    print("NetBird CI exit peer state unavailable",flush=True)

def connect(build):
    setup(build)
    find("连接网络")
    if probe(): raise RuntimeError("Unexpected route before VPN consent")
    print("Baseline probe absent",flush=True)
    find("连接网络",True)
    find("已连接",attempts=40)
    print("NetBird connected",flush=True)
    time.sleep(5)
    find("出口",True)
    find("Mihomo",True)
    passed = compare or check_node_probe()
    if not passed and not fixture:
        peer_diagnostics()
        find("出口",True)
        find("Mihomo",True)
    find(exit_name,True)
    find("出口已启用",attempts=65)
    if not compare:
        for name in ("geoip.metadb","ASN.mmdb"):
            adb("shell","test","-s",data+"/files/mihomo/"+name)
        print("Clean install prepared GeoIP and ASN databases",flush=True)
        if fixture:
            traffic=(root/"runner-ss.log").read_text(errors="replace")
            if "github.com:443" not in traffic or "githubusercontent.com:443" not in traffic:
                raise RuntimeError("Missing database requests through runner Shadowsocks")
            print("Runner Shadowsocks carried GitHub database requests and redirects",flush=True)
    expect_exit("Initial selection")
    if not passed:
        raise RuntimeError("HTTPS node test failed before selection despite working SS forwarding")
    if not compare:
        return
    find("总览",True)
    find("已连接")
    time.sleep(5)
    foreground=memory(build+" foreground")
    pid=adb("shell","pidof",app).strip()
    adb("shell","input","keyevent","KEYCODE_HOME")
    time.sleep(22)
    background=memory(build+" background")
    expect_exit("Background "+build)
    if not pid or pid!=adb("shell","pidof",app).strip():
        raise RuntimeError("Process restarted during memory comparison")
    adb("shell","am","start","-W","-n",app+"/io.netbird.client.PixiuActivity")
    find("已连接")
    return foreground,background

reference=os.environ.get("PIXIU_BASELINE_ONLY")=="1"
numbers=root/"pixiu-memory.json"
try:
    if reference:
        if not compare: raise RuntimeError("Missing reference APK")
        samples=connect("baseline")
        find("断开连接",True)
        find("连接网络",attempts=30)
        numbers.write_text(json.dumps({"reader":reader.__name__,"samples":samples}))
        raise SystemExit(0)
    if compare:
        baseline=json.loads(numbers.read_text())
        reader={fn.__name__:fn for fn in (framework_pss,kernel_pss)}[baseline["reader"]]
    current=connect("signed")
    if compare:
        for phase,old,new in zip(("foreground","background"),baseline["samples"],current):
            print(f"Memory {phase} PSS delta {new-old:+.1f} MiB ({(new/old-1)*100:+.1f}%)", flush=True)
    find("设置",True)
    find("运行日志",True)
    find("调试模式",True)
    find("调试中 · 点击停止")
    # ADB's guest shell owns the original socket. Never print the screen or logs.
    shell_uid=adb("shell","id","-u").decode().strip()
    assert shell_uid.isdigit()
    expect_exit("Debug session")
    find("按应用",True)
    find("全部应用")
    uid="UID "+shell_uid
    for _ in range(12):
        time.sleep(1)
        row=next((n for n in screen().iter("node") if any(
            n.get(k,"").endswith(uid) for k in ("text","content-desc"))),None)
        if row is not None:
            press(row)
            break
    else:
        raise RuntimeError("Missing Android probe owner group")
    find("清除筛选")
    for _ in range(10):
        time.sleep(1)
        values=[n.get(k,"") for n in screen().iter("node") for k in ("text","content-desc")]
        if any("[应用 "+uid in v and "[TCP]" in v and " · #" in v for v in values):
            print("Android debug identified the probe socket and filtered TCP events by UID",flush=True)
            break
    else:
        raise RuntimeError("Missing Android TCP events after choosing the probe owner")
    find("清除筛选",True)
    find("调试中 · 点击停止",True)
    find("清空调试日志",True)
    find("调试模式")
    find("分流",True)
    find("临时规则组",True)
    find("已启用 2 组")
    find("api.example.org",True)
    find("已启用 1 组")
    expect_exit("Live rule group switch")
    find("总览",True)
    find("断开连接",True)
    find("已断开",attempts=15)
    if probe(): raise RuntimeError("SS exit was still active after disconnect")
    print("Disconnect confirmed on dashboard and SS route removed",flush=True)
    find("连接网络",True,attempts=30)
    find("已连接",attempts=40)
    expect_exit("Reconnect without selecting another node")
    resume_after_loss()
    cold_start()
    find("分流",True)
    find("临时规则组",True)
    find("已启用 1 组")
    find("全部启用",True)
    find("已启用 2 组")
    expect_exit("Restored rule groups")
    switch_back_from_netbird()
finally:
    subprocess.run(["adb","shell","pm","clear",app],capture_output=True)
    temporary=["netbird.cfg","netbird.xml","pixiu.native.xml","peer-material"]
    if not reference:
        temporary.extend(["device-material","sjc-profile.yaml","pixiu-memory.json"])
    for filename in temporary:
        (root/filename).unlink(missing_ok=True)
