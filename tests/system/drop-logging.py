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
import time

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


def fixture_ports(binary):
    return subprocess.check_output(["unshare", "--net", sys.executable, str(SCRIPT),
                                    str(binary), "--fixture"], text=True, timeout=15).split()


def read_packets(binary, direction, count):
    return subprocess.check_output([binary, "logs", "--direction", direction, "--lines", str(count)],
                                   text=True, timeout=10).splitlines()


def verify_follow(binary):
    # Wait for a retained record to reach stdout before sending the next fixture's packets.
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "follow.log"
        with path.open("w") as output:
            follower = subprocess.Popen([binary, "logs", "--direction", "out", "--lines", "1", "--follow"],
                                        stdout=output)
            def wait_for(predicate):
                deadline = time.monotonic() + 5
                while time.monotonic() < deadline:
                    if follower.poll() is not None:
                        raise RuntimeError(f"logs --follow exited with {follower.returncode}")
                    if predicate(path.read_text().splitlines()):
                        return
                    time.sleep(.05)
                raise RuntimeError("timed out waiting for logs --follow output")

            try:
                wait_for(bool)
                sport, _, _, outgoing = fixture_ports(binary)
                wait_for(lambda lines: any(f"SPT={sport} " in line and f"DPT={outgoing} " in line
                                           for line in lines))
                assert all("[NETGUARD DROP OUT] " in line for line in path.read_text().splitlines())
            finally:
                follower.terminate()
                follower.wait(timeout=5)


def trial(binary, enabled):
    before = collections.Counter(kernel_lines())
    sport, allowed, incoming, outgoing = fixture_ports(binary)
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
        cli_lines = read_packets(binary, direction.lower(), 1000)
        assert all(f"[NETGUARD DROP {direction}] " in line for line in cli_lines)
        cli_matches = [line for line in cli_lines if f"SPT={sport} " in line
                       and f"DPT={port} " in line and "PROTO=UDP " in line]
        if len(cli_matches) != len(matches):
            raise RuntimeError(f"logs CLI returned {len(cli_matches)} {direction} records, dmesg found {len(matches)}")
        if matches:
            assert len(read_packets(binary, direction.lower(), 1)) == 1
            print(matches[0])
    if enabled:
        verify_follow(binary)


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
