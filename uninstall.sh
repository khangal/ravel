#!/bin/sh
# Remove ravel, and what ravel setup added to Claude Code and Codex.
# Your tasks and ideas stay where they are.
#
#   curl -fsSL https://raw.githubusercontent.com/khangal/ravel/main/uninstall.sh | sh
#
# RAVEL_INSTALL_DIR says where it was installed (default: ~/.local/bin).

set -eu

fail() {
    echo "ravel uninstall: $1" >&2
    exit 1
}

short() {
    case "$1" in
        "$HOME"/*) echo "~${1#"$HOME"}" ;;
        *) echo "$1" ;;
    esac
}

# Everything runs from a function, so a truncated download does nothing.
main() {
    dir=${RAVEL_INSTALL_DIR:-$HOME/.local/bin}
    program="$dir/ravel"
    if [ ! -f "$program" ]; then
        other=$(command -v ravel || true)
        case "$other" in
            "") fail "there is no ravel in $(short "$dir"). If you installed it elsewhere, set RAVEL_INSTALL_DIR to that folder" ;;
            */.cargo/bin/ravel) fail "Rust installed this ravel, so run: ravel setup --remove && cargo uninstall ravel" ;;
            *) fail "ravel is in $(short "${other%/*}"), so set RAVEL_INSTALL_DIR to that folder" ;;
        esac
    fi
    case "$("$program" --version 2>/dev/null </dev/null || true)" in
        "ravel "*) ;;
        *) fail "$(short "$program") does not answer like ravel, so nothing was removed" ;;
    esac

    # Ask while there is still a program to answer.
    items=$("$program" store 2>/dev/null </dev/null || true)

    # First the agents, because their hooks start this program. Versions before
    # 0.7 had no setup, so they added nothing.
    if "$program" setup --help >/dev/null 2>&1 </dev/null; then
        "$program" setup --remove --yes </dev/null ||
            fail "ravel is still installed, because it could not be taken out of your agents"
        echo
    fi
    rm -f "$program"
    echo "Removed $(short "$program")"

    echo
    if [ -n "$items" ]; then
        echo "Your tasks and ideas are still in $items"
    else
        echo "Your tasks and ideas were not touched."
    fi
    old="${XDG_DATA_HOME:-$HOME/.local/share}/ravel"
    if [ -d "$old" ] && [ "$(short "$old")" != "$items" ]; then
        echo "An older copy is in $(short "$old")"
    fi
    config="${XDG_CONFIG_HOME:-$HOME/.config}/ravel"
    if [ -d "$config" ]; then
        echo "Your linked projects are still in $(short "$config")"
    fi
    echo "If you install ravel again, it finds them. Then run ravel setup once more."
    echo "To delete them for good, delete those folders. In a synced folder, that also"
    echo "deletes them on your other computers."

    left=$(command -v ravel || true)
    [ -z "$left" ] || echo "Another ravel is still installed: $(short "$left")"
}

main
