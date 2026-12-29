#!/usr/bin/env bash
# Disposable container install/exit regression, never touches host desktop settings.
set -euxo pipefail
deb=$(realpath "${1:?Pass the installer .deb}")
export RELAY_DEB=$(basename "$deb")
export RELAY_VERSION=$(dpkg-deb -f "$deb" Version)
proxy_test_mount=()
if [[ -n "${2:-}" ]]; then
  proxy_test=$(realpath "$2")
  test -x "$proxy_test"
  proxy_test_mount=(-v "$proxy_test:/proxy-test:ro")
fi
(cd "$(dirname "$deb")" && sha256sum -c "$RELAY_DEB.sha256")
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
apt-get install -y --no-install-recommends /package/"$RELAY_DEB" xvfb xauth xdotool x11-utils openbox imagemagick strace plasma-workspace desktop-file-utils fontconfig
desktop-file-validate /usr/share/applications/net.relay.client.desktop
test "$(dpkg-query -W -f='${Version}' relay)" = "$RELAY_VERSION"
test -z "$(dpkg -V relay)"
dpkg-query -W fonts-noto-cjk
fc-match ':lang=zh-cn' | tee /out/cjk-font.txt
grep -qi 'Noto.*CJK' /out/cjk-font.txt
useradd -m relayqa
runuser -u relayqa -- mkdir -p /home/relayqa/.local/share/relay
runuser -u relayqa -- touch /home/relayqa/.local/share/relay/user-data-marker
mkdir -p /var/lib/relay/cores
touch /var/lib/relay/cores/test-cache
install -d -m 700 -o relayqa -g relayqa /tmp/relay-runtime
export XDG_RUNTIME_DIR=/tmp/relay-runtime
if test -x /proxy-test; then
  install -d -m 700 -o relayqa -g relayqa /tmp/relay-proxy-config
  runuser -u relayqa -- touch /tmp/relay-proxy-config/relay-proxy-test
  runuser -u relayqa -- env HOME=/home/relayqa XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" XDG_CONFIG_HOME=/tmp/relay-proxy-config GSETTINGS_BACKEND=keyfile dbus-run-session -- /proxy-test --ignored --exact proxy::tests::kde_proxy_retargets_and_restores_owned_settings --nocapture | tee /out/proxy-ownership.txt
  runuser -u relayqa -- env HOME=/home/relayqa XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" XDG_CONFIG_HOME=/tmp/relay-proxy-config GSETTINGS_BACKEND=keyfile dbus-run-session -- /proxy-test --ignored --exact proxy::tests::gnome_batches_preserve_original_gvariant_values --nocapture | tee /out/proxy-batches.txt
fi
export QT_QPA_PLATFORM=xcb
export GDK_BACKEND=x11
export GSK_RENDERER=cairo
export GTK_A11Y=none
export GSETTINGS_BACKEND=keyfile
export XDG_CURRENT_DESKTOP=KDE
export KDE_FULL_SESSION=true
export XDG_SESSION_TYPE=x11
timeout --signal=TERM --kill-after=10s 180s runuser -u relayqa -- env HOME=/home/relayqa XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" QT_QPA_PLATFORM="$QT_QPA_PLATFORM" GDK_BACKEND="$GDK_BACKEND" GSK_RENDERER="$GSK_RENDERER" GTK_A11Y="$GTK_A11Y" GSETTINGS_BACKEND="$GSETTINGS_BACKEND" XDG_CURRENT_DESKTOP="$XDG_CURRENT_DESKTOP" KDE_FULL_SESSION="$KDE_FULL_SESSION" XDG_SESSION_TYPE="$XDG_SESSION_TYPE" xvfb-run -a -s '-screen 0 1600x1000x24' dbus-run-session -- bash /session.sh
apt-get install -y --reinstall --no-install-recommends /package/"$RELAY_DEB"
test -z "$(dpkg -V relay)"
test -f /home/relayqa/.local/share/relay/user-data-marker
apt-get remove -y relay
test ! -e /usr/bin/relay
test -f /home/relayqa/.local/share/relay/user-data-marker
test -f /var/lib/relay/cores/test-cache
apt-get purge -y relay
test ! -d /var/lib/relay/cores
test -f /home/relayqa/.local/share/relay/user-data-marker
echo 'APT install/reinstall/remove/purge passed; user data preserved' | tee /out/lifecycle.txt
BASH
cat > "$qa/session.sh" <<'SESSION'
set -euxo pipefail
openbox >/out/openbox.log 2>&1 &
wm=$!
kded6 >/out/kded.log 2>&1 &
kde=$!
trace_pid=''
launcher=''
cleanup() {
  code=$?
  trap - EXIT
  set +e
  if test "$code" != 0; then
    timeout 3s xwininfo -root -tree >/out/failed-tree.txt 2>&1
    timeout 3s import -window root /out/failed-desktop.png
    python3 /trace-check.py
  fi
  cp "$HOME/.local/share/relay/ui-startup.log" /out/ui-startup.log 2>/dev/null || :
  if test -n "$launcher"; then kill -TERM "$launcher" 2>/dev/null || :; fi
  sleep 1
  # Disposable relayqa only; no user process or system proxy is touched.
  pkill -TERM -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )' 2>/dev/null || :
  pkill -TERM -u "$(id -u)" -x kdialog 2>/dev/null || :
  if test -n "$launcher"; then kill -KILL "$launcher" 2>/dev/null || :; fi
  if test -n "$trace_pid"; then kill -TERM "$trace_pid" 2>/dev/null || :; fi
  kill "$kde" "$wm" 2>/dev/null || :
  rm -f /out/trace.*
  exit "$code"
}
trap cleanup EXIT
# Real KDE's StatusNotifierWatcher module: no test implementation.
for i in $(seq 1 15); do
  if gdbus introspect --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher >/out/statusnotifier.txt 2>&1; then break; fi
  gdbus call --session --dest org.kde.kded6 --object-path /kded --method org.kde.kded6.loadModule statusnotifierwatcher || :
  sleep 1
done
gdbus introspect --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher >/out/statusnotifier.txt
gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher IsStatusNotifierHostRegistered | tee /out/watcher-host.txt
grep -q true /out/watcher-host.txt
strace -ff -e trace=read,write -s 32768 -o /out/trace /usr/lib/relay/relay-linux >/out/relay.log 2>&1 &
trace_pid=$!
window=''
for i in $(seq 1 35); do
  launcher=$(pgrep -u "$(id -u)" -x relay-linux | head -1 || :)
  ui=$(pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )' | head -1 || :)
  if test -n "$ui"; then
    window=$(xdotool search --onlyvisible --pid "$ui" --name '^Relay$' 2>/dev/null | head -1 || :)
  fi
  if test -n "$window"; then break; fi
  sleep 1
done
test -n "$launcher"
test -n "$ui"
test -n "$window"
xwininfo -id "$window" | tee /out/window.txt
grep -q 'Map State: IsViewable' /out/window.txt
awk '/Width:/{if($2<800) exit 1} /Height:/{if($2<500) exit 1}' /out/window.txt
pgrep -u "$(id -u)" -x mihomo >/out/core-pid.txt
sleep 5
timeout 6s xdotool windowactivate --sync "$window"
import -window "$window" /out/launch-window.png
python3 /trace-check.py
grep -F 'Relay UI host snapshot ready' "$HOME/.local/share/relay/ui-startup.log"
# Record real per-process resident/virtual memory in KiB for release comparisons.
ps -o pid,rss,vsz,comm -p "$launcher,$ui,$(cat /out/core-pid.txt)" | tee /out/process-memory-startup.txt
# Minimize an existing UI then activate from the tray/service again.
first_ui="$ui"
xdotool windowminimize "$window"
for i in $(seq 1 8); do
  if ! xwininfo -id "$window" | grep -q 'Map State: IsViewable'; then break; fi
  sleep 1
done
! xwininfo -id "$window" | grep -q 'Map State: IsViewable'
kill -USR1 "$launcher"
for i in $(seq 1 12); do
  if xwininfo -id "$window" | grep -q 'Map State: IsViewable'; then break; fi
  sleep 1
done
xwininfo -id "$window" | tee /out/minimized-reopened-window.txt
grep -q 'Map State: IsViewable' /out/minimized-reopened-window.txt
test "$first_ui" = "$(pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )' | head -1)"
import -window "$window" /out/minimized-reopen.png
timeout 6s xdotool windowactivate --sync "$window"
xdotool key --clearmodifiers alt+F4
for i in $(seq 1 10); do
  if ! xdotool search --onlyvisible --pid "$ui" --name '^Relay$' >/dev/null 2>&1; then break; fi
  sleep 1
done
! xdotool search --onlyvisible --pid "$ui" --name '^Relay$' >/dev/null 2>&1
# Last-window close is a WM_DELETE_WINDOW event; wait for that runner's clean exit.
for i in $(seq 1 12); do
  if ! kill -0 "$first_ui" 2>/dev/null; then break; fi
  sleep 1
done
! kill -0 "$first_ui" 2>/dev/null
kill -0 "$launcher"
kill -USR1 "$launcher"
window=''
for i in $(seq 1 20); do
  ui=$(pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )' | head -1 || :)
  if test -n "$ui"; then window=$(xdotool search --onlyvisible --pid "$ui" --name '^Relay$' 2>/dev/null | head -1 || :); fi
  if test -n "$window"; then break; fi
  sleep 1
done
test -n "$window"
xwininfo -id "$window" >/out/reopened-window.txt
grep -q 'Map State: IsViewable' /out/reopened-window.txt
test "$ui" != "$first_ui"
for i in $(seq 1 8); do
  if test "$(grep -Fc 'Relay UI host snapshot ready' "$HOME/.local/share/relay/ui-startup.log")" -ge 2; then break; fi
  sleep 1
done
test "$(grep -Fc 'Relay UI host snapshot ready' "$HOME/.local/share/relay/ui-startup.log")" -ge 2
python3 /trace-check.py
import -window "$window" /out/reopened-window.png
ps -o pid,rss,vsz,comm -p "$launcher,$ui,$(cat /out/core-pid.txt)" | tee /out/process-memory-reopen.txt
old_launcher="$launcher"
old_ui="$ui"
old_core=$(cat /out/core-pid.txt)
kill -TERM "$launcher"
for i in $(seq 1 12); do
  if ! kill -0 "$trace_pid" 2>/dev/null; then break; fi
  sleep 1
done
! kill -0 "$trace_pid" 2>/dev/null
wait "$trace_pid"
trace_pid=''
launcher=''
! pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )'
! pgrep -u "$(id -u)" -x mihomo
! kill -0 "$old_launcher" 2>/dev/null
! kill -0 "$old_ui" 2>/dev/null
! kill -0 "$old_core" 2>/dev/null
# Start again after complete shutdown, using the installed executable.
strace -ff -e trace=read,write -s 32768 -o /out/trace /usr/lib/relay/relay-linux >>/out/relay.log 2>&1 &
trace_pid=$!
window=''
for i in $(seq 1 25); do
  launcher=$(pgrep -u "$(id -u)" -x relay-linux | head -1 || :)
  ui=$(pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )' | head -1 || :)
  if test -n "$ui"; then window=$(xdotool search --onlyvisible --pid "$ui" --name '^Relay$' 2>/dev/null | head -1 || :); fi
  if test -n "$window"; then break; fi
  sleep 1
done
test -n "$window"
test "$launcher" != "$old_launcher"
test "$ui" != "$old_ui"
test "$(pgrep -u "$(id -u)" -x mihomo)" != "$old_core"
for i in $(seq 1 8); do
  if test "$(grep -Fc 'Relay UI host snapshot ready' "$HOME/.local/share/relay/ui-startup.log")" -ge 3; then break; fi
  sleep 1
done
test "$(grep -Fc 'Relay UI host snapshot ready' "$HOME/.local/share/relay/ui-startup.log")" -ge 3
import -window "$window" /out/fresh-after-exit.png
kill -TERM "$launcher"
for i in $(seq 1 12); do
  if ! kill -0 "$trace_pid" 2>/dev/null; then break; fi
  sleep 1
done
! kill -0 "$trace_pid" 2>/dev/null
wait "$trace_pid"
trace_pid=''
launcher=''
! pgrep -u "$(id -u)" -x relay-linux
! pgrep -u "$(id -u)" -f '^/usr/lib/relay/relay-native-ui($| )'
! pgrep -u "$(id -u)" -x mihomo
echo 'Installed program: native visible UI, real IPC, minimized reopen, close/reopen, clean exit and fresh relaunch passed' | tee /out/result.txt
SESSION
cat > "$qa/trace-check.py" <<'PY'
import ast
import collections
import glob
import json
import re

# The disposable process makes real launcher/runner requests. Keep
# no raw trace in the artifact, only verified method names and flags.
chunks = collections.defaultdict(str)
for f in glob.glob('/out/trace.*'):
    for line in open(f, errors='replace'):
        m = re.search(r'(read|write)\((\d+), ("(?:\\.|[^"\\])*")', line)
        if not m:
            continue
        try:
            s = ast.literal_eval(m[3])
        except (ValueError, SyntaxError):
            continue
        chunks[f, m[1], m[2]] += s
requests = set()
commands = set()
running = False
memory = False
desktop_safe = False
for stream in chunks.values():
    for line in stream.splitlines():
        if not line.startswith('{'):
            continue
        try:
            obj = json.loads(line)
        except (ValueError, TypeError):
            continue
        if not isinstance(obj, dict):
            continue
        if isinstance(obj.get('name'), str):
            requests.add(obj['name'])
            data = obj.get('data')
            if isinstance(data, dict) and isinstance(data.get('command'), str):
                commands.add(data['command'])
        r = obj.get('result')
        if not isinstance(r, dict):
            continue
        if isinstance(r.get('status'), dict) and r['status'].get('running') is True:
            running = True
            memory = memory or (isinstance(r.get("runtime",{}).get("memory"),int) and r["runtime"]["memory"] > 0)
        if r.get('proxy') is False and r.get('tun') is False:
            desktop_safe = True
summary = dict(requests=sorted(requests), commands=sorted(commands), real_core_running=running, real_core_memory=memory, system_proxy_and_tun_off=desktop_safe)
print(summary)
with open('/out/ipc-summary.json', 'w') as f:
    json.dump(summary, f, indent=2)
assert 'client.command' in requests and 'snapshot' in commands
assert 'desktop.state' in requests and running and memory and desktop_safe
PY
docker run --rm --cap-add SYS_PTRACE "${proxy_test_mount[@]}" -e RELAY_DEB -e RELAY_VERSION -v "$(dirname "$deb"):/package:ro" -v "$evidence:/out" -v "$qa/launch.sh:/launch.sh:ro" -v "$qa/session.sh:/session.sh:ro" -v "$qa/trace-check.py:/trace-check.py:ro" ubuntu:26.04 bash /launch.sh
