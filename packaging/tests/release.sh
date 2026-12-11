#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/../common.sh"
need just jq shasum
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work"/{bin,remote,packaging,target/packages/v1.2.3-4}
cp "$root/packaging/"{common,publish-archive}.sh "$work/packaging/"
cp "$root/justfile" "$work/"
printf 'version=1.2.3\nbuild=4\n' >"$work/packaging/release.env"
release="$work/target/packages/v1.2.3-4"
export PATH="$work/bin:$PATH" RECORD="$work/requests" REMOTE="$work/remote"
export SCREENROOM_PACKAGE_URL=https://packages.invalid/api/packages/test/generic/screenroom
unset FORGEJO_ACCESS_TOKEN

cat >"$work/bin/cargo" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
[[ ! ${FORGEJO_ACCESS_TOKEN+x} && $* == "metadata --manifest-path "*"/apps/linux/Cargo.toml --format-version 1 --frozen --no-deps" ]]
printf '{"packages":[{"name":"screenroom-linux","version":"1.2.3"}]}\n'
EOF
cat >"$work/bin/curl" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
[[ ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} && $* != *fixture-token* ]]
[[ $1 == --disable && " $* " != *' --location '* && " $* " != *' -L '* ]]
IFS= read -r header
[[ $header == 'Authorization: token fixture-token' ]]
output= upload=
while [[ $# -gt 1 ]]; do
    case "$1" in
        --output) output=$2; shift ;;
        --upload-file) upload=$2; shift ;;
    esac
    shift
done
[[ $1 == "$SCREENROOM_PACKAGE_URL/v1.2.3-4/"* ]]
name=${1##*/}
if [[ -n $upload ]]; then
    printf 'PUT %s\n' "$name" >>"$RECORD"
    [[ ! -e $REMOTE/$name ]] || exit 1
    if [[ $name == "${FAIL_BEFORE:-}" ]]; then exit 28; fi
    cp "$upload" "$REMOTE/$name"
    if [[ $name == "${FAIL_AFTER:-}" ]]; then exit 28; fi
    printf 201
elif [[ -f $REMOTE/$name ]]; then
    cp "$REMOTE/$name" "$output"
    printf 200
else
    if [[ $name == "${CHANGE_BEFORE:-}" ]]; then
        printf 'changed after validation\n' >>"$CHANGE_FILE"
    fi
    : >"$output"
    printf 404
fi
EOF
chmod +x "$work/bin/"*

publish() { (cd -- "$work" && just publish-archive "$@"); }
mobile() { (cd -- "$work" && just publish android "$@"); }
expect_failure() {
    if "$@" >"$work/error" 2>&1; then die "unexpected success: $*"; fi
}

commit=abcdabcdabcdabcdabcdabcdabcdabcdabcdabcd
for target in "${targets[@]}"; do
    artifact_metadata "$target" 1.2.3 4
    dir="$release/$target"
    mkdir "$dir"
    printf 'fixture for %s\n' "$target" >"$dir/$artifact"
    jq -n --arg target "$target" --arg architecture "$architecture" --arg signature "$signature" \
        --arg file "$artifact" --arg commit "$commit" --argjson size "$(size "$dir/$artifact")" \
        --arg sha256 "$(sha256 "$dir/$artifact")" \
        '{app:"screenroom",$target,$architecture,version:"1.2.3",build:4,$commit,$signature,$file,$size,$sha256}' \
        >"$dir/manifest.json"
done

plan=$(publish --dry-run)
[[ $plan == *'release.json (last)' && ! -e $RECORD ]]
mv "$release" "$work/linked-release"
ln -s "$work/linked-release" "$release"
expect_failure publish --dry-run
grep -q 'not a symlink' "$work/error"
rm "$release"
mv "$work/linked-release" "$release"
expect_failure publish
grep -q FORGEJO_ACCESS_TOKEN "$work/error"
artifact_metadata android 1.2.3 4
printf 'changed\n' >>"$release/android/$artifact"
expect_failure publish --dry-run
grep -q 'checksum mismatch for android' "$work/error"
printf 'fixture for android\n' >"$release/android/$artifact"
mv "$release/tvos" "$work/tvos"
expect_failure publish --dry-run
plan=$(unset SCREENROOM_PACKAGE_URL; mobile --dry-run)
[[ $plan == *'https://git.holdenitdown.net/api/packages/rfhold/generic/screenroom/v1.2.3-4/screenroom-android-1.2.3-4.apk' ]]
[[ $plan != *release.json* && ! -e $RECORD ]]
expect_failure bash "$work/packaging/publish-archive.sh" tvos --dry-run
expect_failure publish --dry-run extra
expect_failure bash "$work/packaging/publish-archive.sh" ''
expect_failure bash "$work/packaging/publish-archive.sh" ../release
mv "$work/tvos" "$release/tvos"

export FORGEJO_ACCESS_TOKEN=fixture-token
export CHANGE_BEFORE=$artifact CHANGE_FILE="$release/android/$artifact"
expect_failure publish
grep -q 'local file changed' "$work/error"
[[ ! -e $REMOTE/$artifact && ! -e $REMOTE/release.json ]]
unset CHANGE_BEFORE CHANGE_FILE
printf 'fixture for android\n' >"$release/android/$artifact"
rm "$RECORD"
rm -f "$REMOTE"/*
mobile >"$work/one"
[[ $(cat "$RECORD") == 'PUT screenroom-android-1.2.3-4.apk' && ! -e $REMOTE/release.json ]]
artifact_metadata android-tv 1.2.3 4
export FAIL_BEFORE=$artifact
expect_failure publish
[[ ! -e $REMOTE/release.json ]]
unset FAIL_BEFORE
export FAIL_AFTER=$artifact
publish >"$work/published"
unset FAIL_AFTER
[[ $(tail -n 1 "$RECORD") == 'PUT release.json' ]]
[[ $(wc -l <"$RECORD" | tr -d '[:space:]') == 10 ]]
jq -e '.app == "screenroom" and .version == "1.2.3" and .build == 4 and
    .commit == "abcdabcdabcdabcdabcdabcdabcdabcdabcdabcd" and (.artifacts | length == 8)' \
    "$REMOTE/release.json" >/dev/null
cp "$RECORD" "$work/last-record"
publish >/dev/null
cmp "$RECORD" "$work/last-record"
printf 'remote conflict\n' >"$REMOTE/$artifact"
expect_failure publish
grep -q 'remote conflict' "$work/error"
cmp "$RECORD" "$work/last-record"
! grep -q fixture-token "$work/error"
expect_failure bash "$root/packaging/package.sh" unknown
expect_failure bash "$root/packaging/package.sh" macos 1.2.3 0
expect_failure bash "$root/packaging/build.sh" build unknown
printf 'release tests passed\n'
