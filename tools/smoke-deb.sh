#!/usr/bin/env bash
# Installs a .deb on a bare system and checks that the app renders a PDF. It
# changes the system it runs on, so run it as root in a throwaway container:
#   tools/smoke-deb.sh PACKAGE.deb FILE.pdf
set -euo pipefail

deb=$(realpath "$1")
cp "$2" /tmp/smoke.pdf
export DEBIAN_FRONTEND=noninteractive

apt-get update -qq
# Only what the package itself asks for, so a missing dependency fails here.
apt-get install -y -qq --no-install-recommends "$deb" >/dev/null
for program in oryc oryc-desktop oryc-bridge; do
  if ldd "$(command -v "$program")" | grep 'not found'; then
    echo "$program is missing a library" >&2
    exit 1
  fi
done
command -v ssh >/dev/null || { echo 'ssh is not installed' >&2; exit 1; }
oryc --version

# A container has neither a display nor a session bus.
apt-get install -y -qq --no-install-recommends xvfb xauth dbus-daemon >/dev/null
# WebKitGTK cannot set up its sandbox inside a container.
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1
# The status reports the page count only once the app has rendered the file.
timeout 120 dbus-run-session -- xvfb-run --auto-servernum bash -euo pipefail -c '
  oryc open --id smoke /tmp/smoke.pdf
  status=$(oryc inspect --id smoke --wait --timeout 60 --json)
  echo "$status"
  grep -q "\"pages\":6" <<<"$status"
'
