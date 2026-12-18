"""End-to-end NetBird + SS smoke test for the signed NSH application in Actions."""
import json
import os
from pathlib import Path
import subprocess
import time
import uuid
from urllib.parse import urlsplit
from xml.etree import ElementTree as ET

from navigation import adb, find

app="io.github.cute_rui.pixiu"
root=Path(os.environ["RUNNER_TEMP"])
data="/data/user/0/"+app
token=uuid.uuid4().hex

def setup():
    # Secrets never appear in apk assets, command arguments or screenshots.
    os.umask(0o077)
    material=dict(line.split("=",1) for line in (root/"device-material").read_text().splitlines() if "=" in line)
    url=urlsplit(material["url"])
    host=url.hostname+":"+str(url.port or (443 if url.scheme=="https" else 80))
    config={"Name":"pixiu-ci","PrivateKey":material["key"],"WgIface":"wt0",
            "ManagementURL":{"Scheme":url.scheme,"Host":host,"Path":url.path,"RawQuery":url.query,
                             "Fragment":url.fragment,"ForceQuery":False,"OmitHost":False}}
    (root/"netbird.cfg").write_text(json.dumps(config))
    prefs=ET.Element("map")
    ET.SubElement(prefs,"string",name="profile").text=(root/"sjc-profile.yaml").read_text()
    ET.ElementTree(prefs).write(root/"pixiu.native.xml", encoding="utf-8", xml_declaration=True)
    adb("install","signed/pixiu-android-x86_64.apk")
    uid=adb("shell","stat","-c","%u",data).decode().strip()
    assert uid.isdigit() and int(uid)>=10000
    for folder,filename in [("files","netbird.cfg"),("shared_prefs","pixiu.native.xml")]:
        target=f"{data}/{folder}"
        adb("shell","mkdir","-p",target)
        adb("push",root/filename,target+"/"+filename)
        adb("shell","chown","-R",uid+":"+uid,target)
        adb("shell","chmod","600",target+"/"+filename)
        adb("shell","restorecon","-RF",target)
    adb("shell","appops","set",app,"ACTIVATE_VPN","allow")
    adb("shell","am","start","-W","-n",app+"/io.netbird.client.PixiuActivity")

def probe():
    # Use the guest shell UID. The VPN owner is intentionally outside the tunnel.
    cmd=(f"(printf 'GET /anything/{token} HTTP/1.0\\r\\nHost:httpbin.org\\r\\nConnection:close\\r\\n\\r\\n'; "
         "sleep 5) | toybox nc -w 10 -q 10 probe.pixiu.test 80")
    try:
        result=subprocess.run(["adb","shell",cmd],capture_output=True,timeout=20)
        return token.encode() in result.stdout
    except subprocess.TimeoutExpired:
        return False

try:
    setup()
    find("连接网络")
    if probe(): raise RuntimeError("Unexpected route before VPN consent")
    print("Baseline probe absent",flush=True)
    find("连接网络",True)
    find("已连接",attempts=40)
    print("NetBird connected",flush=True)
    time.sleep(5)
    find("出口",True)
    find("sjc",True)
    find("出口已启用",attempts=24)
    print("Exit selected in Pixiu",flush=True)
    for _ in range(9):
        if probe():
            print("DNS and HTTP returned the expected token through the SS exit")
            break
        time.sleep(2)
    else:
        raise RuntimeError("Exit did not return the token")
finally:
    subprocess.run(["adb","shell","pm","clear",app],capture_output=True)
    for filename in ["device-material","peer-material","netbird.cfg","pixiu.native.xml","sjc-profile.yaml"]:
        (root/filename).unlink(missing_ok=True)
