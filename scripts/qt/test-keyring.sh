#!/usr/bin/env bash
# Integration test for an empty, disposable wallet. No host session sockets.
set -euo pipefail
cd "$(dirname "$0")/../.."
bin=$(find src/rust/target/debug/deps -name 'telematrix_protocol-*' -type f -executable -printf '%T@ %p\n' | sort -rn | head -1 | cut -d' ' -f2-)
test -n "$bin"
lib64=usr/lib
[[ -e /usr/lib64/ld-linux-x86-64.so.2 ]] && lib64=usr/lib64
ulimit -c 0
exec bwrap --unshare-all --die-with-parent --new-session --cap-drop ALL \
 --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink "$lib64" /lib64 \
 --proc /proc --dev /dev --tmpfs /etc --tmpfs /run --tmpfs /tmp --tmpfs /home --dir /home/test \
 --ro-bind "$PWD/$bin" /test --ro-bind "$PWD/tools/lib" /libs \
 --clearenv --setenv HOME /home/test --setenv PATH /usr/bin --setenv LANG C.UTF-8 \
 --setenv USER test --setenv XDG_RUNTIME_DIR /tmp/runtime --chdir /home/test /bin/bash -eu <<'GUEST'
mkdir -m700 /tmp/runtime
touch /tmp/tm-test-sandbox
echo "test:x:$(id -u):$(id -g):Test:/home/test:/bin/sh" >/etc/passwd
dbus-uuidgen --ensure=/etc/machine-id
export DBUS_SESSION_BUS_ADDRESS=unix:path=/tmp/tm-private-bus
sed '/<standard_session_servicedirs/d; /<includedir/d' /usr/share/dbus-1/session.conf >/tmp/private.conf
dbus-daemon --config-file=/tmp/private.conf --address="$DBUS_SESSION_BUS_ADDRESS" --fork
probe() {
  echo "Secret Service test $1"
  LD_LIBRARY_PATH=/libs TM_PRIVATE_KEYRING_TEST=$1 timeout 18 /test --exact keychain::tests::isolated_secret_service --nocapture > /tmp/result || { cat /tmp/result; exit 1; }
  grep '1 passed' /tmp/result
}
probe missing
unlock_wallet() {
  printf '%s' test-only | gnome-keyring-daemon --unlock --components=secrets >/dev/null
  gnome-keyring-daemon --start --components=secrets >/dev/null
}
unlock_wallet
probe write
probe read
probe write
gdbus call --session --dest org.freedesktop.secrets --object-path /org/freedesktop/secrets --method org.freedesktop.Secret.Service.Lock "['/org/freedesktop/secrets/collection/login']"
probe locked
# Restart the disposable daemon as on a new login.
kill "$(pgrep -x gnome-keyring-d)"
sleep 0.5
unlock_wallet
probe read
GUEST
