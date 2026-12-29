#!/bin/sh
# Build and publish the version in Cargo.toml from an Apple Silicon Mac.
#
#   sh release.sh
#
# It tests and builds a clean copy of the commit, never the working folder.
# If the tag already exists it uses that commit, so a release that stopped
# halfway can be run again.

set -eu

repo=khangal/ravel
target=aarch64-apple-darwin

fail() {
    echo "release: $1" >&2
    exit 1
}

step() {
    echo "==> $1"
}

main() {
    cd "$(dirname "$0")"
    [ "$(uname -s) $(uname -m)" = "Darwin arm64" ] || fail "this needs an Apple Silicon Mac"
    version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
    [ -n "$version" ] || fail "no version in Cargo.toml"
    tag="v$version"

    command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"
    [ "$(git branch --show-current)" = main ] || fail "switch to main first"
    [ -z "$(git status --porcelain)" ] || fail "commit your changes first"
    gh auth status >/dev/null 2>&1 || fail "sign in with gh auth login first"
    git fetch --quiet origin main --tags
    [ -z "$(git rev-list HEAD..origin/main)" ] || fail "main is behind GitHub, pull first"
    if gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
        fail "$tag is already published, raise the version in Cargo.toml and commit it first"
    fi
    commit=$(git rev-parse --quiet --verify "refs/tags/$tag^{commit}" || git rev-parse HEAD)

    # A new folder every time, with files dated now. Cargo compares file times,
    # and with the commit's own time it would reuse the build of an earlier try.
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT
    trap 'exit 1' HUP INT TERM
    mkdir "$work/src"
    git archive --output "$work/src.tar" "$commit"
    tar -xmf "$work/src.tar" -C "$work/src"
    CARGO_TARGET_DIR="$PWD/target/release-build"
    export CARGO_TARGET_DIR

    step "Testing $tag ($(git rev-parse --short "$commit"))"
    (
        cd "$work/src"
        cargo fmt --check
        cargo clippy --quiet --locked --all-targets -- -D warnings
        cargo test --quiet --locked
    )

    step "Building for $target"
    # Keep this Mac's folder names out of the public binary.
    (
        cd "$work/src"
        RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$work=/build" \
            cargo build --quiet --release --locked --target "$target"
    )
    built="$CARGO_TARGET_DIR/$target/release"
    [ "$("$built/ravel" --version)" = "ravel $version" ] || fail "the binary is not version $version"
    archive="ravel-$target.tar.gz"
    tar -czf "$work/$archive" -C "$built" ravel
    (cd "$work" && shasum -a 256 "$archive" >SHA256SUMS)

    step "Publishing $tag"
    git rev-parse --quiet --verify "refs/tags/$tag" >/dev/null || git tag "$tag" "$commit"
    git push --quiet --atomic origin main "$tag"
    gh release create "$tag" --repo "$repo" --verify-tag --generate-notes \
        "$work/$archive" "$work/SHA256SUMS"
}

main
