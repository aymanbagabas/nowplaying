#!/usr/bin/env bash
# Records demo/demo.gif with two fake MPRIS players on a private session bus.
# Run it on Linux from anywhere in the repository. See demo/README.md.
set -euo pipefail

repo=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
work=/tmp/now-demo

cargo build --quiet --release --package nowplaying-cli --manifest-path "$repo/Cargo.toml"
target=$(cargo metadata --format-version 1 --no-deps --manifest-path "$repo/Cargo.toml" |
  jq -r .target_directory)

rm -rf "$work"
mkdir -p "$work/covers"
cp "$repo/demo/demo.tape" "$repo/demo/fakeplayer.py" "$target/release/now" "$work/"

# Plain gradients stand in for the album covers.
for cover in opera:3b0764:db2777 jazz:1e3a8a:f59e0b wywh:0f172a:ea580c wall:18181b:e5e7eb; do
  IFS=: read -r name from to <<<"$cover"
  ffmpeg -loglevel error -y -f lavfi \
    -i "gradients=s=600x600:c0=0x$from:c1=0x$to:x0=0:y0=0:x1=600:y1=600:nb_colors=2" \
    -frames:v 1 -q:v 3 "$work/covers/$name.jpg"
done

cd "$work"
DEMO="$work" PATH="$work:$PATH" dbus-run-session -- vhs demo.tape
cp demo.gif "$repo/demo/demo.gif"
rm -rf "$work"
