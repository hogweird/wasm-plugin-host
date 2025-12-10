#!/bin/sh
# Build the rust plugins and lay them out as bundles:
#   dist/<name>/plugin.toml
#   dist/<name>/<name>.wasm
set -eu
cd "$(dirname "$0")/.."
out=${DIST:-dist}
target=wasm32-unknown-unknown

pkgs=""
for dir in plugins/rust/*/; do
    pkgs="$pkgs -p $(basename "$dir")"
done
# shellcheck disable=SC2086
cargo build -q --profile plugin --target $target $pkgs

for dir in plugins/rust/*/; do
    name=$(basename "$dir")
    mkdir -p "$out/$name"
    cp "target/$target/plugin/$name.wasm" "$out/$name/"
    cp "$dir/plugin.toml" "$out/$name/"
done
echo "bundles in $out/:" $(ls "$out")
