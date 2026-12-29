# Debian 13 variant. Two images from one file:
#   server - tangd and its libraries. No shell, no package manager. Listens on 8080, keys in /keys.
#   tools  - key management (create / rotate / backup), run on demand.
#
# tang and jose are built from upstream releases: post-quantum (ML-KEM) keys need
# tang >= 17, jose >= 16 and OpenSSL >= 3.5.
ARG BASE=docker.io/library/debian:trixie-slim
ARG TZ=UTC
ARG RUST_VERSION=1.101
ARG JOSE_VERSION=16
# tangd.patch is made for this commit, change version, commit and patch together
ARG TANG_VERSION=17
ARG TANG_COMMIT=43f8179ad106d6b48267aef86f9ca6b760e7709c

FROM ${BASE} AS build
ARG JOSE_VERSION
ARG TANG_COMMIT
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get --yes upgrade && \
  apt-get install --yes --no-install-recommends \
    gcc libc6-dev meson patch pkgconf xz-utils \
    libjansson-dev libllhttp-dev libssl-dev zlib1g-dev
ADD https://github.com/latchset/jose/releases/download/v${JOSE_VERSION}/jose-${JOSE_VERSION}.tar.xz /src/jose.tar
ADD https://github.com/latchset/tang/archive/${TANG_COMMIT}.tar.gz /src/tang.tar
COPY tangd.patch /src/
WORKDIR /src
# tangd.patch: client timeout, client address in the log, clean stop, landlock
# -fhardened (GCC 14+): stack protector, stack clash, fortify, zeroed variables, CET; PIE and full RELRO are set below
# mlkem/pqc=enabled: fail the build rather than silently produce a server without PQC
RUN set -o errexit -o nounset; \
  export CFLAGS="-O2 -fhardened" LDFLAGS="-Wl,-z,relro,-z,now"; \
  build() { \
    name=${1}; shift; \
    mkdir "${name}"; tar --extract --file="${name}.tar" --directory="${name}" --strip-components=1 --no-same-owner; \
    [ "${name}" != tang ] || patch --directory=tang --strip=1 --input=../tangd.patch; \
    meson setup "${name}/b" "${name}" --prefix=/usr --libdir=lib --buildtype=plain -Db_pie=true -Dwerror=false "${@}"; \
    DESTDIR=/app meson install -C "${name}/b"; \
  }; \
  build jose -Dmlkem=enabled -Ddefault_library=shared; \
  cp --archive /app/usr/. /usr/; ldconfig; \
  build tang -Dpqc=enabled -Duser=_tang -Dgroup=_tang

FROM docker.io/library/rust:${RUST_VERSION}-alpine AS healthcheck
COPY healthcheck/ /src/
WORKDIR /src
# static binary: works in both images, brings no libraries. A failed test stops the build
ENV RUSTFLAGS="-C target-feature=+crt-static"
RUN cargo test --release --locked --offline && \
  cargo build --release --locked --offline

FROM ${BASE} AS tools
ARG TZ
ENV TZ=${TZ}
ENV DEBIAN_FRONTEND=noninteractive
RUN set -o errexit -o nounset; \
  groupadd --gid=65532 _tang; \
  useradd --key UID_MAX=65532 --uid=65532 --gid=65532 --no-create-home --home-dir=/nonexistent --shell=/usr/sbin/nologin _tang; \
  apt-get update; \
  apt-get --yes upgrade; \
  apt-get install --yes --no-install-recommends libjansson4 libllhttp9.2 libssl3t64 tzdata zlib1g; \
  apt-get clean; \
  install --directory --owner=65532 --group=65532 --mode=0700 /keys
COPY --from=build /app/usr/ /usr/
COPY keys.sh /usr/local/bin/keys
RUN ldconfig
USER 65532:65532
ENTRYPOINT ["/bin/sh", "/usr/local/bin/keys"]
ARG BASE
ARG JOSE_VERSION
ARG TANG_VERSION
LABEL org.opencontainers.image.title="tang-tools" \
  org.opencontainers.image.description="Key management for the tang image: init, show, rotate, backup, restore. tang ${TANG_VERSION}, jose ${JOSE_VERSION}." \
  org.opencontainers.image.version="${TANG_VERSION}" \
  org.opencontainers.image.licenses="GPL-3.0-or-later AND Apache-2.0" \
  org.opencontainers.image.url="https://github.com/latchset/tang" \
  org.opencontainers.image.source="https://github.com/latchset/tang/tree/v${TANG_VERSION}" \
  org.opencontainers.image.documentation="https://github.com/latchset/tang/blob/v${TANG_VERSION}/README.md" \
  org.opencontainers.image.base.name="${BASE}"

FROM tools AS rootfs
USER 0:0
COPY rootfs.sh /rootfs.sh
RUN sh /rootfs.sh /out /usr/libexec/tangd

FROM scratch AS server
ARG TZ
ENV TZ=${TZ}
COPY --from=rootfs /out /
COPY --from=healthcheck /src/target/release/healthcheck /usr/libexec/healthcheck
USER 65532:65532
EXPOSE 8080/tcp
VOLUME /keys
HEALTHCHECK --interval=1m --timeout=10s --retries=3 --start-period=10s CMD ["/usr/libexec/healthcheck", "8080"]
ENTRYPOINT ["/usr/libexec/tangd"]
CMD ["--listen", "--port=8080", "/keys"]
ARG BASE
ARG JOSE_VERSION
ARG TANG_VERSION
LABEL org.opencontainers.image.title="tang" \
  org.opencontainers.image.description="Tang server with post-quantum keys (ML-KEM). Listens on 8080, reads keys from /keys. tang ${TANG_VERSION}, jose ${JOSE_VERSION}." \
  org.opencontainers.image.version="${TANG_VERSION}" \
  org.opencontainers.image.licenses="GPL-3.0-or-later AND Apache-2.0" \
  org.opencontainers.image.url="https://github.com/latchset/tang" \
  org.opencontainers.image.source="https://github.com/latchset/tang/tree/v${TANG_VERSION}" \
  org.opencontainers.image.documentation="https://github.com/latchset/tang/blob/v${TANG_VERSION}/README.md" \
  org.opencontainers.image.base.name="${BASE}"
