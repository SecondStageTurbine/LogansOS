# SPDX-License-Identifier: MPL-2.0
"""Boot the Lenovo run image in QEMU and require Arthur's sized READY line.

The run image (.github/workflows/lenovo-run-image.yml) carries Arthur's pinned
model as a boot module. This boots that exact ISO under QEMU (UEFI, no
network), waits for the desktop's Home to come up, types "hi" and Enter on the
PS/2 keyboard (which starts Arthur), and requires the window manager's READY
line to name the pinned model's size and the load bound computed from it:

    DESKTOP arthur ready model_bytes=669799936 load_bound_ms=279750

669,799,936 B is the pinned .neom (boot_model_logic::QWEN25_05B_BYTES, PR
#251). The bound is libneo::arthur_ready's 120 s floor plus 0.25 s per MiB
(639 MiB). Before #251, an image prints model_bytes=18446744073709551615 (the
size unknown) and a 1,144,000 ms bound, and this check fails, as it should.

Usage: lenovo-image-boot-check.py <iso> <ovmf-code> <serial-log>
Exit 0 on the exact line; 1 otherwise. Prints the evidence lines.
"""

import os
import socket
import subprocess
import sys
import tempfile
import time

WANT = "DESKTOP arthur ready model_bytes=669799936 load_bound_ms=279750"
# The desktop's Home is up; Arthur starts on the first intent typed there.
HOME_UP = "DESKTOP intro shown"
# QEMU under TCG reaches Home in a few minutes; Arthur's load bound is 280 s.
BOOT_LIMIT_S = 1200
READY_LIMIT_S = 900


def main() -> int:
    iso, ovmf, serial_log = sys.argv[1], sys.argv[2], sys.argv[3]
    mon = os.path.join(tempfile.mkdtemp(prefix="lenovo-check-"), "mon.sock")
    args = [
        "qemu-system-x86_64",
        "-machine", "q35",
        "-m", "6G",
        "-smp", "4",
        "-cpu", "max",
        "-drive", f"if=pflash,format=raw,readonly=on,file={ovmf}",
        "-cdrom", iso,
        "-display", "none",
        "-no-reboot",
        "-nic", "none",
        "-device", "qemu-xhci,id=xhci",
        "-serial", "stdio",
        "-monitor", f"unix:{mon},server,nowait",
    ]
    qemu = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)

    def monitor(cmd: str) -> None:
        s = socket.socket(socket.AF_UNIX)
        s.connect(mon)
        time.sleep(0.3)
        s.recv(4096)
        s.sendall((cmd + "\n").encode())
        time.sleep(0.4)
        s.close()

    t0 = time.time()
    typed_at = None
    ready = None
    with open(serial_log, "w") as out:
        assert qemu.stdout is not None
        for raw in qemu.stdout:
            line = raw.decode(errors="replace").rstrip()
            out.write(f"{time.time() - t0:8.2f} {line}\n")
            out.flush()
            if typed_at is None and HOME_UP in line:
                time.sleep(5)
                for key in ("h", "i", "ret"):
                    monitor(f"sendkey {key}")
                    time.sleep(0.5)
                typed_at = time.time()
                print(f"[check] Home up at {typed_at - t0:.0f} s; typed hi + Enter", flush=True)
            if "DESKTOP arthur ready" in line:
                ready = line[line.index("DESKTOP arthur ready"):]
                break
            if typed_at is None and time.time() - t0 > BOOT_LIMIT_S:
                break
            if typed_at is not None and time.time() - typed_at > READY_LIMIT_S:
                break
    qemu.kill()
    qemu.wait()
    if typed_at is None:
        print(f"::error::Home never came up within {BOOT_LIMIT_S} s ({HOME_UP!r} not seen)")
        return 1
    if ready is None:
        print(f"::error::no 'DESKTOP arthur ready' line within {READY_LIMIT_S} s of typing")
        return 1
    print(f"[check] {ready}")
    if ready.strip() != WANT:
        print(f"::error::Arthur's READY line is not the pinned model's: want {WANT!r}")
        return 1
    print("[check] PASS: Arthur's READY names the pinned model's size and bound")
    return 0


if __name__ == "__main__":
    sys.exit(main())
