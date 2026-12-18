"""Bound simulator startup separately from the application test."""
import json
from pathlib import Path
import subprocess
import os
import sys
import time

def simctl(*args, timeout=40):
    return subprocess.run(["xcrun", "simctl", *args], timeout=timeout, check=True,
                          capture_output=True, text=True).stdout

def read_simulator(*args):
    # On a cold runner simctl can stall even after bootstatus returns.
    # Only retry reads. In particular, never relaunch a failed app.
    try:
        return simctl(*args, timeout=60)
    except subprocess.TimeoutExpired:
        print("Retrying simulator query", args[0], flush=True)
        return simctl(*args, timeout=90)

devices = json.loads(read_simulator("list", "devices", "available", "--json"))["devices"]
phones = [d for version in sorted(devices, reverse=True) if ".iOS-" in version
          for d in devices[version] if "iPhone" in d["name"]]
for phone in phones[:2]:
    udid=phone["udid"]
    print("Booting",phone["name"],flush=True)
    try:
        simctl("bootstatus",udid,"-b",timeout=240)
    except (subprocess.CalledProcessError,subprocess.TimeoutExpired) as err:
        print("Simulator startup failed",str(err),flush=True)
        try:
            simctl("shutdown",udid,timeout=20)
        except subprocess.SubprocessError:
            pass
        continue
    break
else:
    raise SystemExit("No iPhone simulator finished booting")

app,bundle=sys.argv[1:]
try:
    print("Installing the application",flush=True)
    simctl("install",udid,app,timeout=150)
    container=Path(read_simulator("get_app_container",udid,bundle,"data").strip())
    ready=container/"tmp/pixiu-dashboard"
    ready.unlink(missing_ok=True)
    print("Launching Pixiu and waiting for Rust to query the Swift host",flush=True)
    launch=simctl("launch","--terminate-running-process",udid,bundle,timeout=150)
    pid=int(launch.strip().rsplit(":",1)[-1])
    for _ in range(90):
        os.kill(pid,0)
        if ready.exists() and ready.read_text()==str(pid):
            time.sleep(4)
            os.kill(pid,0)
            screenshot = Path("native-ios.png")
            screenshot.unlink(missing_ok=True)
            read_simulator("io", udid, "screenshot", str(screenshot))
            os.kill(pid, 0)
            if not screenshot.is_file() or not screenshot.stat().st_size:
                raise RuntimeError("Simulator produced no dashboard screenshot")
            print("Dashboard mounted and host request received",flush=True)
            break
        time.sleep(1)
    else:
        raise RuntimeError("No Rust dashboard request from the current process")
except Exception as err:
    if isinstance(err,subprocess.CalledProcessError):
        print(err.stderr)
    reports=Path.home()/"Library/Logs/DiagnosticReports"
    for report in sorted(reports.glob("Pixiu-*.ips"))[-2:]:
        print(report.read_text(errors="replace")[:3200])
    try:
        simctl("io",udid,"screenshot","native-ios.png")
    except subprocess.SubprocessError:
        pass
    raise
finally:
    try:
        simctl("shutdown",udid,timeout=45)
    except subprocess.SubprocessError:
        print("Simulator did not finish shutting down")
