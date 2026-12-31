#!/usr/bin/env python3
"""Start only the installed FlowMap package, using the user's Android platform-tools."""
import argparse
import re
import shutil
import subprocess
import sys
import time

PACKAGE = "io.flowmap.app"


def main():
    cli = argparse.ArgumentParser(description="FlowMap USB / wireless ADB activation")
    cli.add_argument("--serial", help="adb device serial, or wireless IP:port")
    cli.add_argument("--pair", metavar="IP:PORT", help="wireless pairing address (separate from connect)")
    cli.add_argument("--connect", metavar="IP:PORT", help="wireless debugging address")
    cli.add_argument("--uinput", action="store_true", help="run native daemon on devices with uinput access")
    args = cli.parse_args()
    adb = shutil.which("adb")
    if not adb:
        sys.exit("Install Android platform-tools and add adb to PATH.")
    if args.pair:
        subprocess.run([adb, "pair", args.pair], check=True)
    if args.connect:
        subprocess.run([adb, "connect", args.connect], check=True)
    device = args.serial or args.connect
    cmd = [adb] + (["-s", device] if device else [])

    def shell(command):
        return subprocess.check_output(cmd + ["shell", command], text=True).strip()

    uid_info = shell("pm list packages -U " + PACKAGE)
    match = re.search(r"^package:io\.flowmap\.app\s+uid:(\d+)", uid_info, re.M)
    apk = shell("pm path " + PACKAGE).splitlines()
    if not match or not apk:
        sys.exit("Install and open FlowMap first (primary Android user).")
    uid = int(match[1])
    base = apk[0].removeprefix("package:")
    if not re.fullmatch(r"/data/app/[a-zA-Z0-9/_.=+~-]+/base\.apk", base):
        sys.exit("Unsupported installation path. Use the universal GitHub APK.")
    folder = base.rsplit("/", 1)[0] + "/lib/"
    arch = next((a for a in ("arm64", "arm") if shell(f"test -f {folder}{a}/libmappingd.so && echo ok || echo no") == "ok"), None)
    if not arch:
        sys.exit("No readable native libraries. Check APK ABI and native extraction.")
    lib = folder + arch
    if args.uinput:
        command = f"{lib}/libflowdaemon.so {uid}"
    else:
        app_process = "app_process64" if arch == "arm64" else "app_process32"
        command = f"env CLASSPATH={base} {app_process} /system/bin io.flowmap.app.Bridge {uid} {lib}/libmappingd.so"
    pid = shell(f"nohup {command} </dev/null >/dev/null 2>&1 & echo $!")
    if not pid.isdecimal():
        sys.exit("Could not launch the authorized helper.")
    time.sleep(1)
    if shell(f"kill -0 {pid} 2>/dev/null && echo ok || echo no") != "ok":
        sys.exit("Helper exited. Check if already active or run Shizuku instead.")
    print("FlowMap started. Verify device count and test canvas on the phone.")


if __name__ == "__main__":
    main()
