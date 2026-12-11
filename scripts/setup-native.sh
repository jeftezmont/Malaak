#!/bin/sh
# Install only inside this checkout. Each native archive is pinned to its release.
set -eu
cd "$(dirname "$0")/.."
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) ot=darwin-arm64; td=macos-aarch64
    ot_sha=aabc662a451a102f143e726516de762c59f76625b5ca0bff530b31e30c49c5d9
    td_sha=6600d1fbc6ebf7a3df669b9ae84d48265a28f3c7456a2b64cfd0327aceb88620 ;;
  Darwin/x86_64) ot=darwin-x64; td=macos-x86_64
    ot_sha=27364fa2d8a8157d03e5e39ecf5878ccf4deb07769822431f9c2ed5178cd9e63
    td_sha=2e96b32a8b92d86629b1f116f1e40fd2eed9e7373584cfd947304b90a07013a6 ;;
  Linux/x86_64) ot=linux-x64; td=linux-x86_64
    ot_sha=1b0b60821192abe843acba8559d453c62ddfbdf11680c2cbdf6d34290039fb19
    td_sha=997069633f54306ada33776d2c4a530017d2e7325a22e0f12701d52438c37383 ;;
  Linux/aarch64) ot=linux-arm64; td=linux-aarch64
    ot_sha=67849b3d9486bc63e0c9713cf1df270b9f4f907c11dffe5541dc4ccd0f94811b
    td_sha=1c9ef54dd34ca5a4053e22853aad763eda80b4188e5a2b22beaa1fa715efbc0a ;;
  *) echo 'Esta versión requiere macOS o Linux con glibc (x64/arm64).' >&2; exit 1 ;;
esac

mkdir -p vendor
stage=$(mktemp -d vendor/.setup.XXXXXX)
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' INT TERM HUP

fetch() {
    name=$1 url=$2 digest=$3
    target=vendor/$name
    if [ -f "$target/.archive-sha256" ] && [ "$(cat "$target/.archive-sha256")" = "$digest" ]; then
        return
    fi
    if [ -e "$target" ]; then
        echo "Revisa $target: existe y no corresponde a este archivo o plataforma." >&2
        exit 1
    fi
    echo "Preparando ${name}…"
    curl --fail --silent --show-error --location --retry 2 "$url" -o "$stage/archive.zip"
    if command -v sha256sum >/dev/null; then
        printf '%s  %s\n' "$digest" "$stage/archive.zip" | sha256sum -c -
    else
        printf '%s  %s\n' "$digest" "$stage/archive.zip" | shasum -a 256 -c -
    fi
    mkdir "$stage/unpack"
    if [ "$name" = tdlib-1.8.61 ]; then
        unzip -q "$stage/archive.zip" 'tdlib/lib/*' -x '*.a' -d "$stage/unpack"
        mv "$stage/unpack/tdlib" "$stage/$name"
        rmdir "$stage/unpack"
    else
        unzip -q "$stage/archive.zip" -d "$stage/unpack"
        mv "$stage/unpack" "$stage/$name"
    fi
    printf '%s\n' "$digest" > "$stage/$name/.archive-sha256"
    # rename(2) publishes only a complete directory, even for concurrent setups.
    python3 - "$stage/$name" "$target" "$digest" <<'PY'
import os, sys
from pathlib import Path
src, dst, digest = sys.argv[1:]
try:
    os.rename(src, dst)
except OSError:
    if (Path(dst) / ".archive-sha256").read_text().strip() != digest:
        raise
PY
}
fetch opentui-0.9.17 "https://github.com/anomalyco/opentui/releases/download/v0.9.17/opentui-native-v0.9.17-$ot.zip" "$ot_sha"
fetch tdlib-1.8.61 "https://github.com/FedericoBruzzone/tdlib-rs/releases/download/v1.4.0/tdlib-1.8.61-$td.zip" "$td_sha"
