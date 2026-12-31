FROM debian:13-slim

# Use the same package and dependency list as a native Debian install.
ARG TARGETARCH
RUN --mount=type=bind,source=Skykeep-linux-${TARGETARCH}.deb,target=/tmp/skykeep.deb \
    apt-get update && \
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        /tmp/skykeep.deb ca-certificates dbus-daemon fonts-dejavu-core gnome-keyring && \
    rm -rf /var/lib/apt/lists/*

ARG SKYKEEP_UID=1000
RUN useradd --create-home --uid "$SKYKEEP_UID" skykeep && \
    install -d -m 0700 -o skykeep -g skykeep /run/skykeep
ENV HOME=/home/skykeep XDG_RUNTIME_DIR=/run/skykeep
USER skykeep
WORKDIR /home/skykeep
ENTRYPOINT ["dbus-run-session", "--", "/usr/bin/skykeep"]
