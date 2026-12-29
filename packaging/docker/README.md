# Skykeep on a Linux desktop with Docker

Use a local Linux Docker Engine with Docker Compose, `xauth` and an X11 or
XWayland display. This is the desktop app. There is no web interface or port
to expose.

## Run the published image

Save [docker-compose.yml](docker-compose.yml) in its own folder and open a
terminal there. No checkout or build is needed. After the first public GHCR
release, `docker compose pull` gets the current stable image for your machine
(`linux/amd64` or `linux/arm64`). To select explicitly, export
`SKYKEEP_PLATFORM=linux/amd64` or `SKYKEEP_PLATFORM=linux/arm64` first.
Running a different architecture requires emulation.

The example copies just the current display's cookie into a private directory.
The wildcard family handles the container's different hostname. Only the
file is mounted, read-only, so the image's non-root user can read it even if
your UID differs. Anyone with the cookie and socket access may observe or
control other X11 windows. Use a trusted image and never run `xhost +`.

```sh
(
  set -eu
  dir=$(mktemp -d)
  export SKYKEEP_XAUTH="$dir/cookie"
  trap 'rm -f "$SKYKEEP_XAUTH"; rmdir "$dir"' EXIT
  touch "$SKYKEEP_XAUTH"
  xauth nlist "$DISPLAY" | sed 's/^..../ffff/' | xauth -f "$SKYKEEP_XAUTH" nmerge -
  test -s "$SKYKEEP_XAUTH" || { echo "No X11 cookie for $DISPLAY" >&2; exit 1; }
  chmod 444 "$SKYKEEP_XAUTH"
  docker compose config -q
  docker compose pull
  docker compose up
)
```

Stop with Ctrl+C. Repeat the block to update and restart. For a particular
release, change the image tag in the Compose file from `latest` to its
published version, such as `vX.Y.Z`. You can also pull the image directly
with `docker pull ghcr.io/yashwanthkamireddi/skykeep:latest`.

- The `skykeep_home` volume keeps files, settings and the private keyring
  across container removal. Treat it as sensitive. Set a different
  `COMPOSE_PROJECT_NAME` per user. The container has its own D-Bus session.
  If the keyring is locked or unavailable, you may need to sign in again.
- Sync needs outbound network access. The host's tray, notifications and file
  manager are outside this session. Drive and Photos as mounted folders need
  FUSE and are unavailable here. Use the native package for those integrations.
- To check startup without an Apple Account, replace `docker compose up` with
  `docker compose run --rm -e SKYKEEP_TIMING=1 skykeep` and look for
  `window_ready main`. To open Notes, use `docker compose run --rm skykeep --app notes`.

## Build locally instead

From the repository root, choose a [release](https://github.com/YashwanthKamireddi/Skykeep/releases)
and download its Debian package with the GitHub CLI. Both Docker and Compose
default to the native architecture. To target another platform, set
`export SKYKEEP_PLATFORM=linux/amd64` or `export SKYKEEP_PLATFORM=linux/arm64`
**before** downloading. Cross-platform builds and runs need emulation.

```sh
cd packaging/docker
repo=YashwanthKamireddi/Skykeep
tag=v0.4.1
case "${SKYKEEP_PLATFORM:-$(uname -m)}" in
  x86_64|linux/amd64) arch=amd64 ;;
  aarch64|arm64|linux/arm64) arch=arm64 ;;
  *) echo "Skykeep needs amd64 or arm64" >&2; exit 1 ;;
esac
deb=Skykeep-linux-$arch.deb
gh release download "$tag" -R "$repo" -p "$deb" --clobber &&
digest=$(gh release view "$tag" -R "$repo" --json assets \
  --jq ".assets[] | select(.name == \"$deb\") | .digest") &&
echo "${digest#sha256:}  $deb" | sha256sum -c -
```

After the checksum passes, build with BuildKit. The Dockerfile installs the
release package on Debian 13 slim. The Compose file always uses GHCR, so to
test your build use the cookie block above with the three Compose commands
replaced by the following, in the same shell as the download.

```sh
docker build --platform "linux/$arch" -t skykeep:local .
docker run --platform "linux/$arch" --rm --init --cap-drop=ALL --security-opt=no-new-privileges \
  -e DISPLAY -e XAUTHORITY=/tmp/skykeep.xauth \
  -v /tmp/.X11-unix:/tmp/.X11-unix:ro \
  -v "$SKYKEEP_XAUTH:/tmp/skykeep.xauth:ro" \
  -v skykeep_home:/home/skykeep skykeep:local
```
