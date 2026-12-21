#!/bin/sh
# One-line installer and updater for sanely:
#   curl -fsSL https://raw.githubusercontent.com/aloglu/sanely/main/install.sh | sh

set -eu

REPO="${SANELY_REPO:-aloglu/sanely}"
INSTALL_DIR="${SANELY_INSTALL_DIR:-${XDG_BIN_HOME:-$HOME/.local/bin}}"
VERSION="${SANELY_VERSION:-latest}"

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    printf 'Error: required tool "%s" is not installed.\n' "$1" >&2
    exit 1
  fi
}

need_cmd curl
need_cmd sha256sum
need_cmd uname

OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
ARCH="$(uname -m)"

case "$OS/$ARCH" in
  linux/x86_64|linux/amd64)
    ASSET="sanely-linux-x86_64"
    ;;
  linux/aarch64|linux/arm64)
    ASSET="sanely-linux-aarch64"
    ;;
  *)
    printf 'Error: no prebuilt binary for %s/%s.\n' "$OS" "$ARCH" >&2
    printf 'You can build from source with: cargo install --git https://github.com/%s\n' "$REPO" >&2
    exit 1
    ;;
esac

if [ "$VERSION" = "latest" ]; then
  API_URL="https://api.github.com/repos/$REPO/releases/latest"
  TAG="$(curl -fsSL --proto '=https' -H 'Accept: application/vnd.github+json' "$API_URL" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  if [ -z "$TAG" ]; then
    printf 'Error: could not find a published release for %s.\n' "$REPO" >&2
    exit 1
  fi
else
  TAG="$VERSION"
fi

BASE_URL="https://github.com/$REPO/releases/download/$TAG"
TMP_DIR="$(mktemp -d)"
chmod 700 "$TMP_DIR"
trap 'rm -rf "$TMP_DIR"' EXIT

printf 'Downloading sanely %s (%s)...\n' "$TAG" "$ASSET"
curl -fsSL --proto '=https' -o "$TMP_DIR/$ASSET" "$BASE_URL/$ASSET"
curl -fsSL --proto '=https' -o "$TMP_DIR/SHA256SUMS" "$BASE_URL/SHA256SUMS"

printf 'Verifying SHA-256 checksum...\n'
EXPECTED_LINE="$(grep -E "[[:space:]]$ASSET\$" "$TMP_DIR/SHA256SUMS" || true)"
if [ -z "$EXPECTED_LINE" ]; then
  printf 'Error: checksum for %s not found in SHA256SUMS.\n' "$ASSET" >&2
  exit 1
fi
printf '%s\n' "$EXPECTED_LINE" > "$TMP_DIR/expected.sha256"
(cd "$TMP_DIR" && sha256sum --check --status expected.sha256)

mkdir -p "$INSTALL_DIR"
chmod 755 "$TMP_DIR/$ASSET"
mv "$TMP_DIR/$ASSET" "$INSTALL_DIR/sanely"

printf 'Installed sanely %s to %s/sanely\n' "$TAG" "$INSTALL_DIR"

case ":${PATH:-}:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    printf '\nNote: %s is not in your PATH.\n' "$INSTALL_DIR"
    printf 'Add this line to your shell profile (~/.bashrc or ~/.zshrc):\n'
    printf '  export PATH="%s:$PATH"\n' "$INSTALL_DIR"
    ;;
esac

if ! command -v scanimage >/dev/null 2>&1; then
  printf '\nNote: SANE (`scanimage`) was not found on your system.\n'
  printf 'Install `sane-utils` (Debian/Ubuntu) or `sane` (Arch/Fedora) to scan from hardware.\n'
fi

printf '\nRun `sanely` to get started.\n'
