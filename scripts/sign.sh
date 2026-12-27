#!/usr/bin/env bash
# Signs the packages of a version, so the app accepts them as an update.
#
# Only the author uses this, on their own machine, with minisign (jedisct1.github.io/minisign). The public key is in
# assets/update-key.pub. The private key and its password never leave that machine or go to GitHub, and need a safe copy:
# without them, people who already have the app stop receiving new versions.
#
# Usage, typing the password in the terminal if the key has one:
#   scripts/sign.sh 1.0.1 folder-with-the-zips                   signs the packages found in the folder
#   scripts/sign.sh --new-password 1.0.1 folder-with-the-zips    first sets or changes the password of the key
# The signatures go to signatures/<version>/ in this repository, where the app looks for them. Commit and push them to
# main before publishing the release.
set -euo pipefail

new_password=
[ "${1:-}" != --new-password ] || { new_password=yes && shift; }
version=$1
folder=$(cd "$2" && pwd)
cd "$(dirname "$0")/.."
name=$(cat assets/name.txt)
public_key=assets/update-key.pub
private_key=${SIGNING_KEY:-$HOME/.minisign/saveplus.key}
[ -f "$private_key" ] || { echo "no key found at $private_key" >&2; exit 1; }
if [ "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" != "$version" ]; then
    echo "the version in Cargo.toml is not $version" >&2
    exit 1
fi
# The single zip per system, used both for manual downloads and automatic updates.
systems=()
for item in "windows=$name-Windows.zip" "mac=$name-macOS.zip" "linux=$name-Linux.zip"; do
    system=${item%%=*} package="$folder/${item#*=}"
    [ ! -f "$package" ] || systems+=("$system=$package")
done
[ ${#systems[@]} -gt 0 ] || { echo "no packages in $folder" >&2; exit 1; }

# The password goes through minisign's input and never shows up in the list of running programs. Its messages only matter
# when something fails.
quiet() {
    local output
    output=$("$@" 2>&1) || { echo "$output" >&2; return 1; }
}
ask() {
    printf '%s' "$1" >/dev/tty
    IFS= read -rs REPLY </dev/tty
    echo >/dev/tty
}
if [ -n "$new_password" ]; then
    echo "Choose a long password and keep it in a password manager. It is not shown while you type."
    ask "New password: "
    password=$REPLY
    ask "Type it again: "
    [ "$password" = "$REPLY" ] || { echo "They don't match. Nothing changed." >&2; exit 1; }
    [ ${#password} -ge 12 ] || { echo "Use at least 12 characters. Nothing changed." >&2; exit 1; }
    printf '%s\n%s\n' "$password" "$password" | quiet minisign -C -s "$private_key"
    chmod 600 "$private_key"
    # Without the password, the key must no longer sign.
    if minisign -S -s "$private_key" -x /dev/null -m assets/name.txt </dev/null >/dev/null 2>&1; then
        echo "the key still has no password" >&2
        exit 1
    fi
elif minisign -S -s "$private_key" -x /dev/null -m assets/name.txt </dev/null >/dev/null 2>&1; then
    # This key has no password.
    password=
else
    ask "Password: "
    password=$REPLY
fi

signatures="signatures/$version"
mkdir -p "$signatures"
for item in "${systems[@]}"; do
    system=${item%%=*} package=${item#*=}
    signature="$signatures/$(basename "$package").minisig"
    # The app only accepts this comment, with the right version and system.
    printf '%s\n' "$password" | quiet minisign -S -s "$private_key" -x "$signature" -t "$name $version $system" -m "$package"
    minisign -V -q -p "$public_key" -x "$signature" -m "$package"
    echo "Signed: $(basename "$package")"
done
