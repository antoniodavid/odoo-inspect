#!/usr/bin/env sh
# Installer for odoo-inspect (Linux x86_64, macOS arm64/x86_64).
# Usage:
#   curl -fsSL https://antoniodavid.github.io/odoo-inspect/install.sh | sh
#   curl -fsSL https://antoniodavid.github.io/odoo-inspect/install.sh | sh -s -- --version v0.5.0 --dir "$HOME/.local/bin"

set -eu

REPO="antoniodavid/odoo-inspect"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${ODOO_INSPECT_VERSION:-}"

usage() {
    cat <<'EOF'
Install odoo-inspect prebuilt binary (with SHA-256 verification) or fall back to cargo.

Options:
  --version <tag>   Install a specific release tag (e.g. v0.5.0). Defaults to latest release.
  --dir <path>      Destination directory (default: $HOME/.local/bin or $INSTALL_DIR).
  -h, --help        Show this help message.

Environment:
  ODOO_INSPECT_VERSION   Same as --version
  INSTALL_DIR            Same as --dir
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            if [ "$#" -lt 2 ]; then
                echo "error: --version requires a value" >&2
                exit 1
            fi
            VERSION="$2"
            shift 2
            ;;
        --dir)
            if [ "$#" -lt 2 ]; then
                echo "error: --dir requires a value" >&2
                exit 1
            fi
            INSTALL_DIR="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

detect_target() {
    os="$(uname -s)"
    arch="$(uname -m)"
    case "$os/$arch" in
        Linux/x86_64|Linux/amd64)
            echo "x86_64-unknown-linux-gnu"
            ;;
        Darwin/arm64|Darwin/aarch64)
            echo "aarch64-apple-darwin"
            ;;
        Darwin/x86_64)
            echo "x86_64-apple-darwin"
            ;;
        *)
            echo ""
            ;;
    esac
}

fallback_cargo() {
    if command -v cargo >/dev/null 2>&1; then
        echo "Falling back to cargo install --git https://github.com/${REPO} ..." >&2
        if [ -n "$VERSION" ]; then
            cargo install --git "https://github.com/${REPO}" --tag "$VERSION" --locked
        else
            cargo install --git "https://github.com/${REPO}" --locked
        fi
        exit 0
    fi
    echo "error: no prebuilt binary available for this environment and cargo is not installed." >&2
    echo "Install Rust from https://rustup.rs and run:" >&2
    echo "  cargo install --git https://github.com/${REPO}" >&2
    exit 1
}

download() {
    url="$1"
    dest="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$url" -o "$dest"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$dest" "$url"
    else
        echo "error: curl or wget is required to download odoo-inspect" >&2
        exit 1
    fi
}

resolve_latest_tag() {
    api_url="https://api.github.com/repos/${REPO}/releases/latest"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$api_url" 2>/dev/null \
            | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' \
            | head -n 1
    elif command -v wget >/dev/null 2>&1; then
        wget -qO- "$api_url" 2>/dev/null \
            | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' \
            | head -n 1
    else
        echo ""
    fi
}

verify_sha256() {
    archive_file="$1"
    sums_file="$2"
    archive_name="$(basename "$archive_file")"
    expected="$(grep "[[:space:]]${archive_name}\$" "$sums_file" | head -n 1 | awk '{print $1}')"
    if [ -z "$expected" ]; then
        echo "error: checksum entry for ${archive_name} not found in SHA256SUMS.txt" >&2
        return 1
    fi
    if command -v sha256sum >/dev/null 2>&1; then
        actual="$(sha256sum "$archive_file" | awk '{print $1}')"
    elif command -v shasum >/dev/null 2>&1; then
        actual="$(shasum -a 256 "$archive_file" | awk '{print $1}')"
    else
        echo "warning: neither sha256sum nor shasum found; skipping checksum verification" >&2
        return 0
    fi
    if [ "$actual" != "$expected" ]; then
        echo "error: SHA-256 mismatch for ${archive_name}" >&2
        echo "  expected: ${expected}" >&2
        echo "  actual:   ${actual}" >&2
        return 1
    fi
}

TARGET="$(detect_target)"
if [ -z "$TARGET" ]; then
    echo "note: no prebuilt archive for $(uname -s)/$(uname -m)." >&2
    fallback_cargo
fi

if [ -z "$VERSION" ]; then
    VERSION="$(resolve_latest_tag || true)"
fi

if [ -z "$VERSION" ]; then
    echo "note: could not resolve a published GitHub release tag." >&2
    fallback_cargo
fi

ARCHIVE="odoo-inspect-${VERSION}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

echo "Downloading ${ARCHIVE} (${VERSION})..."
if ! download "${BASE_URL}/${ARCHIVE}" "${TMP_DIR}/${ARCHIVE}"; then
    echo "note: release archive ${ARCHIVE} is not available yet." >&2
    fallback_cargo
fi

if ! download "${BASE_URL}/SHA256SUMS.txt" "${TMP_DIR}/SHA256SUMS.txt"; then
    echo "error: could not download SHA256SUMS.txt for ${VERSION}" >&2
    exit 1
fi

verify_sha256 "${TMP_DIR}/${ARCHIVE}" "${TMP_DIR}/SHA256SUMS.txt"

mkdir -p "$INSTALL_DIR"
tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "$TMP_DIR"
if [ ! -f "${TMP_DIR}/odoo-inspect" ]; then
    echo "error: extracted archive did not contain odoo-inspect binary" >&2
    exit 1
fi

install -m 0755 "${TMP_DIR}/odoo-inspect" "${INSTALL_DIR}/odoo-inspect" 2>/dev/null \
    || { cp "${TMP_DIR}/odoo-inspect" "${INSTALL_DIR}/odoo-inspect" && chmod +x "${INSTALL_DIR}/odoo-inspect"; }

echo "Installed: ${INSTALL_DIR}/odoo-inspect"
"${INSTALL_DIR}/odoo-inspect" --version

case ":${PATH}:" in
    *":${INSTALL_DIR}:"*)
        ;;
    *)
        echo ""
        echo "Add ${INSTALL_DIR} to your PATH to run 'odoo-inspect' directly:"
        echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
        ;;
esac
