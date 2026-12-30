"""Require a real KVM suspend event, guest wake and clean firmware shutdown."""
import json
from pathlib import Path
import socket
import subprocess
import sys
import time


def command(stream, name):
    stream.write(json.dumps({"execute": name}).encode() + b"\n")
    while True:
        reply = json.loads(stream.readline())
        if "event" not in reply:
            return reply["return"]


def exercise(kernel, machine, firmware):
    monitor = Path("power.qmp")
    monitor.unlink(missing_ok=True)
    argv = ["qemu-system-x86_64", "-machine", machine + ",accel=kvm", "-cpu", "host",
            "-m", "1024", "-smp", "2", "-display", "none", "-nic", "none",
            "-serial", "stdio", "-qmp", f"unix:{monitor},server=on,wait=off",
            "-kernel", kernel, "-initrd", "power.cpio", "-append",
            "console=ttyS0 quiet panic=-1", "-no-reboot", *firmware]
    with open("console", "wb") as out, subprocess.Popen(argv, stdout=out) as vm:
        try:
            # UEFI firmware takes most of this on a busy machine.
            deadline = time.monotonic() + 90
            while not monitor.exists():
                if vm.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("QEMU monitor unavailable")
                time.sleep(0.1)
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(5)
                sock.connect(str(monitor))
                with sock.makefile("rwb", buffering=0) as stream:
                    json.loads(stream.readline())
                    command(stream, "qmp_capabilities")
                    while command(stream, "query-status")["status"] != "suspended":
                        if time.monotonic() > deadline:
                            raise RuntimeError("Guest did not enter deep sleep")
                        time.sleep(0.15)
                    command(stream, "system_wakeup")
            vm.wait(timeout=25)
        finally:
            if vm.poll() is None:
                vm.kill()
                vm.wait()
    console = Path("console").read_bytes()
    markers = (b"[deep]", b"A5OS_RESUMED", b"reboot: Power down")
    if vm.returncode or b"Kernel panic" in console or not all(m in console for m in markers):
        raise RuntimeError(f"{machine} did not power off cleanly after wake")
    print(f"{machine} passed suspend, resume and shutdown")


if __name__ == "__main__":
    exercise(sys.argv[1], "pc", [])
    exercise(sys.argv[1], "q35", [
        "-drive", "if=pflash,format=raw,unit=0,file=/usr/share/OVMF/OVMF_CODE_4M.fd,readonly=on",
        "-drive", "if=pflash,format=raw,unit=1,file=vars.fd",
    ])
