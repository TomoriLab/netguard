#!/usr/bin/env python3
"""Validate the system unit without installing a persistent service."""
import os
from pathlib import Path
import subprocess
import tempfile


def run(*args, check=True):
    return subprocess.run(args, check=check, text=True, stdout=subprocess.PIPE)


def main():
    root = Path(__file__).resolve().parents[2]
    here = root / "deploy/systemd/compose"
    if os.geteuid() != 0:
        raise SystemExit("Root is required for the disposable system service trial")
    runtime = Path("/run")
    ctl = ["systemctl"]
    docker = ["docker", "--host", f"unix://{runtime}/docker.sock"]
    run(*ctl, "is-active", "--quiet", "docker.service")
    unit_dir = runtime / "systemd/system"
    unit_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="netguard-trial-", dir=runtime) as temp:
        fixture = Path(temp)
        name = fixture.name
        release = fixture / "Release With Spaces"
        release.mkdir()
        for filename in ("compose.yaml", "compose.release.yaml"):
            (release / filename).write_bytes((root / filename).read_bytes())
        project = f"netguard-{name}"
        unit = f"netguard-compose@{name}.service"
        path = unit_dir / unit
        policy = fixture / "client.policy"
        policy.write_bytes((root / "demo/client.policy").read_bytes())
        compose = [*docker, "compose", "-p", project, "-f", str(release / "compose.yaml"),
                   "-f", str(release / "compose.release.yaml")]
        lines = (here / "netguard-compose@.service").read_text().splitlines()
        lines = [line for line in lines if not line.startswith("EnvironmentFile=")]
        with path.open("x") as trial:
            trial.write("\n".join(lines) + f'\n[Service]\nEnvironment="NETGUARD_PROJECT_DIR={release}" "NETGUARD_POLICY_DIR={fixture}"\n')

        def ids():
            return tuple(run(*compose, "ps", "-q", service).stdout.strip() for service in ("app", "guard"))

        def verify_ports():
            run(*compose, "exec", "-T", "guard", "netguard", "status", "/etc/netguard/client.policy")
            for port, allowed in ((8080, True), (8081, False)):
                result = subprocess.run([*compose, "exec", "-T", "app", "wget", "-T", "2", "-O", "-",
                                         f"http://192.0.2.2:{port}/"], capture_output=True, text=True)
                if allowed:
                    assert result.returncode == 0 and result.stdout.strip() == "ready", result
                else:
                    assert result.returncode and "timed out" in result.stderr, result

        def empty():
            label = f"label=com.docker.compose.project={project}"
            assert not run(*docker, "ps", "-aq", "--filter", label).stdout.strip()
            assert not run(*docker, "network", "ls", "-q", "--filter", label).stdout.strip()

        try:
            run(*ctl, "daemon-reload")
            run("systemd-analyze", "verify", str(path))
            start = run(*ctl, "start", unit, check=False)
            if start.returncode:
                journal = run("journalctl", "-b", "-u", unit, "-n", "100", "--no-pager").stdout
                raise AssertionError(f"{unit} failed to start:\n{journal}")
            assert run(*ctl, "show", "-p", "SubState", "--value", unit).stdout.strip() == "exited"
            verify_ports()
            print("PASS startup and both HTTP probes", flush=True)
            app, guard = ids()
            run(*compose, "stop", "--timeout", "3", "app")
            assert run(*docker, "inspect", "-f", "{{.State.Running}}", app).stdout.strip() == "false"
            run(*ctl, "is-active", "--quiet", unit)
            print("OBSERVED active system unit after app stopped", flush=True)
            run(*ctl, "restart", unit)
            next_app, next_guard = ids()
            assert next_app and next_guard and next_app != app and next_guard != guard
            verify_ports()
            print("PASS coordinated restart and both HTTP probes", flush=True)
            run(*ctl, "stop", unit)
            empty()
            print("PASS stop removed project containers and network", flush=True)
            policy.write_text("invalid policy\n")
            assert run(*ctl, "start", unit, check=False).returncode
            assert run(*ctl, "show", "-p", "Result", "--value", unit).stdout.strip() == "exit-code"
            journal = run("journalctl", "-u", unit, "-o", "cat", "--no-pager").stdout
            assert "dependency" in journal, journal
            empty()
            print("PASS invalid policy failed startup and cleaned up", flush=True)
        finally:
            run(*ctl, "stop", unit, check=False)
            run(*ctl, "reset-failed", unit, check=False)
            path.unlink()
            run(*ctl, "daemon-reload")


if __name__ == "__main__":
    main()
