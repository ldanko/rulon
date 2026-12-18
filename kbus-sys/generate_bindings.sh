#!/bin/bash
set -e

cd "$(dirname "${BASH_SOURCE[0]}")"
if [[ -z "$PTXPROJ_PATH" || -z "$CFLAGS_armv7_unknown_linux_gnueabihf" ]]; then
  source ../env-kbus.sh
fi

echo "Generating bindings using PTXPROJ_PATH: $PTXPROJ_PATH"

# Ensure bindgen is installed
if ! command -v bindgen &> /dev/null; then
  echo "bindgen not found. Installing..."
  cargo install bindgen-cli
fi

# Use the same WAGO sysroot, CPU and ABI flags as the ARM build.
read -r -a target_flags <<< "$CFLAGS_armv7_unknown_linux_gnueabihf"
output=$(mktemp src/bindings.rs.XXXXXX)
trap 'rm -f "$output"' EXIT
bindgen wrapper.h \
  --no-doc-comments \
  --blocklist-file '.*/(inttypes|assert)\.h' \
  --output "$output" \
  -- \
  --target="armv7-unknown-linux-gnueabihf" \
  "${target_flags[@]}" \
  -I"$PTXPROJ_PATH/platform-wago-pfcXXX/sysroot-target/usr/include" \
  -I"$PTXPROJ_PATH/platform-wago-pfcXXX/sysroot-target/usr/include/OsLinux"
chmod 644 "$output"
mv "$output" src/bindings.rs

echo "Bindings successfully generated to src/bindings.rs"
