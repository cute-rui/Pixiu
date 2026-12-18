"""Carry managed configuration declarations without shipping the app's resources."""
from pathlib import Path
from xml.etree import ElementTree as ET
import shutil, sys

res = Path("android-client/app/src/main/res")
out = Path(sys.argv[1])
(out/"xml").mkdir(parents=True, exist_ok=True)
shutil.copy(res/"xml/app_restrictions.xml",out/"xml")
for folder in res.glob("values*"):
    result = ET.Element("resources")
    for file in folder.glob("*.xml"):
        for item in ET.parse(file).getroot():
            if item.get("name","").startswith("restriction_"):
                result.append(item)
    if len(result):
        (out/folder.name).mkdir(exist_ok=True)
        ET.ElementTree(result).write(out/folder.name/"policy.xml",encoding="utf-8")
