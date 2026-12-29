# Tang container

tang 17 + jose 16 with post-quantum keys (ML-KEM-512/768/1024). Listens on 8080, reads keys from `/keys`.
No shell, no root, nothing to install on the host.

| | Base |
|---|---|
| `Containerfile` | Debian 13 |
| `Containerfile.alpine` | Alpine edge |

## Build

```
for distro in debian alpine; do
  file=Containerfile; [ "${distro}" = debian ] || file=Containerfile.alpine
  podman build --format=docker --no-cache --layers=false --file="${file}" \
    --target=server --tag="localhost/tang:${distro}" .
  podman build --format=docker --no-cache --layers=false --file="${file}" \
    --target=tools --tag="localhost/tang-tools:${distro}" .
done
```

Every build is from scratch and leaves no `<none>` images from the build stages.
A rebuild moves the tag and leaves the previous image untagged, `podman image prune` removes it.
Commands below use `debian`,
replace the tag with `alpine` if you built that one.

Time zone: `--build-arg=TZ=Asia/Dubai`, or `--env=TZ=...` at run time.
Alpine behind a TLS-inspecting proxy: `--build-arg=APK_OPTS=--no-check-certificate`, packages are still verified by signature.

`--format=docker` keeps the healthcheck, the OCI format has no such field.

## Podman

```
podman run --rm --mount=type=volume,source=tang-keys,destination=/keys localhost/tang-tools:debian init
podman run --detach --name=tang --publish=8080:8080 --read-only --cap-drop=all \
  --mount=type=volume,source=tang-keys,destination=/keys,readonly=true localhost/tang:debian
curl localhost:8080/version     # must show "hybrid_recovery":true
```

As a service, with all limits and a strict seccomp profile:

```
mkdir --parents ~/.config/containers/systemd
cp tang.container ~/.config/containers/systemd/
cp seccomp.json ~/.config/containers/tang-seccomp.json
systemctl --user daemon-reload
systemctl --user start tang
loginctl enable-linger          # start at boot without login
```

`seccomp.json` requires `--security-opt=no-new-privileges` (`NoNewPrivileges=true` in
`tang.container`): without it crun loads seccomp before dropping capabilities, its own
`PR_CAPBSET_DROP` is blocked and the container does not start. When running manually with the
profile, pass `--security-opt=no-new-privileges --security-opt=seccomp=seccomp.json`.

## Kubernetes / OpenShift

Create the keys once, then every replica uses the same Secret:

```
mkdir keys
podman run --rm --mount=type=volume,source=tang-keys,destination=/keys localhost/tang-tools:debian init
podman run --rm --mount=type=volume,source=tang-keys,destination=/keys localhost/tang-tools:debian backup | tar --extract --directory=keys
kubectl create secret generic tang-keys --from-file=keys
kubectl apply --filename=k8s.yaml
```

Set your registry in `k8s.yaml` first. After `rotate`, recreate the Secret the same way; pods pick it up without a restart.

Do not unlock the cluster's own nodes with a tang that runs in the same cluster: after a full
power loss neither would start.

## Keys

`tang-tools` commands, run like `init` above:

| | |
|---|---|
| `init` | create keys, refuses if there are any |
| `show` | active and old keys |
| `rotate` | new set, old keys keep serving existing clients |
| `backup` | tar with PRIVATE keys to stdout, pipe it into `age` or `gpg` |
| `restore` | tar from stdin into an empty volume, needs `--interactive` |

Back up right after `init`. Without these keys clients cannot unlock through tang.
Keys from another tang container: `docker cp tang:/var/db/tang - | podman run --interactive ... restore`,
then `rotate` to add ML-KEM.

## Clients

Existing clevis bindings keep working and stay classical. Post-quantum needs clevis 26+ and jose 16+
on the client and a new binding:

```
clevis luks bind -d /dev/vda3 tang-pqc '{"url":"http://tang:8080"}'
update-initramfs -u     # Ubuntu/Debian;  dracut --force on Rocky/RHEL
```

Reboot and check before removing the old binding.

Anyone who can reach the port can ask tang to unlock. Limit it to the networks your clients boot from.

## What is inside

`tangd.patch` adds to upstream: a 30 s limit per client, the client address in the log, a clean stop
and landlock - the server can read `/keys` and nothing else, cannot write, run programs or open connections.
On a kernel without landlock it says so in the log and runs without it.

`healthcheck/` is a small static Rust program without dependencies or `unsafe`. It requests `/adv` and passes
only on a complete 200 within 8 s, otherwise `podman inspect` shows the reason. The image build runs its tests.
To run them separately: `cargo test --locked` in `healthcheck/`.
