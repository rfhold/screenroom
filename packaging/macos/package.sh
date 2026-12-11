#!/usr/bin/env bash
set +x
set -euo pipefail
umask 022
unset token
token=${FORGEJO_ACCESS_TOKEN:-}
export -n token
unset FORGEJO_ACCESS_TOKEN
source "$(dirname -- "${BASH_SOURCE[0]}")/../common.sh"

die() { printf 'package macos: %s\n' "$*" >&2; exit 1; }

mode=${1:-}
case $#:$mode in
    0:) unset token ;;
    1:--upload)
        [[ ${SCREENROOM_PACKAGE_LOCAL:-0} != 1 ]] || die 'cannot upload local packages'
        forgejo_token
        need curl ;;
    *) die 'usage: just package macos | just publish macos' ;;
esac

[[ $(uname -s) == Darwin ]] || die 'the app must be built natively on macOS'
cd -- "$root"
need git cargo jq shasum
if [[ $mode != --upload ]]; then
    package_release macos
    exit
fi

release_identity
check_package_version
[[ -f $release_dir/macos/manifest.json ]] || die 'build the macOS package first with just package macos'
shopt -s nullglob dotglob
read_commit macos
validate_artifact macos
[[ $(sha256 "$file") == "$digest" ]] || die "local file changed: $file"
upload_package "$file" "$forgejo_package_base/generic/screenroom/v$release_version-$release_build/$artifact"
