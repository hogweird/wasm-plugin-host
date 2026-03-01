#!/bin/sh
# Run every bundle in dist/ over a few synthetic images; results land in
# out/demo/. Build things first:
#   cargo build --release && ./scripts/build-plugins.sh && npm run build:as
set -eu
cd "$(dirname "$0")/.."
bin=${PLUGHOST:-target/release/plughost}
out=out/demo
mkdir -p "$out"

for pattern in gradient checker bars noise; do
    "$bin" gen "$pattern" "$out/$pattern.png" --size 320x200
done

for bundle in dist/*/; do
    name=$(basename "$bundle")
    for pattern in gradient bars; do
        dst="$out/$pattern-$name.png"
        # each plugin gets exactly what it needs, spelled out
        case $name in
            grain) GRAIN_SEED=7 "$bin" run "$bundle/plugin.toml" "$out/$pattern.png" "$dst" \
                --allow env:GRAIN_SEED --allow clock ;;
            palette) "$bin" run "$bundle/plugin.toml" "$out/$pattern.png" "$dst" \
                --allow fs:/palettes -p palette=cga ;;
            boxblur*) "$bin" run "$bundle/plugin.toml" "$out/$pattern.png" "$dst" -p radius=6 ;;
            *) "$bin" run "$bundle/plugin.toml" "$out/$pattern.png" "$dst" ;;
        esac
        echo "$dst"
    done
done
