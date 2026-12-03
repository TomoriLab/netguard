#!/usr/bin/env python3
"""Enter one rootless workload's network namespace with a host-owned NetGuard."""
import argparse
import array
import fcntl
import os
from pathlib import Path
import stat
import sys

# These nsfs ioctls are defined in linux/nsfs.h.
NS_GET_USERNS = 0xB701
NS_GET_OWNER_UID = 0xB704


def trusted_file(value):
    path = Path(value)
    if not path.is_absolute() or ".." in path.parts:
        raise ValueError(f"expected an absolute administrator-owned path: {path}")
    for parent in reversed(path.parents):
        info = parent.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
            raise ValueError(f"untrusted deployment directory: {parent}")
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022:
        raise ValueError(f"untrusted deployment file: {path}")
    return str(path)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--uid", required=True, type=int, help="approved host UID of the rootless daemon owner")
    parser.add_argument("--pid", required=True, type=int, help="anchor PID as seen from this host")
    parser.add_argument("--binary", required=True)
    parser.add_argument("--policy", required=True)
    parser.add_argument("--action", choices=("check", "apply", "status", "guard"), required=True)
    args = parser.parse_args()
    if os.geteuid() != 0 or Path("/proc/self/uid_map").read_text().split() != ["0", "0", "4294967295"]:
        raise ValueError("host root is required")
    if args.uid <= 0 or args.pid <= 1:
        raise ValueError("expected a non-root host UID and an anchor PID greater than one")
    binary = trusted_file(args.binary)
    policy = trusted_file(args.policy)
    netfd = os.open(f"/proc/{args.pid}/ns/net", os.O_RDONLY)
    try:
        if os.path.samestat(os.fstat(netfd), os.stat("/proc/1/ns/net")):
            raise ValueError("refusing PID 1's network namespace")
        owner_fd = fcntl.ioctl(netfd, NS_GET_USERNS)
        try:
            if os.path.samestat(os.fstat(owner_fd), os.stat("/proc/self/ns/user")):
                raise ValueError("expected a network namespace owned by a child user namespace")
            uid = array.array("I", [0])
            fcntl.ioctl(owner_fd, NS_GET_OWNER_UID, uid, True)
            if uid[0] != args.uid:
                raise ValueError(f"network namespace owner UID {uid[0]} differs from approved UID {args.uid}")
        finally:
            os.close(owner_fd)
        # nsenter opens this inherited fd, so PID exit/reuse cannot retarget the operation.
        os.set_inheritable(netfd, True)
        environment = {"PATH": "/usr/sbin:/usr/bin:/sbin:/bin", "LANG": "C"}
        for key in ("NOTIFY_SOCKET", "NETGUARD_REQUIRE_APPARMOR", "NETGUARD_REQUIRE_SELINUX_TYPE"):
            if key in os.environ:
                environment[key] = os.environ[key]
        os.execvpe("nsenter", ["nsenter", f"--net=/proc/self/fd/{netfd}", "--",
                               binary, args.action, policy], environment)
    finally:
        os.close(netfd)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"netguard namespace entry refused: {error}")
