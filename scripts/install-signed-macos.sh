#!/bin/sh
# Called by install.sh. PREFIX can also be an empty staging directory for a
# Homebrew cask: the signed files must be relocatable without a second link.
set -eu
prefix=$1
tdlib="$(pwd -P)/vendor/$2/lib"
openssl="${OPENSSL_DIR:-$(brew --prefix openssl@3)}/lib"
identity=${MALAAK_SIGN_IDENTITY:?}
if [ "$identity" = "-" ]; then
    echo "Se requiere una identidad de firma de Apple." >&2
    exit 1
fi
sign() {
    case "$identity" in
        "Apple Development"*) timestamp=--timestamp=none ;;
        *) timestamp=--timestamp ;;
    esac
    codesign --force --options runtime "$timestamp" --sign "$identity" "$@"
}

TDLIB_LIB_DIR="$tdlib" cargo build --locked --release
target=${CARGO_TARGET_DIR:-target}
stage=$(mktemp -d "$target/.signed.XXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' INT TERM HUP
mkdir -p "$stage/bin" "$stage/lib/malaak"
exe="$stage/bin/malaak"
lib="$stage/lib/malaak"
install -m 755 "$target/release/malaak" "$exe"
install -m 755 "$tdlib"/libtdjson.*.dylib "$openssl/libssl.3.dylib" \
    "$openssl/libcrypto.3.dylib" "$lib/"

# Hardened runtime requires the loaded libraries to share the signing team.
# Rewrite only staged copies; never modify Homebrew's or the project's files.
install_name_tool -rpath "$tdlib" '@executable_path/../lib/malaak' "$exe"
for file in "$lib"/*.dylib; do
    name=${file##*/}
    set -- -id "@rpath/$name"
    for dep in libssl.3.dylib libcrypto.3.dylib; do
        if [ "$dep" = "$name" ]; then continue; fi
        old=$(otool -L "$file" | awk -v dep="/$dep" 'index($1, dep) {print $1; exit}')
        if [ -n "$old" ]; then
            set -- "$@" -change "$old" "@loader_path/$dep"
        fi
    done
    install_name_tool "$@" "$file"
    sign "$file"
    codesign --verify --strict "$file"
done
sign --identifier dev.isnom.malaak "$exe"
codesign --verify --strict "$exe"
"$exe" --help >/dev/null

mkdir -p "$prefix/bin" "$prefix/lib/malaak"
install -m 755 "$lib"/*.dylib "$prefix/lib/malaak/"
install -m 755 "$exe" "$prefix/bin/malaak"
