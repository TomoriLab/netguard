#!/usr/bin/env python3
"""Send UDP packets inside a fresh netns and check the host's real kernel ring buffer."""
import argparse
import collections
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile

SYSCTL = Path("/proc/sys/net/netfilter/nf_log_all_netns")
SCRIPT = Path(__file__).resolve()


def fixture(binary):
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    with tempfile.TemporaryDirectory() as tmp, socket.socket(type=socket.SOCK_DGRAM) as sender:
        receivers = [socket.socket(type=socket.SOCK_DGRAM) for _ in range(3)]
        try:
            for receiver in receivers:
                receiver.bind(("127.0.0.1", 0))
                receiver.settimeout(.15)
            ports = [s.getsockname()[1] for s in receivers]
            sender.bind(("127.0.0.2", 0))
            policy = Path(tmp) / "fixture.policy"
            policy.write_text(f"""input default drop
output default drop
input log-drops
output log-drops
output allow udp 127.0.0.1 {ports[0]}
input allow udp 127.0.0.2 {ports[0]}
output allow udp 127.0.0.1 {ports[1]}
""")
            subprocess.run([binary, "apply", str(policy)], check=True)
            sender.sendto(b"allowed", ("127.0.0.1", ports[0]))
            assert receivers[0].recv(16) == b"allowed"
            for index in (1, 2):
                for _ in range(20):
                    try:
                        sender.sendto(b"blocked", ("127.0.0.1", ports[index]))
                    except PermissionError:
                        pass
                try:
                    receivers[index].recv(16)
                except TimeoutError:
                    continue
                raise RuntimeError("unexpected UDP delivery")
            print(sender.getsockname()[1], *ports)
        finally:
            for receiver in receivers:
                receiver.close()


def kernel_lines():
    return subprocess.check_output(["dmesg", "--color=never"], text=True).splitlines()


def trial(binary, enabled):
    before = collections.Counter(kernel_lines())
    ports = subprocess.check_output(["unshare", "--net", sys.executable, str(SCRIPT),
                                     str(binary), "--fixture"], text=True).split()
    sport, allowed, incoming, outgoing = ports
    after = collections.Counter(kernel_lines())
    records = [line for line in (after - before).elements()
               if "[NETGUARD DROP " in line and f"SPT={sport} " in line and "PROTO=UDP " in line]
    if any(f"DPT={allowed} " in line for line in records):
        raise RuntimeError("allowed packet produced a drop record")
    for direction, port in (("IN", incoming), ("OUT", outgoing)):
        matches = [line for line in records if f"[NETGUARD DROP {direction}] " in line
                   and f"DPT={port} " in line]
        if (enabled and not 0 < len(matches) <= 10) or (not enabled and matches):
            raise RuntimeError(f"unexpected {direction} record count: {len(matches)}")
        print(f"nf_log_all_netns={int(enabled)} {direction}: {len(matches)} kernel records for 20 blocked datagrams")
        if matches:
            print(matches[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--temporary-host-opt-in", action="store_true",
                        help="temporarily allow logging from all host network namespaces, then restore the initial setting")
    parser.add_argument("--fixture", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if args.fixture:
        fixture(binary)
        return
    if os.geteuid() != 0:
        parser.error("root in the initial network namespace is required")
    original = SYSCTL.read_text().strip()
    if original == "0" and not args.temporary_host_opt_in:
        parser.error("host kernel logging from private namespaces is disabled; use --temporary-host-opt-in for a bounded test")
    if original != "0":
        trial(binary, True)
        return
    trial(binary, False)
    try:
        SYSCTL.write_text("1\n")
        trial(binary, True)
    finally:
        SYSCTL.write_text(original + "\n")
        print(f"Restored nf_log_all_netns={SYSCTL.read_text().strip()}")


if __name__ == "__main__":
    main()
