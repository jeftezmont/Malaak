#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
app_file=${MALAAK_APP_FILE:-"$HOME/.config/malaak/telegram-app"}
if [ -f "$app_file" ]; then
    export MALAAK_APP_FILE="$app_file"
fi
sh scripts/setup-native.sh

prefix=${PREFIX:-"$HOME/.local"}
version=tdlib-1.8.61
if [ "$(uname -s)" = Darwin ]; then
    # Keep the local development identity across updates. Never pick a new
    # certificate on a fresh machine or use a distribution key implicitly.
    exe="$prefix/bin/malaak"
    if [ -z "${MALAAK_SIGN_IDENTITY:-}" ] && [ -f "$exe" ] &&
            codesign --verify -R='identifier "dev.isnom.malaak" and anchor apple generic' "$exe" 2>/dev/null; then
        MALAAK_SIGN_IDENTITY=$(codesign -dv --verbose=2 "$exe" 2>&1 |
            sed -n 's/^Authority=\(Apple Development: .*\)$/\1/p')
        if [ -z "$MALAAK_SIGN_IDENTITY" ]; then
            echo "Para actualizar esta instalación firmada, indica MALAAK_SIGN_IDENTITY." >&2
            exit 1
        fi
    fi
    if [ -n "${MALAAK_SIGN_IDENTITY:-}" ]; then
        export MALAAK_SIGN_IDENTITY
        exec sh scripts/install-signed-macos.sh "$prefix" "$version"
    fi
fi

lib="$prefix/lib/malaak/$version"
mkdir -p "$lib"

# Link against the installed copy so moving the checkout or cleaning Cargo's
# build directory doesn't break the command.
for source in vendor/"$version"/lib/libtdjson.*; do
    if ! cmp -s "$source" "$lib/${source##*/}"; then
        install -m 755 "$source" "$lib/"
    fi
done

TDLIB_LIB_DIR="$lib" cargo install --locked --path . --root "$prefix"
