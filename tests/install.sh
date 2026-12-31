#!/bin/bash
# Exercise the public installer against the archive just built, before uploading it.
set -euo pipefail

test_dir=$(mktemp -d)
trap 'rm -rf "$test_dir"' EXIT
export HOME="$test_dir/test home"
export PATH="$test_dir:$PATH"
mkdir -p "$HOME"

# Serve only this build. A writable prefix must never need sudo.
cat > "$test_dir/curl" <<'EOF'
#!/bin/bash
set -eu
case "$2" in
    */releases/latest) printf '{"tag_name":"%s"}\n' "$TAG_NAME" ;;
    */releases/download/"$TAG_NAME/$ARCHIVE_NAME") cp "$ARCHIVE_NAME" "$4" ;;
    *) exit 1 ;;
esac
EOF
printf '#!/bin/bash\nexit 1\n' > "$test_dir/sudo"
chmod +x "$test_dir/curl" "$test_dir/sudo"

binary="$HOME/bin/termitype"
if [[ "$ARCHIVE_NAME" == *.zip ]]; then
    binary+=.exe
fi
bash scripts/install.sh --prefix "$HOME"
"$binary" --version
bash scripts/install.sh --prefix "$HOME" --uninstall
[[ ! -e "$binary" ]]
