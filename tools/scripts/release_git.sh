#!/usr/bin/env bash
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$ROOT"

if [[ -n "$(git status --porcelain)" ]]; then
  echo "release_git: refusing dirty working tree" >&2
  exit 1
fi

BRANCH="$(git rev-parse --abbrev-ref HEAD)"
if [[ "$BRANCH" != "main" ]]; then
  echo "release_git: refusing release from branch $BRANCH (must be main)" >&2
  exit 1
fi

bash "$ROOT/tools/scripts/secrets_check.sh" </dev/null
make check </dev/null
cargo build --release --locked </dev/null

VERSION="$("$ROOT/target/release/dev" --version)"
TAG="v${VERSION}"
if git rev-parse "$TAG" >/dev/null 2>&1; then
  echo "release_git: ok — tag $TAG already exists for dev $VERSION (idempotent no-op)"
  exit 0
fi

git tag -a "$TAG" -m "Release $TAG"
git push origin main "$TAG" </dev/null
echo "release_git: ok — pushed main and $TAG (install: cargo install --git https://github.com/danielgomezrico/mdev-cli --tag $TAG)"
