#!/usr/bin/env bash
# Basic installed-client smoke test in a disposable Ubuntu container.
set -euo pipefail
deb=$(realpath "${1:?Pass the installer .deb}")
export RELAY_DEB=$(basename "$deb")
export RELAY_VERSION=$(dpkg-deb -f "$deb" Version)
proxy_test=$(realpath "${2:?Pass the Linux launcher test binary}")
test -x "$proxy_test"
qa=$(mktemp -d)
trap 'rm -rf "$qa"' EXIT
evidence=$(realpath -m build/linux-smoke-evidence)
mkdir -p "$evidence"
chmod 777 "$evidence"

cat > "$qa/launch.sh" <<'BASH'
set -euxo pipefail
export DEBIAN_FRONTEND=noninteractive
printf 'path-include=/usr/share/doc/relay/*\n' > /etc/dpkg/dpkg.cfg.d/zz-relay-qa
apt-get update
apt-get install -y --no-install-recommends /package/"$RELAY_DEB" xvfb xauth xdotool x11-utils openbox lxqt-panel dbus-daemon procps
test "$(dpkg-query -W -f='${Version}' relay)" = "$RELAY_VERSION"
test -z "$(dpkg -V relay)"
useradd -m relayqa
install -d -m 700 -o relayqa -g relayqa /tmp/relay-runtime /tmp/relay-proxy-config
runuser -u relayqa -- touch /tmp/relay-proxy-config/relay-proxy-test
export XDG_RUNTIME_DIR=/tmp/relay-runtime GSETTINGS_BACKEND=keyfile
runuser -u relayqa -- env HOME=/home/relayqa XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" XDG_CONFIG_HOME=/tmp/relay-proxy-config GSETTINGS_BACKEND=keyfile dbus-run-session -- /proxy-test --ignored --exact proxy::tests::kde_proxy_retargets_and_restores_owned_settings --nocapture
runuser -u relayqa -- env HOME=/home/relayqa XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" XDG_CONFIG_HOME=/tmp/relay-proxy-config GSETTINGS_BACKEND=keyfile dbus-run-session -- /proxy-test --ignored --exact proxy::tests::gnome_batches_preserve_original_gvariant_values --nocapture
timeout --signal=TERM --kill-after=10s 90s runuser -u relayqa -- env HOME=/home/relayqa XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" GSETTINGS_BACKEND=keyfile QT_QPA_PLATFORM=xcb GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=none XDG_SESSION_TYPE=x11 xvfb-run -a -s '-screen 0 1600x1000x24' dbus-run-session -- bash /session.sh
BASH

cat > "$qa/session.sh" <<'SESSION'
set -euxo pipefail
openbox >/out/openbox.log 2>&1 &
wm=$!
# Use a real SNI host without installing the complete Plasma workspace.
cat > "$HOME/panel.conf" <<'CONF'
panels=panel1
[panel1]
plugins=statusnotifier
position=Bottom
desktop=0
[statusnotifier]
type=statusnotifier
CONF
lxqt-panel --config "$HOME/panel.conf" >/out/panel.log 2>&1 &
panel=$!
launcher=''
cleanup() {
  code=$?
  trap - EXIT
  set +e
  if test "$code" != 0; then
    timeout 3s xwininfo -root -tree >/out/failed-tree.txt 2>&1
  fi
  cp "$HOME/.local/share/relay/ui-startup.log" /out/ui-startup.log 2>/dev/null
  if test -n "$launcher"; then kill -TERM "$launcher" 2>/dev/null; fi
  kill "$panel" "$wm" 2>/dev/null
  exit "$code"
}
trap cleanup EXIT
for i in $(seq 1 15); do
  if gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher IsStatusNotifierHostRegistered 2>/dev/null | grep -q true; then break; fi
  sleep 1
done
gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher IsStatusNotifierHostRegistered | grep -q true
/usr/lib/relay/relay-linux >/out/relay.log 2>&1 &
launcher=$!
log="$HOME/.local/share/relay/ui-startup.log"
ready=false
for i in $(seq 1 30); do
  kill -0 "$launcher"
  ui=$(pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )' | head -1 || :)
  if test -n "$ui"; then
    window=$(xdotool search --onlyvisible --pid "$ui" --name '^Relay$' 2>/dev/null | head -1 || :)
    if test -n "$window" && xwininfo -id "$window" > /out/window.txt 2>/dev/null &&
      awk '/Absolute upper-left X:/{x=$NF} /Absolute upper-left Y:/{y=$NF} /Width:/{w=$NF} /Height:/{h=$NF} /Map State: IsViewable/{mapped=1} END{exit !(mapped && w>=800 && h>=500 && x+w/2>0 && x+w/2<1600 && y+h/2>0 && y+h/2<1000)}' /out/window.txt &&
      grep -qF 'Relay UI host snapshot ready' "$log" 2>/dev/null &&
      pgrep -u "$(id -u)" -x mihomo >/dev/null; then
      ready=true
      break
    fi
  fi
  sleep 1
done
test "$ready" = true
echo 'Installed native UI, successful host snapshot and running Mihomo verified'
kill -TERM "$launcher"
wait "$launcher"
launcher=''
test -z "$(pgrep -u "$(id -u)" -x relay-linux || :)"
test -z "$(pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )' || :)"
test -z "$(pgrep -u "$(id -u)" -x mihomo || :)"
test ! -e "$HOME/.local/share/relay/system-proxy.json"
echo 'Normal exit reaped the UI and core' | tee /out/result.txt
SESSION
docker run --rm -e RELAY_DEB -e RELAY_VERSION -v "$proxy_test:/proxy-test:ro" -v "$(dirname "$deb"):/package:ro" -v "$evidence:/out" -v "$qa/launch.sh:/launch.sh:ro" -v "$qa/session.sh:/session.sh:ro" ubuntu:26.04 bash /launch.sh
