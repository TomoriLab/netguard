# Rootless workloads with a host-managed NetGuard

[한국어](rootless-docker.ko.md)

The application and its namespace anchor run under the user's rootless Docker daemon with all capabilities dropped. A separate host administrator selects the anchor and starts a root-owned NetGuard in its network namespace. The rootless daemon owner and deployment controller are trusted participants. This setup does not enforce policy against the daemon owner or guarantee availability after an unsupervised restart.

## Isolated verification

Run the example from the root of a trusted Linux release as the account that owns the rootless Docker daemon. The demo needs Docker Compose, Python 3, nftables and util-linux. For a source checkout, first run `scripts/build-demo.sh` to prepare the binary and images.

```sh
sudo ./demo.sh --rootless "$(id -un)"
```

The [verification script](../../tests/system/rootless-workload.sh) contacts the user's daemon as that user. It starts a separate host-root guard, tests the two listeners before and after replacing the namespace anchor, and cleans up the temporary project. The launcher loads the bundled images if needed.

## Two-phase deployment

1. The rootless owner starts only the anchor and the test upstream with `docker compose -f deploy/systemd/rootless-workload/compose.yaml up -d --wait anchor upstream` using [the rootless workload example](../../deploy/systemd/rootless-workload/compose.yaml). The protected application has a separate profile and stays stopped. The owner supplies the host-visible PID of the selected anchor to the administrator.
2. The administrator verifies the selected workload, UID and PID, installs the trusted release binary, [namespace helper](../../deploy/systemd/rootless-workload/enter-guard.py) and policy in protected root-owned paths, then starts the helper under supervision. For example:

   ```sh
   python3 /opt/netguard/enter-guard.py --uid "$OWNER_UID" --pid "$ANCHOR_PID" \
       --binary /opt/netguard/bin/netguard --policy /etc/netguard/group.policy --action guard
   ```

   The helper verifies kernel namespace ownership and pins the selected namespace by file descriptor. Ownership identifies an account, not a particular Compose service. Only the trusted operator selects the workload. NetGuard applies its table before reporting readiness. Use its systemd notification or the procedure in `tests/system/rootless-workload.sh` to confirm a running enforcer and a successful `--action status` on the same anchor.
3. After receiving readiness, the owner starts the application with `docker compose -f deploy/systemd/rootless-workload/compose.yaml --profile protected up -d --no-deps app`. Its `network_mode: service:anchor` joins the protected namespace. Keep this two-phase order in the deployment controller. Starting the app directly does not check host guard readiness.
4. For anchor replacement, stop and remove the application, stop the old guard, replace the anchor, start and verify a fresh host guard and recreate the app. The verifier exercises this sequence with two TCP listeners. It checks an allowed response, an actual timeout on the denied listener, and its ongoing local health.

The application restart and guard liveness are coordinated by the deployment operator. The example includes no unattended failover or tenant isolation from the rootless daemon owner. The host helper enters only the selected network namespace and preserves the host's user, mount and PID namespaces.
