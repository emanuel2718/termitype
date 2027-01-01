#!/bin/bash

set -euo pipefail

PREFIX=""
UNINSTALL=false

usage() {
    cat << EOF
Usage: $0 [OPTIONS]

Install Termitype from the latest GitHub release.

OPTIONS:
    -p, --prefix DIR    Install to DIR/bin (default: /usr/local/bin or ~/bin on Windows)
    -u, --uninstall     Uninstall Termitype
    -h, --help          Show this help message
    -v, --version       Show version and exit

EXAMPLES:
    $0
    $0 --prefix ~
    $0 --uninstall

EOF
}

check_command() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "Error: $1 is required but not installed."
        exit 1
    fi
}

while [[ $# -gt 0 ]]; do
    case $1 in
        -p|--prefix)
            if [[ -z "${2:-}" || "$2" == -* ]]; then
                echo "Error: --prefix needs a directory." >&2
                exit 1
            fi
            PREFIX="$2"
            shift 2
            ;;
        -u|--uninstall)
            UNINSTALL=true
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        -v|--version)
            echo "Termitype installer version 1.0"
            exit 0
            ;;
        *)
            echo "Unknown option: $1"
            usage
            exit 1
            ;;
    esac
done

case $(uname -s) in
    Darwin) os="apple-darwin" ;;
    # works on every distribution, however old
    Linux) os="unknown-linux-musl" ;;
    MINGW*|MSYS*|CYGWIN*) os="pc-windows-msvc" ;;
    *) echo "Unsupported OS: $(uname -s)"; exit 1 ;;
esac

if [[ "$os" == "pc-windows-msvc" ]]; then
    INSTALL_DIR="${PREFIX:-$HOME}/bin"
    binary="termitype.exe"
    extension="zip"
else
    INSTALL_DIR="${PREFIX:-/usr/local}/bin"
    binary="termitype"
    extension="tar.gz"
fi

# Only system directories need elevated privileges, including when bin is new.
in_bin() {
    local parent="$INSTALL_DIR"
    while [[ ! -d "$parent" ]]; do
        parent=$(dirname "$parent")
    done
    if [[ -w "$parent" || "$os" == "pc-windows-msvc" ]]; then
        "$@"
    else
        sudo "$@"
    fi
}

if [[ "$UNINSTALL" == true ]]; then
    if [[ -f "$INSTALL_DIR/$binary" ]]; then
        in_bin rm -f "$INSTALL_DIR/$binary"
        echo "Termitype uninstalled successfully."
    else
        echo "Termitype not found in $INSTALL_DIR."
    fi
    exit 0
fi

case $(uname -m) in
    x86_64) arch="x86_64" ;;
    aarch64|arm64) arch="aarch64" ;;
    *) echo "Unsupported architecture: $(uname -m)"; exit 1 ;;
esac

check_command curl
check_command install
if [[ "$extension" == "tar.gz" ]]; then
    check_command tar
    extract=(tar -xzf)
elif command -v unzip >/dev/null 2>&1; then
    extract=(unzip -q)
elif command -v 7z >/dev/null 2>&1; then
    extract=(7z x -y -bso0)
else
    echo "Error: The Windows ZIP requires unzip or 7z." >&2
    exit 1
fi

VERSION=$(curl -fsSL https://api.github.com/repos/emanuel2718/termitype/releases/latest | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p')
if [[ -z "$VERSION" ]]; then
    echo "Error: Could not determine the latest release." >&2
    exit 1
fi
platform="${arch}-${os}"

temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
archive_name="termitype-${VERSION}-${platform}"
url="https://github.com/emanuel2718/termitype/releases/download/${VERSION}/${archive_name}.${extension}"
archive_file="$temp/termitype.$extension"

echo "Downloading Termitype ${VERSION}..."
if ! curl -fL "$url" -o "$archive_file"; then
    echo "Error: There is no download of Termitype ${VERSION} for ${platform}."
    exit 1
fi

echo "Extracting..."
# Use a relative archive name so native Windows tools never see a Git Bash path.
(cd "$temp" && "${extract[@]}" "${archive_file##*/}")

binary_path="$temp/$archive_name/$binary"
if [[ ! -f "$binary_path" ]]; then
    echo "Error: Binary '$binary' not found after extraction."
    exit 1
fi

echo "Installing to $INSTALL_DIR..."

if [[ ! -d "$INSTALL_DIR" ]]; then
    in_bin mkdir -p "$INSTALL_DIR"
fi

in_bin install -m 755 "$binary_path" "$INSTALL_DIR/$binary"

echo "Termitype installed successfully!"

if [[ ":${PATH}:" != *":$INSTALL_DIR:"* ]]; then
    echo "Note: Add $INSTALL_DIR to your PATH if not already present."
fi
