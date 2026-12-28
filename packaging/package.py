"""Package the release binary on the platform where it was built."""
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tarfile
import zipfile
import tempfile

root=Path(__file__).resolve().parents[1]
dist=root/"dist"
dist.mkdir(exist_ok=True)
os_name={"win32":"Windows","darwin":"macOS","linux":"Linux"}[sys.platform]
arch=platform.machine().lower().replace("amd64","x86_64").replace("aarch64","arm64")
stem=f"Primed3D-{os_name}-{arch}"
exe=".exe" if sys.platform=="win32" else ""
binary=root/"target"/"release"/("primed-desktop"+exe)
# A smoke-test executable exits after one frame capture. Always rebuild the normal binary.
subprocess.run(["cargo","build","--locked","--release","-p","primed-desktop"],cwd=root,check=True)
with tempfile.TemporaryDirectory(dir=dist) as tmp:
    stage=Path(tmp)/"Primed3D"
    stage.mkdir()
    for doc in ["LICENSE","DESKTOP.md","NOTICE"]:
        shutil.copy2(root/doc,stage/doc)
    if sys.platform=="darwin":
        app=stage/"Primed3D.app"
        contents=app/"Contents"
        (contents/"MacOS").mkdir(parents=True)
        shutil.copy2(binary,contents/"MacOS"/"Primed3D")
        with (contents/"Info.plist").open("wb") as fp:
            plistlib.dump(dict(CFBundleDisplayName="Primed3D",CFBundleExecutable="Primed3D",
                CFBundleIdentifier="net.3drevolution.primed3d",CFBundleName="Primed3D",
                CFBundlePackageType="APPL",CFBundleShortVersionString="0.1.0",
                CFBundleVersion="1",NSHighResolutionCapable=True),fp)
        subprocess.run(["codesign","--force","--sign","-",str(app)],check=True)
        dest=dist/(stem+".zip")
        subprocess.run(["ditto","-c","-k","--keepParent",str(stage),str(dest)],check=True)
    elif sys.platform=="linux":
        shutil.copy2(binary,stage/"Primed3D")
        dest=dist/(stem+".tar.gz")
        with tarfile.open(dest,"w:gz") as archive:
            archive.add(stage,arcname="Primed3D")
    else:
        shutil.copy2(binary,stage/"Primed3D.exe")
        dest=dist/(stem+".zip")
        with zipfile.ZipFile(dest,"w",zipfile.ZIP_DEFLATED) as archive:
            for p in stage.iterdir():
                archive.write(p,"Primed3D/"+p.name)
        shutil.copy2(binary,dist/"Primed3D.exe")
print(dest)
