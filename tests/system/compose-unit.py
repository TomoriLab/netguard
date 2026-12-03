#!/usr/bin/env python3
"""Validate the system unit without installing a persistent service."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess
import tempfile


def run(*args, check=True):
    return subprocess.run(args, check=check, text=True, stdout=subprocess.PIPE)


def main():
    root = Path(__file__).resolve().parents[2]
    source = root / "deploy/systemd/compose/netguard-compose@.service"
    vendor = Path("/usr/lib/systemd/system") / source.name
    netguard = root / "bin/netguard"
    if not netguard.is_file():
        raise SystemExit("Build the demo release with scripts/build-demo.sh before running this trial")
    if os.geteuid() != 0:
        raise SystemExit("Root is required for the disposable system service trial")
    runtime = Path("/run")
    ctl = ["systemctl"]
    docker = ["docker", "--host", f"unix://{runtime}/docker.sock"]
    run(*ctl, "is-active", "--quiet", "docker.service")
    unit_dir = runtime / "systemd/system"
    unit_dir.mkdir(parents=True, exist_ok=True)
    with ExitStack() as cleanup:
        fixture = Path(cleanup.enter_context(tempfile.TemporaryDirectory(prefix="netguard-trial-", dir=runtime)))
        cleanup.callback(run, *ctl, "daemon-reload")
        # A clean CI runner has no package. Use the exact vendor template that the CLI controls.
        try:
            installed = vendor.open("xb")
        except FileExistsError:
            if vendor.read_bytes() != source.read_bytes():
                raise SystemExit(f"Existing {vendor} differs from the template under test")
        else:
            cleanup.callback(vendor.unlink)
            with installed:
                installed.write(source.read_bytes())
        name = fixture.name
        release = fixture / "Release With Spaces"
        release.mkdir()
        for filename in ("compose.yaml", "compose.release.yaml"):
            (release / filename).write_bytes((root / filename).read_bytes())
        project = f"netguard-{name}"
        unit = f"netguard-compose@{name}.service"
        policy = fixture / "client.policy"
        policy.write_bytes((root / "demo/client.policy").read_bytes())
        compose = [*docker, "compose", "-p", project, "-f", str(release / "compose.yaml"),
                   "-f", str(release / "compose.release.yaml")]
        drop_in = unit_dir / (unit + ".d")
        drop_in.mkdir()
        cleanup.callback(drop_in.rmdir)
        config = drop_in / "test.conf"
        cleanup.callback(config.unlink, missing_ok=True)
        config.write_text(
            f'[Service]\nEnvironmentFile=\nEnvironment="NETGUARD_PROJECT_DIR={release}" '
            f'"NETGUARD_POLICY_DIR={fixture}"\n'
        )
        run(*ctl, "daemon-reload")
        fragment = run(*ctl, "show", unit, "-p", "FragmentPath", "--value").stdout.strip()
        if not fragment or not vendor.samefile(fragment):
            raise SystemExit(f"{unit} resolves to an unexpected fragment: {fragment}")
        run("systemd-analyze", "verify", str(vendor))

        def service(action, *args, check=True):
            return run(netguard, "service", action, "compose", name, *args, check=check)

        def ids():
            return tuple(run(*compose, "ps", "-q", role).stdout.strip() for role in ("app", "guard"))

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
            start = service("start", check=False)
            if start.returncode:
                journal = run("journalctl", "-b", "-u", unit, "-n", "100", "--no-pager").stdout
                raise AssertionError(f"{unit} failed to start:\n{journal}")
            state = json.loads(service("status", "--json").stdout)
            assert (state["unit"], state["active"], state["sub"]) == (unit, "active", "exited"), state
            verify_ports()
            print("PASS startup and both HTTP probes", flush=True)
            app, guard = ids()
            run(*compose, "stop", "--timeout", "3", "app")
            assert run(*docker, "inspect", "-f", "{{.State.Running}}", app).stdout.strip() == "false"
            run(*ctl, "is-active", "--quiet", unit)
            print("OBSERVED active system unit after app stopped", flush=True)
            service("restart")
            next_app, next_guard = ids()
            assert next_app and next_guard and next_app != app and next_guard != guard
            verify_ports()
            print("PASS coordinated restart and both HTTP probes", flush=True)
            service("stop")
            empty()
            print("PASS stop removed project containers and network", flush=True)
            policy.write_text("invalid policy\n")
            assert service("start", check=False).returncode
            assert run(*ctl, "show", "-p", "Result", "--value", unit).stdout.strip() == "exit-code"
            journal = service("logs").stdout
            assert "dependency" in journal, journal
            empty()
            print("PASS invalid policy failed startup and cleaned up", flush=True)
        finally:
            run(*ctl, "stop", unit, check=False)
            run(*ctl, "reset-failed", unit, check=False)


if __name__ == "__main__":
    main()
