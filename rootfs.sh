#!/bin/sh
# Collects the given binaries, their shared libraries and package metadata into an empty root.
set -o errexit -o nounset
out=${1}; shift

# lets trivy/grype see package versions in an image without a package manager
package_metadata() {
  if command -v apk >/dev/null; then
    pkg=$(apk info --quiet --who-owns "${1}")
    db="${out}/lib/apk/db/installed"
    mkdir --parents "${out}/lib/apk/db"
    touch "${db}"
    grep --quiet --line-regexp "P:${pkg}" "${db}" ||
      awk -v pkg="P:${pkg}" 'BEGIN { RS = ""; FS = "\n"; ORS = "\n\n" }
        { for (i = 1; i <= NF; i++) if ($i == pkg) print }' /lib/apk/db/installed >> "${db}"
    grep --quiet --line-regexp "P:${pkg}" "${db}"
  else
    real=$(readlink --canonicalize "${1}")
    pkg=$(dpkg --search "${real}" "${real#/usr}" 2>/dev/null | head --lines=1 | sed --expression='s/: .*//')
    [ -n "${pkg}" ]
    mkdir --parents "${out}/var/lib/dpkg/status.d"
    dpkg --status "${pkg}" > "${out}/var/lib/dpkg/status.d/${pkg%%:*}"
  fi || { echo "no package owns ${1}" >&2; exit 1; }
}

mkdir --parents "${out}/etc" "${out}/keys" "${out}/usr" "${out}/lib" "${out}/lib64"
chown 65532:65532 "${out}/keys"
chmod 0700 "${out}/keys"
cp --dereference /etc/os-release "${out}/etc/os-release"

# time zones for TZ
mkdir --parents "${out}/usr/share"
cp --archive /usr/share/zoneinfo "${out}/usr/share/"
package_metadata /usr/share/zoneinfo/UTC

for bin; do
  echo "${bin}"
  ldd "${bin}" | grep --only-matching '/[^ ]*'
done | sort --unique > /tmp/files

while read -r f; do
  mkdir --parents "${out}$(dirname "${f}")"
  cp --dereference "${f}" "${out}${f}"
  # built from source, no package behind them
  case "${f}" in */tangd|*/libjose.so*) continue ;; esac
  package_metadata "${f}"
done < /tmp/files
