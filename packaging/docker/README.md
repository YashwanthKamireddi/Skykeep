# Skykeep on a Linux desktop with Docker

This runs the released desktop app on Debian 13 slim. You need a local Linux
Docker Engine with BuildKit, standard UID mapping and an X11 or XWayland
display. There is no web interface or port to expose.

## Build

From the repository root, choose a [release](https://github.com/YashwanthKamireddi/Skykeep/releases)
and download its Debian package with the GitHub CLI. The example uses the
same architecture as the host and a regular user's UID so the app can read
the display cookie.

```sh
cd packaging/docker
repo=YashwanthKamireddi/Skykeep
tag=v0.4.1
case "$(uname -m)" in
  x86_64) arch=amd64 ;;
  aarch64|arm64) arch=arm64 ;;
  *) echo "Skykeep needs amd64 or arm64" >&2; exit 1 ;;
esac
deb=Skykeep-linux-$arch.deb
gh release download "$tag" -R "$repo" -p "$deb" --clobber &&
digest=$(gh release view "$tag" -R "$repo" --json assets \
  --jq ".assets[] | select(.name == \"$deb\") | .digest") &&
echo "${digest#sha256:}  $deb" | sha256sum -c - &&
docker build --build-arg SKYKEEP_UID="$(id -u)" -t skykeep:local .
```

To update, change the tag and repeat the download and build. Keep the same
UID and volume when starting the new image.

## Run

Run this from a terminal in your desktop session with `xauth` installed.
The temporary file contains only the current display's cookie. The wildcard
family lets the container use it with a different hostname. Anyone with this
cookie and socket access may observe or control other X11 windows. Use a
trusted image and never disable access control with `xhost +`.

```sh
(
  set -eu
  auth=$(mktemp)
  trap 'rm -f "$auth"' EXIT
  xauth nlist "$DISPLAY" | sed 's/^..../ffff/' | xauth -f "$auth" nmerge -
  test -s "$auth" || { echo "No X11 cookie for $DISPLAY" >&2; exit 1; }
  docker run --rm --init --cap-drop=ALL --security-opt=no-new-privileges \
    -e DISPLAY -e XAUTHORITY=/tmp/skykeep.xauth \
    -v /tmp/.X11-unix:/tmp/.X11-unix:ro \
    -v "$auth:/tmp/skykeep.xauth:ro" \
    -v skykeep-home:/home/skykeep skykeep:local
)
```

- The named volume keeps the app's files, settings and private keyring across
  container removal. Treat it as sensitive and use a separate volume per user.
  The container has its own D-Bus session. If the keyring is locked or
  unavailable, you may need to sign in again.
- Sync needs outbound network access. The host's tray, notifications and file
  manager are outside this session. Drive and Photos as mounted folders need
  FUSE and are unavailable here. Use the native package for those integrations.
- For a launch check, add `-e SKYKEEP_TIMING=1` before the image name and look
  for `window_ready main` in the log. No Apple Account is needed. To open
  Notes directly, append `--app notes` after the image name.
