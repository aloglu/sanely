#!/bin/sh
# One-line installer and updater for sanely:
#   curl -fsSL https://raw.githubusercontent.com/aloglu/sanely/main/install.sh | sh

set -eu

REPO="${SANELY_REPO:-aloglu/sanely}"
INSTALL_DIR="${SANELY_INSTALL_DIR:-${XDG_BIN_HOME:-$HOME/.local/bin}}"
VERSION="${SANELY_VERSION:-latest}"

# Enable contextual ANSI colors only on interactive terminals when NO_COLOR is unset.
if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
  C_RESET="$(printf '\033[0m')"
  C_BOLD="$(printf '\033[1m')"
  C_CYAN="$(printf '\033[36m')"
  C_GREEN="$(printf '\033[1;32m')"
  C_YELLOW="$(printf '\033[1;33m')"
  C_RED="$(printf '\033[1;31m')"
  C_DIM="$(printf '\033[2m')"
else
  C_RESET=""
  C_BOLD=""
  C_CYAN=""
  C_GREEN=""
  C_YELLOW=""
  C_RED=""
  C_DIM=""
fi

info()    { printf '%s→%s %s\n' "$C_BOLD" "$C_RESET" "$1"; }
success() { printf '%s✓%s %s\n' "$C_GREEN" "$C_RESET" "$1"; }
warn()    { printf '%s!%s %s\n' "$C_YELLOW" "$C_RESET" "$1"; }
fail()    { printf '%s✗%s %s\n' "$C_RED" "$C_RESET" "$1" >&2; exit 1; }

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    fail "Required tool \"$1\" is not installed."
  fi
}

need_cmd curl
need_cmd sha256sum
need_cmd uname

printf '%ssanely%s  %sSane command-line scanning for Linux, powered by SANE%s\n\n' \
  "$C_BOLD" "$C_RESET" "$C_DIM" "$C_RESET"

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
    fail "No prebuilt binary for $OS/$ARCH. Build from source with: cargo install --git https://github.com/$REPO"
    ;;
esac

if [ "$VERSION" = "latest" ]; then
  info "Checking latest release ($REPO)..."
  API_URL="https://api.github.com/repos/$REPO/releases/latest"
  TAG="$(curl -fsSL --proto '=https' -H 'Accept: application/vnd.github+json' "$API_URL" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  if [ -z "$TAG" ]; then
    fail "Could not find a published release for $REPO."
  fi
else
  TAG="$VERSION"
fi

BASE_URL="https://github.com/$REPO/releases/download/$TAG"
TMP_DIR="$(mktemp -d)"
chmod 700 "$TMP_DIR"
trap 'rm -rf "$TMP_DIR"' EXIT

info "Downloading sanely $TAG ($ASSET)..."
curl -fsSL --proto '=https' -o "$TMP_DIR/$ASSET" "$BASE_URL/$ASSET"
curl -fsSL --proto '=https' -o "$TMP_DIR/SHA256SUMS" "$BASE_URL/SHA256SUMS"

info "Verifying SHA-256 checksum..."
EXPECTED_LINE="$(grep -E "[[:space:]]$ASSET\$" "$TMP_DIR/SHA256SUMS" || true)"
if [ -z "$EXPECTED_LINE" ]; then
  fail "Checksum for $ASSET not found in SHA256SUMS."
fi
printf '%s\n' "$EXPECTED_LINE" > "$TMP_DIR/expected.sha256"
(cd "$TMP_DIR" && sha256sum --check --status expected.sha256)

mkdir -p "$INSTALL_DIR"
cp "$TMP_DIR/$ASSET" "$INSTALL_DIR/.sanely.new"
chmod 755 "$INSTALL_DIR/.sanely.new"
mv "$INSTALL_DIR/.sanely.new" "$INSTALL_DIR/sanely"

success "Installed sanely $TAG to $INSTALL_DIR/sanely"

case ":${PATH:-}:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    printf '\n'
    warn "$INSTALL_DIR is not in your PATH."
    printf '  Add this line to your shell profile (~/.bashrc or ~/.zshrc):\n'
    printf '  %sexport PATH="%s:$PATH"%s\n' "$C_CYAN" "$INSTALL_DIR" "$C_RESET"
    ;;
esac

if ! command -v scanimage >/dev/null 2>&1; then
  printf '\n'
  warn "SANE (scanimage) was not found on your system."
  printf '  %sInstall sane-utils (Debian/Ubuntu) or sane (Arch/Fedora) to scan from hardware.%s\n' \
    "$C_DIM" "$C_RESET"
fi

printf '\nRun %ssanely%s to get started.\n' "$C_CYAN" "$C_RESET"
