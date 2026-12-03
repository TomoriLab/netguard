# System service for a rootful Docker sidecar

[한국어](compose.ko.md)

The [system service template](../../deploy/systemd/compose/netguard-compose@.service) runs the release on the local rootful Docker socket. A dedicated project name belongs to each instance. The supplied demonstration uses one fixed subnet on that daemon; run one copy at a time.

## Trial

Run the commands from the repository or unpacked release root on a Linux amd64 test host with systemd, rootful Docker, the Compose plugin and an available demo subnet. For a source checkout, first run `scripts/build-demo.sh` to produce the image archive.

```bash
sudo docker --host unix:///run/docker.sock load -i dist/netguard-images-0.1.0-linux-amd64.tar.gz
sudo python3 tests/system/compose-unit.py
```

The trial creates one temporary unit instance under `/run/systemd/system`, starts and restarts it, submits an invalid policy, checks network and container cleanup, and removes the unit. It accesses the release through a directory name containing spaces.

## Install

Install `netguard` in the system executable path and place the release in a root-controlled directory. The default location is `/opt/netguard`. To use another directory, set `NETGUARD_PROJECT_DIR` to its absolute path in `/etc/netguard/instances/demo.env`. The unit sets `NETGUARD_REQUIRE_TRUSTED_POLICY=1` for the guard. The policy directory and file must be root-owned and writable only by root; the guard rejects symlinks. Keep Compose files, environment files, policy inputs and scripts under root control.

```bash
# Create the policy named by this example before starting its unit.
sudo netguard init
sudo netguard generate network --name client --egress tcp 192.0.2.2 8080
sudo install -Dm644 deploy/systemd/compose/netguard-compose@.service /etc/systemd/system/netguard-compose@.service
sudo systemctl daemon-reload
sudo systemctl start netguard-compose@demo.service
sudo journalctl -u netguard-compose@demo.service
sudo systemctl restart netguard-compose@demo.service
sudo systemctl stop netguard-compose@demo.service
```

`up --wait` gates startup on Compose health. `ExecStopPost` removes the project on normal shutdown and partial startup failure. A restart replaces the whole group and causes downtime. Named persistent volumes survive a normal stop. After startup the unit has state `active (exited)`. During the trial it stayed active after the application was stopped, so monitor container health separately. Daemon restart and host boot were outside the trial.
