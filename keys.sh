#!/bin/sh
# Runs inside the tools image. Keys live in /keys.
# sync after every change: a power cut right after it must not leave empty key files.
set -o errexit -o nounset
cd /keys

has_keys() { [ -n "$(find . -name '*.jwk' -print -quit)" ]; }
need_keys() { has_keys || { echo "no keys" >&2; exit 1; }; }
need_empty() { ! has_keys || { echo "keys already exist, not touching them" >&2; exit 1; }; }

# signing key thumbprint: the one clevis shows when binding
thumbprints() {
  # ./ matters: jose reads a bare name starting with a digit as a JSON number
  for f in ./*.jwk; do
    [ -f "${f}" ] || continue
    if jose jwk use --input="${f}" --required --use=verify --output=/dev/null 2>/dev/null; then
      jose jwk thp --input="${f}" --algorithm=S256
      echo
    fi
  done
}

case "${1:-}" in
  init)
    need_empty
    /usr/libexec/tangd-keygen /keys
    sync
    thumbprints
    ;;
  show)
    need_keys
    # hidden files are rotated out: not offered to new clients, still served to old ones
    for f in ./*.jwk ./.*.jwk; do
      [ -f "${f}" ] || continue
      case "${f}" in ./.*) state=old ;; *) state=active ;; esac
      printf '%-7s %-12s %s\n' "${state}" "$(jose fmt --json="${f}" --object --get=alg --unquote=-)" "$(jose jwk thp --input="${f}" --algorithm=S256)"
    done | sort
    ;;
  rotate)
    need_keys
    /usr/libexec/tangd-rotate-keys -v -d /keys
    sync
    thumbprints
    ;;
  backup)
    need_keys
    find . -name '*.jwk' -print0 | tar --create --null --files-from=-
    ;;
  restore)
    need_empty
    # takes *.jwk from whatever directory they were in inside the archive
    tar --extract --no-same-owner --wildcards --transform='s|.*/||' --file=- '*.jwk'
    find . -name '*.jwk' -exec chmod 0440 {} +
    sync
    thumbprints
    ;;
  *)
    echo "usage: init | show | rotate | backup | restore" >&2
    exit 2
    ;;
esac
