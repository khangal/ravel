#!/bin/sh
# Install or update ravel from its latest GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/khangal/ravel/main/install.sh | sh
#
# RAVEL_INSTALL_DIR changes the destination (default: ~/.local/bin).

set -eu

fail() {
    echo "ravel install: $1" >&2
    exit 1
}

fetch() {
    curl --proto '=https' --tlsv1.2 -fsSL -o "$2" "$1" || fail "cannot download $1"
}

detect_target() {
    os=$(uname -s)
    arch=$(uname -m)
    # A shell running under Rosetta reports Intel on Apple Silicon.
    if [ "$os" = Darwin ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ]; then
        arch=arm64
    fi
    case "$os $arch" in
        "Darwin arm64") echo aarch64-apple-darwin ;;
        *) fail "releases are built for Apple Silicon Macs only, not $os $arch. With Rust, run: cargo install --locked --git https://github.com/khangal/ravel" ;;
    esac
}

checksum() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1"
    else
        shasum -a 256 "$1"
    fi | cut -d ' ' -f 1
}

# Everything runs from a function, so a truncated download does nothing.
main() {
    target=$(detect_target)
    archive="ravel-$target.tar.gz"
    base="https://github.com/khangal/ravel/releases/latest/download"
    dir=${RAVEL_INSTALL_DIR:-$HOME/.local/bin}

    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    fetch "$base/$archive" "$tmp/$archive"
    fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS"

    expected=$(awk -v name="$archive" '$2 == name { print $1 }' "$tmp/SHA256SUMS")
    [ -n "$expected" ] || fail "no checksum published for $archive"
    [ "$(checksum "$tmp/$archive")" = "$expected" ] || fail "checksum mismatch for $archive"

    tar -xzf "$tmp/$archive" -C "$tmp" ravel
    version=$("$tmp/ravel" --version) || fail "the downloaded binary does not run here"

    # Rename into place so an update never leaves a half-written binary.
    mkdir -p "$dir"
    cp "$tmp/ravel" "$dir/.ravel.new.$$"
    chmod 755 "$dir/.ravel.new.$$"
    mv -f "$dir/.ravel.new.$$" "$dir/ravel"

    echo "Installed $version to $dir/ravel"
    case ":$PATH:" in
        *":$dir:"*) ;;
        *) echo "Add it to your PATH: export PATH=\"$dir:\$PATH\"" ;;
    esac

    # The agents' instructions come with the binary, so update them together.
    if [ -f "$HOME/.agents/skills/ravel/SKILL.md" ]; then
        "$dir/ravel" setup --refresh
    else
        echo "To use it from Claude Code or Codex, run: ravel setup"
    fi
}

main
