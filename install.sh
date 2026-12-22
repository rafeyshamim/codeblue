#!/bin/sh
# codeblue installer: downloads the latest release binary and checks its SHA-256.
#
#   curl -fsSL https://raw.githubusercontent.com/rafeyshamim/codeblue/main/install.sh | sh
#
# Options (environment variables):
#   CODEBLUE_INSTALL_DIR   where to put `codeblue` (default: ~/.local/bin)
#   CODEBLUE_VERSION       a release tag like v0.2.0 (default: the latest release)
#
# It does not need root. To uninstall: `codeblue uninstall`, then delete the
# binary, ~/.config/codeblue and ~/.local/state/codeblue.

set -eu

REPO="rafeyshamim/codeblue"
INSTALL_DIR="${CODEBLUE_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${CODEBLUE_VERSION:-latest}"
# Testing only: download from another place (for example a local folder).
BASE_URL="${CODEBLUE_BASE_URL:-}"

say() { printf 'codeblue: %s\n' "$*"; }
fail() { printf 'codeblue: error: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = "Linux" ] || fail "codeblue runs on Linux only"
case "$(uname -m)" in
    x86_64 | amd64) ARCH=x86_64 ;;
    aarch64 | arm64) ARCH=aarch64 ;;
    *) fail "unsupported CPU: $(uname -m) (x86_64 and aarch64 are available)" ;;
esac
command -v curl >/dev/null 2>&1 || fail "curl is needed"
command -v tar >/dev/null 2>&1 || fail "tar is needed"
if command -v sha256sum >/dev/null 2>&1; then
    SHA="sha256sum"
elif command -v shasum >/dev/null 2>&1; then
    SHA="shasum -a 256"
else
    fail "sha256sum is needed to check the download"
fi

if [ -z "$BASE_URL" ]; then
    if [ "$VERSION" = "latest" ]; then
        BASE_URL="https://github.com/$REPO/releases/latest/download"
    else
        BASE_URL="https://github.com/$REPO/releases/download/$VERSION"
    fi
    # HTTPS only, also after redirects.
    CURL="curl -fsSL --proto =https --tlsv1.2"
else
    CURL="curl -fsSL"
fi

FILE="codeblue-$ARCH-linux.tar.gz"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

say "downloading $FILE ($VERSION)…"
$CURL -o "$TMP/$FILE" "$BASE_URL/$FILE" || fail "download failed: $BASE_URL/$FILE"
$CURL -o "$TMP/SHA256SUMS" "$BASE_URL/SHA256SUMS" || fail "could not download SHA256SUMS"

say "checking the SHA-256 checksum…"
EXPECTED="$(grep " $FILE\$" "$TMP/SHA256SUMS" | cut -d' ' -f1)"
[ -n "$EXPECTED" ] || fail "$FILE is missing from SHA256SUMS"
ACTUAL="$(cd "$TMP" && $SHA "$FILE" | cut -d' ' -f1)"
[ "$EXPECTED" = "$ACTUAL" ] || fail "checksum mismatch: the download is damaged or was changed"

tar -xzf "$TMP/$FILE" -C "$TMP" codeblue
mkdir -p "$INSTALL_DIR"
# Install next to the old binary, then rename: a running codeblue keeps working.
install -m 755 "$TMP/codeblue" "$INSTALL_DIR/.codeblue.new"
if ! NEW="$("$INSTALL_DIR/.codeblue.new" --version)"; then
    rm -f "$INSTALL_DIR/.codeblue.new"
    fail "codeblue cannot start on this system (it needs glibc 2.35 or newer); nothing was changed"
fi
mv -f "$INSTALL_DIR/.codeblue.new" "$INSTALL_DIR/codeblue"
say "installed $NEW to $INSTALL_DIR/codeblue"

# A running background service still uses the old file: restart it.
# Installed by root it is a system service.
if [ "$(id -u)" = 0 ]; then SCOPE="--system"; else SCOPE="--user"; fi
if command -v systemctl >/dev/null 2>&1 && systemctl "$SCOPE" is-active --quiet codeblue 2>/dev/null; then
    systemctl "$SCOPE" restart codeblue && say "restarted the background service"
fi

case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *) say "note: $INSTALL_DIR is not in your PATH. Add it, for example:"
       LINE="echo 'export PATH=\"$INSTALL_DIR:\$PATH\"' >>"
       case "${SHELL:-}" in
           */fish) say "      fish_add_path \"$INSTALL_DIR\"" ;;
           */zsh) say "      $LINE ~/.zshrc" ;;
           */bash) say "      $LINE ~/.bashrc" ;;
           *) say "      $LINE ~/.profile" ;;
       esac ;;
esac

say "next: run 'codeblue' for the live view, or 'codeblue init' for email alerts."
