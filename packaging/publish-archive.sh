#!/usr/bin/env bash
set +x
set -euo pipefail
unset token
token=${FORGEJO_ACCESS_TOKEN:-}
export -n token
unset FORGEJO_ACCESS_TOKEN
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
usage='usage: just publish-archive [--dry-run] or just publish MOBILE_PLATFORM [--dry-run]'
[[ $# -ge 1 && $# -le 2 ]] || die "$usage"
selected=$1 mode=${2:-}
[[ -z $mode || $mode == --dry-run ]] || die 'only --dry-run is supported'
case "$selected" in
    archive) publish_targets=("${targets[@]}") ;;
    ios|tvos|android|android-tv) publish_targets=("$selected") ;;
    *) die "$usage" ;;
esac
if [[ $mode == --dry-run ]]; then unset token; fi
base=${SCREENROOM_PACKAGE_URL:-$forgejo_package_base/generic/screenroom}
[[ $base =~ ^https://[a-zA-Z0-9.-]+(:[0-9]+)?/api/packages/[a-zA-Z0-9_-]+/generic/[a-zA-Z0-9_-]+$ ]] ||
    die 'set SCREENROOM_PACKAGE_URL to https://HOST/api/packages/OWNER/generic/PACKAGE'
need cargo jq shasum
release_identity
check_package_version
read_commit "${publish_targets[0]}"
destination="$base/v$release_version-$release_build"
files=() manifests=() digests=()
shopt -s nullglob dotglob
if [[ $selected == archive ]]; then
    entries=("$release_dir"/*)
    [[ ${#entries[@]} == "${#targets[@]}" ]] || die 'release directory must contain exactly the eight target directories'
fi
for target in "${publish_targets[@]}"; do
    validate_artifact "$target"
    files+=("$file")
    manifests+=("$validated")
    digests+=("$digest")
done

if [[ $mode == --dry-run ]]; then
    for file in "${files[@]}"; do printf '%s -> %s/%s\n' "$file" "$destination" "${file##*/}"; done
    if [[ $selected == archive ]]; then printf 'release.json -> %s/release.json (last)\n' "$destination"; fi
    exit 0
fi
[[ $token =~ ^[A-Za-z0-9_-]+$ ]] || die 'set FORGEJO_ACCESS_TOKEN to a Forgejo package token'
need curl
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
request() {
    printf 'Authorization: token %s\n' "$token" |
        curl --disable --silent --proto '=https' --connect-timeout 15 --max-time 300 \
            --header @- --write-out '%{http_code}' "$@" 2>/dev/null
}

publish_file() {
    local file=$1 digest=$2 name=${1##*/} url="$destination/${1##*/}" code status=
    code=$(request --output "$work/remote" -- "$url") || die "could not inspect remote $name"
    case "$code" in
        200) ;;
        404)
            [[ $(sha256 "$file") == "$digest" ]] || die "local file changed: $name"
            status=$(request --output /dev/null --upload-file "$file" -- "$url") || status=unknown
            case $status in
                201|409|5[0-9][0-9]|000|unknown) ;;
                *) die "Forgejo upload failed (HTTP $status): $url" ;;
            esac
            code=$(request --output "$work/remote" -- "$url") ||
                die "upload outcome unknown for $name; check storage before retry"
            [[ $code == 200 ]] ||
                die "could not confirm upload for $name (upload $status, read-back HTTP $code); check storage before retry"
            ;;
        *) die "could not inspect remote $name (HTTP $code)" ;;
    esac
    [[ $digest == "$(sha256 "$work/remote")" ]] ||
        die "remote conflict for $name${status:+ (upload $status)}; no overwrite attempted"
    printf '%s\n' "$url"
}

for i in "${!files[@]}"; do publish_file "${files[i]}" "${digests[i]}"; done
if [[ $selected == archive ]]; then
    printf '%s\n' "${manifests[@]}" | jq -s --arg version "$release_version" --argjson build "$release_build" --arg commit "$commit" \
        '{app:"screenroom",$version,$build,$commit,artifacts:.}' >"$work/release.json"
    publish_file "$work/release.json" "$(sha256 "$work/release.json")"
fi
