#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$ROOT"

VERSION="$(python3 -c 'import tomllib, pathlib; print(tomllib.loads(pathlib.Path("Cargo.toml").read_text())["package"]["version"])')"
TAG="v${VERSION}"
LAST_TAG="$(git describe --tags --abbrev=0 2>/dev/null || echo "")"

echo "release_preview: crate=dev version=${VERSION} next_tag=${TAG} previous_tag=${LAST_TAG:-none}"
if [[ -n "$LAST_TAG" ]]; then
  git log --oneline "${LAST_TAG}..HEAD"
else
  git log -n 10 --oneline
fi
echo "release_preview: ok — no tag created and nothing pushed"
