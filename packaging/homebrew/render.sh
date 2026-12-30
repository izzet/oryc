#!/usr/bin/env sh
# Renders the Homebrew Cask template for a published release.
set -eu

if [ "$#" -ne 4 ]; then
  echo "Usage: $0 <version> <arm64-sha256> <x64-sha256> <output-path>" >&2
  exit 1
fi

VERSION="$1"
SHA256_ARM64="$2"
SHA256_X64="$3"
OUTPUT="$4"

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
TEMPLATE="$SCRIPT_DIR/oryc.rb"

mkdir -p "$(dirname -- "$OUTPUT")"
sed \
  -e "s/__VERSION__/$VERSION/g" \
  -e "s/__SHA256_ARM64__/$SHA256_ARM64/g" \
  -e "s/__SHA256_X64__/$SHA256_X64/g" \
  "$TEMPLATE" > "$OUTPUT"

if grep -Eq '__[A-Z0-9_]+__' "$OUTPUT"; then
  echo "Unresolved placeholder in $OUTPUT" >&2
  exit 1
fi
