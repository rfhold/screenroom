#!/usr/bin/env bash
set +x
set -euo pipefail
umask 077
unset token
token=${FORGEJO_ACCESS_TOKEN:-}
unset FORGEJO_ACCESS_TOKEN
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
[[ $# -le 1 && ( -z ${1:-} || $1 == --dry-run ) ]] || die 'expected only --dry-run'
need jq shasum cargo git
release_identity
check_package_version
read_commit android
tag=native-v$release_version-$release_build
git -C "$root" verify-tag "$tag"
tag_id=$(git -C "$root" rev-parse "refs/tags/$tag")
[[ $(git -C "$root" rev-parse "refs/tags/$tag^{commit}") == "$commit" ]] || die 'native tag mismatch'
tools="${ANDROID_HOME:?set ANDROID_HOME}/build-tools/${ANDROID_BUILD_TOOLS_VERSION:-36.0.0}"
pin=e486329e1aa2f187321915164ea2c609074ba9682ed2393d6260378ba269fa1d
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
shopt -s nullglob dotglob
names=()
for target in android android-tv; do
    validate_artifact "$target"
    cp "$file" "$work/$artifact"
    [[ $(sha256 "$work/$artifact") == "$digest" ]] || die 'APK changed during validation'
    id=tv.screenroom
    if [[ $target == android-tv ]]; then id+=.tv; fi
    info=$("$tools/aapt" dump badging "$work/$artifact")
    grep -Fq "package: name='$id' versionCode='$release_build' versionName='$release_version'" <<<"$info" ||
        die "unexpected package or version: $target"
    grep -Fxq "native-code: 'arm64-v8a' 'x86_64'" <<<"$info" || die 'unexpected ABIs'
    if grep -q '^application-debuggable' <<<"$info" || "$tools/apksigner" verify "$work/$artifact" >/dev/null 2>&1; then
        die "expected an unsigned release build: $target"
    fi
    names+=("$artifact")
done
if [[ ${1:-} == --dry-run ]]; then
    printf 'Would sign and attach to %s: %s\n' "$tag" "${names[*]}"
    exit
fi

[[ $token =~ ^[A-Za-z0-9_-]+$ ]] || die 'set FORGEJO_ACCESS_TOKEN with repository write access'
need curl
api=https://git.holdenitdown.net/api/v1/repos/rfhold/screenroom
request() {
    printf 'Authorization: token %s\n' "$token" |
        curl --disable --silent --show-error --proto '=https' --connect-timeout 15 --max-time 300 \
            --header @- --output "$work/result" --write-out '%{http_code}' "$@"
}
expect() {
    local status=$1 actual
    shift
    actual=$(request "$@") || die 'transfer failed; inspect Forgejo before retrying'
    [[ $actual == "$status" ]] || die "Forgejo returned HTTP $actual; inspect the release before retrying"
}
check_tag() {
    expect 200 "$api/tags/$tag"
    jq -e --arg sha "$commit" --arg id "$tag_id" '.commit.sha == $sha and .id == $id' "$work/result" >/dev/null ||
        die 'remote tag mismatch'
}
check_tag
code=$(request "$api/releases/tags/$tag")
case $code in
    200) existing=true ;;
    404) existing=false ;;
    *) die "release lookup failed ($code)" ;;
esac

keys=${SCREENROOM_ANDROID_SIGNING_DIR:?supply the protected Android signing directory}
mkdir "$work/signed"
for name in "${names[@]}"; do
    apk="$work/signed/$name"
    "$tools/apksigner" sign --ks "$keys/keystore" --ks-key-alias "$(<"$keys/key-alias")" \
        --ks-pass "file:$keys/store-password" --key-pass "file:$keys/key-password" \
        --alignment-preserved true --v4-signing-enabled false --out "$apk" "$work/$name"
    "$tools/zipalign" -c -P 16 4 "$apk"
    certs=$("$tools/apksigner" verify --print-certs "$apk")
    [[ $(grep -E '^Signer #[0-9]+ certificate SHA-256 digest:' <<<"$certs") == "Signer #1 certificate SHA-256 digest: $pin" ]] ||
        die 'unexpected Android release signer'
done

if ! $existing; then
    payload=$(jq -n --arg tag "$tag" --arg name "Screenroom $release_version (build $release_build)" \
        '{tag_name:$tag,name:$name,draft:true,prerelease:false,
          body:"Android: choose screenroom-android for phones and tablets, or screenroom-android-tv for TVs. Both APKs use the release signing key. Switching from a debug build requires uninstalling it first, which clears local app data."}')
    expect 201 -H 'Content-Type: application/json' --data "$payload" "$api/releases"
fi
rid=$(jq -er --arg tag "$tag" 'select(.tag_name == $tag and .prerelease == false) | .id | numbers' "$work/result")
draft=$(jq -r '.draft' "$work/result")
[[ $rid =~ ^[0-9]+$ && ( $existing:$draft == true:false || $existing:$draft == false:true ) ]] ||
    die 'inspect the existing draft before proceeding'
for name in "${names[@]}"; do
    if [[ $draft == true ]]; then
        expect 201 -F "attachment=@$work/signed/$name" "$api/releases/$rid/assets?name=$name"
        aid=$(jq -er '.id | numbers' "$work/result")
        [[ $aid =~ ^[0-9]+$ ]] || die 'invalid attachment id'
        expect 200 "$api/releases/$rid/assets/$aid"
        jq -e --arg name "$name" --argjson size "$(size "$work/signed/$name")" \
            '.name == $name and .size == $size' "$work/result" >/dev/null
    fi
done
if [[ $draft == true ]]; then
    check_tag
    expect 200 -X PATCH -H 'Content-Type: application/json' --data '{"draft":false}' "$api/releases/$rid"
fi
curl --disable -fsS --max-time 30 "$api/releases/tags/$tag" |
    jq -e --argjson id "$rid" --arg mobile "${names[0]}" --arg tv "${names[1]}" \
        '.id == $id and .draft == false and ([.assets[].name] | contains([$mobile,$tv]))' >/dev/null
for name in "${names[@]}"; do
    url="https://git.holdenitdown.net/rfhold/screenroom/releases/download/$tag/$name"
    curl --disable -fsS --max-time 300 -o "$work/result" "$url"
    [[ $(sha256 "$work/result") == "$(sha256 "$work/signed/$name")" ]] ||
        die "attachment missing or different: $name; no overwrite attempted"
    echo "$url"
done
echo "https://git.holdenitdown.net/rfhold/screenroom/releases/tag/$tag"
