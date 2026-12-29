#!/usr/bin/env bash
# Builds the scrollable clay landing into OUT (default: site/dist).
# Usage: ./build.sh [OUT] [--sound]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out="${1:-$here/dist}"
force_sound="${2:-}"
music_src="$here/public/music"
modules="${CLAY_MODULES:-$HOME/.cache/build-landing-scrolable/clay}"

mkdir -p "$out/music" "$music_src" "$modules"

if [ "$force_sound" = "--sound" ] || [ ! -f "$music_src/install.mp3" ]; then
  "$here/sound/build.sh" "$here/soundtrack.py" "$here/score.json" "$music_src"
fi

[ -d "$modules/node_modules/claymation" ] ||
  npm install --silent --no-audit --no-fund --ignore-scripts --omit=optional --prefix "$modules" claymation@1.4.0 three@0.162.0

NODE_PATH="$modules/node_modules" npx --yes esbuild@0.25 "$here/main.ts" "$here/sculptor.ts" \
  --bundle --minify --format=iife --target=es2022 --outdir="$out" --log-level=warning

cp "$here/index.html" "$here/scene.css" "$here/clay/clay.css" "$here/story/story.css" "$out/"
cp "$music_src/"*.mp3 "$out/music/"
if [ -f "$here/public/og.png" ]; then
  cp "$here/public/og.png" "$out/og.png"
fi
