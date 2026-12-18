"""Package the two Rust binaries and only the pinned upstream CLI/daemon executables."""
import gzip
import os
import hashlib
import platform
import plistlib
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import zipfile

system = {"linux":"linux", "win32":"windows", "darwin":"darwin"}[sys.platform]
arch = {"aarch64":"arm64","arm64":"arm64","amd64":"amd64","x86_64":"amd64"}[platform.machine().lower()]
target = system + "_" + arch
checksums = {
    "linux_amd64": ("968da59cf5b510f9a87f571d5e74ec191d1df768476dd256429fdbf99a62df0c",
                    "306f81e723e60ce6b828899a6fe83e1d00e9ecefb2dc8d4d849312a5bc00efdc"),
    "darwin_arm64": ("d2d40c6d3a1fa70ad53ac03f5a6bd5f1a248d3971d465131bacf9931205c24c0",
                     "3312a6780652c622890fd4357c6a853bbf865464fd047ac7b7f52dab8de18652"),
    "windows_amd64": ("28aa705767aa6e74c5c7fc5348d21239b0a2b5eca4a5cfbf97521cdcfeb69021",
                      "00549b347d8e124600e46cac67d59293358454f465e9d86d2511567da56b7029"),
}
nb_digest, mh_digest = checksums[target]
base = Path(os.environ["RUNNER_TEMP"]) / "pixiu-distribution"
root = base / "package" / "Pixiu"
exe = root
suffix = ".exe" if system == "windows" else ""
if system == "darwin":
    exe = root / "Pixiu.app/Contents/MacOS"
exe.mkdir(parents=True)
for name in ("pixiu-ui", "pixiu"):
    shutil.copy2(Path("target") / "release" / (name+suffix), exe)

def fetch(url, filename, digest):
    path = base / filename
    subprocess.run(["curl","-fsSL","--retry","4","--retry-all-errors",url,"-o",str(path)],check=True)
    if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise RuntimeError("Checksum mismatch for "+filename)
    return path

archive = fetch("https://github.com/netbirdio/netbird/releases/download/v0.85.1/"
                f"netbird_0.85.1_{target}.tar.gz", "netbird.tar.gz", nb_digest)
with tarfile.open(archive) as src:
    member, = (n for n in src if n.isfile() and Path(n.name).name == "netbird"+suffix)
    (exe / ("netbird"+suffix)).write_bytes(src.extractfile(member).read())

flavor = "amd64-v1" if arch == "amd64" else arch
ext = "zip" if suffix else "gz"
archive = fetch("https://github.com/MetaCubeX/mihomo/releases/download/v1.19.32/"
                f"mihomo-{system}-{flavor}-v1.19.32.{ext}", "mihomo."+ext, mh_digest)
if suffix:
    with zipfile.ZipFile(archive) as src:
        member, = (n for n in src.namelist() if n.endswith(".exe") and Path(n).name.startswith("mihomo"))
        (exe/"mihomo.exe").write_bytes(src.read(member))
else:
    with gzip.open(archive) as src:
        (exe/"mihomo").write_bytes(src.read())
for name in ["mihomo","netbird"]:
    (exe/(name+suffix)).chmod(0o755)
expected = {name+suffix for name in ("pixiu","pixiu-ui","netbird","mihomo")}
assert {p.name for p in exe.iterdir()} == expected
cli = str(exe / ("pixiu" + suffix))
version = subprocess.check_output([cli, "--version"], text=True).strip()
if version != "pixiu " + os.environ["PIXIU_VERSION_NAME"]:
    raise RuntimeError("Unexpected CLI version: " + version)
subprocess.run([cli, "nb", "version"], check=True)
subprocess.run([str(exe/("mihomo"+suffix)), "-v"], check=True)

shutil.copyfile("../netbird/LICENSE",root/"LICENSE-NetBird.txt")
shutil.copyfile("LICENSE-Mihomo.txt",root/"LICENSE-Mihomo.txt")
shutil.copyfile("README.md",root/"README.md")
if system == "darwin":
    contents = exe.parent
    (contents/"Info.plist").write_bytes(plistlib.dumps({
        "CFBundleIdentifier":"io.github.cute-rui.pixiu", "CFBundleExecutable":"pixiu-ui",
        "CFBundleDisplayName":"Pixiu","CFBundleName":"Pixiu","CFBundlePackageType":"APPL",
        "CFBundleVersion":os.environ["GITHUB_RUN_NUMBER"],"CFBundleShortVersionString":os.environ["PIXIU_VERSION"],
        "PixiuVersion":os.environ["PIXIU_VERSION_NAME"],"CFBundleIconFile":"Pixiu.icns",
        "NSHighResolutionCapable":True,
    }))
    resources=contents/"Resources"
    resources.mkdir()
    subprocess.run(["swift","Icon.swift","mac",str(resources)],check=True)
    subprocess.run(["codesign","--force","--sign","-",str(contents.parent)],check=True)
    subprocess.run(["codesign","--verify","--deep",str(contents.parent)],check=True)
dest = base / "dist"
dest.mkdir(exist_ok=True)
shutil.make_archive(str(dest/("pixiu-"+system+"-"+arch)), "zip" if suffix else "gztar", root.parent,root.name)
