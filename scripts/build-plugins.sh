#!/bin/sh
# Build the rust plugins and lay them out as bundles:
#   dist/<name>/plugin.toml
#   dist/<name>/<name>.wasm
# Plugins that need wasi say so in Cargo.toml:
#   [package.metadata.plughost]
#   target = "wasm32-wasip1"
set -eu
cd "$(dirname "$0")/.."
out=${DIST:-dist}

target_of() {
    if grep -q '^target = "wasm32-wasip1"' "$1/Cargo.toml"; then
        echo wasm32-wasip1
    else
        echo wasm32-unknown-unknown
    fi
}

for target in wasm32-unknown-unknown wasm32-wasip1; do
    pkgs=""
    for dir in plugins/rust/*/; do
        [ "$(target_of "$dir")" = "$target" ] && pkgs="$pkgs -p $(basename "$dir")"
    done
    [ -n "$pkgs" ] || continue
    # shellcheck disable=SC2086
    cargo build -q --profile plugin --target $target $pkgs
done

for dir in plugins/rust/*/; do
    name=$(basename "$dir")
    target=$(target_of "$dir")
    mkdir -p "$out/$name"
    cp "target/$target/plugin/$name.wasm" "$out/$name/"
    cp "$dir/plugin.toml" "$out/$name/"
    # anything else next to the manifest (palettes etc.) ships in the bundle
    for extra in "$dir"*/; do
        case $(basename "$extra") in
            src) ;;
            *) cp -r "$extra" "$out/$name/" ;;
        esac
    done
done
echo "bundles in $out/:" $(ls "$out")
