# tang-decrypt

Kubernetes init container. Takes one file or all `NAME.jwe` files from a mounted Secret, decrypts them
with tang and writes the result to a volume in memory. The app starts only if every file was decrypted, otherwise
Kubernetes retries.

clevis 26 + jose 16, works with both classical and post-quantum (ML-KEM) tang keys.

## Build

```
for distro in debian alpine; do
  file=Containerfile; [ "${distro}" = debian ] || file=Containerfile.alpine
  podman build --format=docker --no-cache --layers=false --file="${file}" \
    --tag="localhost/tang-decrypt:${distro}" .
done
```

Time zone: `--build-arg=TZ=Asia/Dubai`.
Alpine behind a TLS-inspecting proxy: `--build-arg=APK_OPTS=--no-check-certificate`.

## Encrypt

The same image encrypts, nothing to install. `THUMBPRINT` is the active ES512 key from `tang-tools show`.

One tang:

```
printf '%s' 'my password' | podman run --rm --interactive --entrypoint=tang-encrypt localhost/tang-decrypt:debian \
  http://tang.example.com=THUMBPRINT > db-password.jwe

kubectl create secret generic app-encrypted --from-file=db-password.jwe
```

Several tangs, any 2 of 3 are needed to decrypt:

```
printf '%s' 'my password' | podman run --rm --interactive --entrypoint=tang-encrypt localhost/tang-decrypt:debian \
  --threshold=2 http://a=THUMBPRINT_A http://b=THUMBPRINT_B http://c=THUMBPRINT_C > db-password.jwe
```

- Without `--threshold` all listed tangs are needed. If one of them is down, the pod does not start.
- Each tang must have its own keys. Replicas with the same keys count as one tang.
- All tangs must be reachable when encrypting.
- `--pin=tang` is for tangs without ML-KEM keys.
- One Secret holds up to 1 MiB, encryption adds about a third.

## Use

See `example.yaml`. Settings:

| Variable | Default | |
|---|---|---|
| `TANG_URL` | from the file | tang addresses separated by spaces, in any order. For each key the first tang that has it is used |
| `ENCRYPTED_PATH` | `/encrypted` | a file, or a directory: every `*.jwe` in it |
| `DECRYPTED_PATH` | `/decrypted` | a directory: the name is kept without `.jwe`, or a file, for a single input file. Use an `emptyDir` with `medium: Memory` |
| `TIMEOUT` | `30` | seconds per file |

A changed Secret is picked up when the pod restarts.

## What it protects from

A leak of the Secret alone: git, etcd, etcd backups. Not from someone who can read the Secret and
also reach tang, that is enough to decrypt. Limit access to tang.
