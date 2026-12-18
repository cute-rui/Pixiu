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

devices = json.loads(simctl("list", "devices", "available", "--json"))["devices"]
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
    simctl("install",udid,app,timeout=100)
    container=Path(simctl("get_app_container",udid,bundle,"data").strip())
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
            # A cold simulator can stall the first simctl io request even
            # after the host is ready. Retry only that request on the same PID.
            screenshot = Path("native-ios.png")
            for attempt in range(2):
                screenshot.unlink(missing_ok=True)
                try:
                    simctl("io", udid, "screenshot", str(screenshot), timeout=60)
                    break
                except subprocess.TimeoutExpired:
                    os.kill(pid, 0)
                    if attempt:
                        raise
                    print("Retrying simulator capture", flush=True)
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
