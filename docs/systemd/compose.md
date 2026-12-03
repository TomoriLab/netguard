# System service for a rootful Docker sidecar

[한국어](compose.ko.md)

The [system service template](../../deploy/systemd/compose/netguard-compose@.service) runs the release on the local rootful Docker socket. A dedicated project name belongs to each instance. The supplied demonstration uses one fixed subnet on that daemon; run one copy at a time.

## Start a packaged instance

The DEB and RPM install `netguard-compose@.service`. Supply rootful Docker, the Compose plugin, the deployment files and the images for the target architecture. For the repository example, put `compose.yaml` and `compose.release.yaml` in the root-owned directory `/opt/netguard` and load the image archive into the local rootful daemon.

Use `/etc/netguard/instances/demo.env` to set `NETGUARD_PROJECT_DIR` if the Compose files are elsewhere. Keep the deployment directory, Compose files, instance configuration and policy store under root control. The unit sets `NETGUARD_REQUIRE_TRUSTED_POLICY=1` for the guard. The guard verifies ownership and write permissions and rejects policy symlinks.

```sh
sudo netguard init
sudo netguard generate network --name client --egress tcp 192.0.2.2 8080
sudo systemctl start netguard-compose@demo.service
sudo journalctl -u netguard-compose@demo.service -n 20 --no-pager
```

For a configured deployment that should start at boot, use `sudo systemctl enable --now netguard-compose@demo.service`. After upgrading the package, schedule an instance restart when the deployment is ready for its containers to be recreated. Before removing the package, run `sudo systemctl disable --now netguard-compose@demo.service` so systemd takes the project down while the unit is available.

`up --wait` gates startup on Compose health. `ExecStopPost` removes the project on normal shutdown and partial startup failure. A restart replaces the whole group and causes downtime. Named persistent volumes survive a normal stop. After startup the unit has state `active (exited)`. During the trial it stayed active after the application was stopped, so monitor container health separately. Daemon restart and host boot were outside the trial.

## Verify a dropped connection

Keep the packaged demo instance running. On the Docker host, follow the [kernel logging instructions](../usage.md#kernel-logs-for-dropped-packets) to watch new drops. In a second terminal, use the instance name and project directory from your deployment. The values below match the example above.

```sh
instance=demo
project_dir=/opt/netguard
compose() {
    sudo docker --host unix:///run/docker.sock compose -p "netguard-$instance" \
        -f "$project_dir/compose.yaml" -f "$project_dir/compose.release.yaml" "$@"
}
compose exec -T upstream wget -T 2 -qO- http://127.0.0.1:8081/
compose exec -T app wget -T 2 -qO- http://192.0.2.2:8080/
compose exec -T app wget -T 2 -O /dev/null http://192.0.2.2:8081/
```

The server should return `ready` on port 8081 when contacted locally. From the app, port 8080 should return `ready` and port 8081 should time out. In the first terminal, look for `[NETGUARD DROP OUT]` with `DST=192.0.2.2`, `PROTO=TCP` and `DPT=8081`. TCP retries can produce multiple records for one connection attempt.

Stop the example with `sudo systemctl stop "netguard-compose@${instance}.service"` when finished.

## Install the template from source

For a source-only installation, install the unit file and reload the system manager before starting the instance.

```sh
sudo install -Dm644 deploy/systemd/compose/netguard-compose@.service /etc/systemd/system/netguard-compose@.service
sudo systemctl daemon-reload
```

A template previously installed under `/etc/systemd/system` takes precedence over the packaged version. Use `systemctl cat netguard-compose@demo.service` to inspect the active template and its drop-ins.

## Trial

Run the commands from the repository or unpacked release root on a Linux amd64 test host with systemd, rootful Docker, the Compose plugin and an available demo subnet. For a source checkout, first run `scripts/build-demo.sh` to produce the image archive.

```bash
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.1.0-linux-amd64.tar.gz
sudo python3 tests/system/compose-unit.py
```

The trial creates one temporary unit instance under `/run/systemd/system`, starts and restarts it, submits an invalid policy, checks network and container cleanup, and removes the unit. It accesses the release through a directory name containing spaces.
