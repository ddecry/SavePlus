#!/usr/bin/env bash
# Builds the app and makes the packages of one system, in the format that the automatic update accepts.
#
# Usage: scripts/package.sh mac|windows|linux output-folder
#   mac      on a Mac, for Apple silicon and Intel. Makes SavePlus.dmg.
#   windows  on Windows, with Git Bash. Makes SavePlus.zip. On another system, use TARGET=x86_64-pc-windows-gnu with MinGW
#            installed.
#   linux    on Linux, with libssl-dev and pkg-config. Makes SavePlus.tar.gz.
# Mac and Linux also get a zip with the name of the system, which only the automatic update uses. It can't read the other
# formats, and SavePlus.zip is already the Windows one.
# The output folder can't have an earlier package of the same system.
#
# Public packages carry no server address. To connect the app to your own server, give its address in NUVEM_ENDERECO.
# Packages are not signed here; see sign.sh.
set -euo pipefail

system=$1
mkdir -p "$2"
output=$(cd "$2" && pwd)
cd "$(dirname "$0")/.."
name=$(cat assets/name.txt)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
python=$(command -v python3 || command -v python)
case $system in
mac) packages=("$name.dmg" "$name-mac.zip") ;;
windows) packages=("$name.zip") ;;
linux) packages=("$name.tar.gz" "$name-linux.zip") ;;
*)
    echo "unknown system: $system" >&2
    exit 1
    ;;
esac
for package in "${packages[@]}"; do
    if [ -e "$output/$package" ]; then
        echo "$output/$package already exists" >&2
        exit 1
    fi
done
temp=$(mktemp -d)
trap 'rm -rf "${temp:?}"' EXIT
export NUVEM_ENDERECO=${NUVEM_ENDERECO:-}
# Rust's error messages keep the path of the code. Without this, they would carry the folder name of whoever built it.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/build"

build() {
    cargo build --locked --release --bin saves-app --target "$1" >&2
    local program
    program="${CARGO_TARGET_DIR:-target}/$1/release/saves-app$2"
    if [ -z "$NUVEM_ENDERECO" ] && grep -aq 'workers\.dev' "$program"; then
        echo "the program carries a server address, and a public package can't have one" >&2
        exit 1
    fi
    echo "$program"
}

# A zip with the right permissions, made on any system.
make_zip() {
    "$python" - "$1" "$2" <<'P'
import pathlib, sys, zipfile
root, output = pathlib.Path(sys.argv[1]), sys.argv[2]
with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for file in sorted(p for p in root.rglob("*") if p.is_file()):
        entry = zipfile.ZipInfo.from_file(file, file.relative_to(root).as_posix())
        entry.compress_type = zipfile.ZIP_DEFLATED
        program = file.suffix in ("", ".exe")
        entry.create_system, entry.external_attr = 3, (0o100755 if program else 0o100644) << 16
        z.writestr(entry, file.read_bytes())
P
}

case $system in
mac)
    export MACOSX_DEPLOYMENT_TARGET=11.0
    app="$temp/dmg/$name.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    arm=$(build aarch64-apple-darwin "")
    intel=$(build x86_64-apple-darwin "")
    lipo -create "$arm" "$intel" -output "$app/Contents/MacOS/saves-app"
    cp assets/icons/icon.icns "$app/Contents/Resources/"
    "$python" scripts/collect_licenses.py "$app/Contents/Resources/licenses"
    # On the Mac, the version number only takes digits and dots.
    sed "s/APP_VERSION/${version%%-*}/g; s/APP_NAME/$name/g" scripts/Info.plist >"$app/Contents/Info.plist"
    xattr -cr "$app"
    codesign --force --deep --sign - "$app"
    codesign --verify --deep --strict "$app"
    ditto -c -k --norsrc --noextattr --keepParent "$app" "$output/$name-mac.zip"
    ln -s /Applications "$temp/dmg/Applications"
    hdiutil create -quiet -volname "$name" -srcfolder "$temp/dmg" -ov -format UDZO "$output/$name.dmg"
    ;;
windows | linux)
    if [ "$system" = windows ]; then
        target=${TARGET:-x86_64-pc-windows-msvc} extension=.exe
    else
        target=${TARGET:-x86_64-unknown-linux-gnu} extension=
    fi
    program=$(build "$target" "$extension")
    mkdir -p "$temp/$name"
    cp "$program" "$temp/$name/$name$extension"
    "$python" scripts/collect_licenses.py "$temp/$name/licenses"
    if [ "$system" = windows ]; then
        make_zip "$temp" "$output/$name.zip"
    else
        cp assets/icons/icon.png "$temp/$name/$name.png"
        chmod -R u=rwX,go=rX "$temp/$name"
        tar --owner=0 --group=0 -czf "$output/$name.tar.gz" -C "$temp" "$name"
        make_zip "$temp" "$output/$name-linux.zip"
    fi
    ;;
esac
(cd "$output" && ls -lh "${packages[@]}")
