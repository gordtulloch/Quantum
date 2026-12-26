"""Download ZWO's camera and filter wheel libraries from ZWO and put the DLLs beside the
programs (Windows x64).

    python scripts/get_zwo_sdk.py [folder]      (default: target/release)

The libraries are ZWO's, under ZWO's licence, and are not part of this repository.
"""

import io
import os
import sys
import urllib.request
import zipfile

SOURCE = "https://dl.zwoastro.com/software?app={}&platform=windows86&region=Overseas"
# download name, inner archive, file wanted
LIBRARIES = [
    ("DeveloperCameraSdk", "ASI_Windows_SDK", "lib/x64/ASICamera2.dll"),
    ("DeveloperEfwSdk", "EFW_Windows_SDK", "lib/x64/Release/EFW_filter.dll"),
]


def fetch(app, inner, wanted, folder, local=None):
    if local:
        data = open(local, "rb").read()
    else:
        print(f"downloading {app} from ZWO ...")
        with urllib.request.urlopen(SOURCE.format(app), timeout=600) as reply:
            data = reply.read()
    outer = zipfile.ZipFile(io.BytesIO(data))
    name = next(n for n in outer.namelist() if inner in n and n.endswith(".zip"))
    archive = zipfile.ZipFile(io.BytesIO(outer.read(name)))
    member = next(n for n in archive.namelist() if n.replace("\\", "/").endswith(wanted))
    target = os.path.join(folder, os.path.basename(wanted))
    with open(target, "wb") as out:
        out.write(archive.read(member))
    print(f"wrote {target} (from {name})")


def main():
    folder = sys.argv[1] if len(sys.argv) > 1 else os.path.join("target", "release")
    os.makedirs(folder, exist_ok=True)
    # Already downloaded archives can be given instead: ... folder asi.zip efw.zip
    local = sys.argv[2:4] if len(sys.argv) >= 4 else [None, None]
    for (app, inner, wanted), archive in zip(LIBRARIES, local):
        fetch(app, inner, wanted, folder, archive)


main()
