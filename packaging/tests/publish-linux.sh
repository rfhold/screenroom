#!/usr/bin/env bash
set -euo pipefail
source "$(dirname -- "${BASH_SOURCE[0]}")/../common.sh"

unset FORGEJO_ACCESS_TOKEN SCREENROOM_PACKAGE_LOCAL
need just jq shasum
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work"/{bin,packaging/macos,target/packages/v0.1.0-6}
cp "$root/packaging/"{common,package,publish-linux,publish-archive}.sh "$work/packaging/"
cp "$root/packaging/macos/package.sh" "$work/packaging/macos/"
cp "$root/justfile" "$work/"
printf 'version=0.1.0\nbuild=6\n' >"$work/packaging/release.env"
export PATH="$work/bin:$PATH"
export CURL_LOG="$work/curl.log" MOCK_TOKEN=MockForgejoToken123
export SCREENROOM_PACKAGE_URL=https://packages.invalid/api/packages/test/generic/screenroom
out="$work/target/packages/v0.1.0-6"
amd="$out/linux-deb-amd64/screenroom_0.1.0-6_amd64.deb"
arm="$out/linux-deb-arm64/screenroom_0.1.0-6_arm64.deb"
arch="$out/linux-arch-amd64/screenroom-0.1.0-6-x86_64.pkg.tar.zst"
mac="$out/macos/screenroom-macos-0.1.0-6.zip"
deb_url=https://git.holdenitdown.net/api/packages/rfhold/debian/pool/trixie/main/upload
arch_url=https://git.holdenitdown.net/api/packages/rfhold/arch/screenroom
mac_url=https://git.holdenitdown.net/api/packages/rfhold/generic/screenroom/v0.1.0-6/${mac##*/}
export FIXTURE_COMMIT=abcdabcdabcdabcdabcdabcdabcdabcdabcdabcd
export REAL_DIRNAME
REAL_DIRNAME=$(command -v dirname)

cat >"$work/bin/dirname" <<'EOF'
#!/usr/bin/env bash
set -eu
[[ ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} ]]
exec "$REAL_DIRNAME" "$@"
EOF

cat >"$work/bin/cargo" <<'EOF'
#!/usr/bin/env bash
set -eu
[[ $* == "metadata --manifest-path "*"/apps/linux/Cargo.toml --format-version 1 --frozen --no-deps" ]]
[[ ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} ]]
printf '{"packages":[{"name":"screenroom-linux","version":"%s"}]}\n' "${MOCK_VERSION:-0.1.0}"
EOF

cat >"$work/bin/dpkg-deb" <<'EOF'
#!/usr/bin/env bash
set -eu
[[ $1 == --field && $# == 3 && ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} ]]
sed -n "s/^$3: //p" "$2"
EOF

cat >"$work/bin/bsdtar" <<'EOF'
#!/usr/bin/env bash
set -eu
[[ $1 == -xOf && $3 == .PKGINFO && $# == 3 && ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} ]]
cat -- "$2"
EOF

cat >"$work/bin/curl" <<'EOF'
#!/usr/bin/env bash
set -eu
printf 'attempt\n' >>"$CURL_LOG"
[[ ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} && $* != *"$MOCK_TOKEN"* ]]
[[ $# == 22 && $1 == --disable && $2 == --silent && $3 == --proto && $4 == '=https' ]]
[[ $5 == --http1.1 && $6 == --connect-timeout && $7 == 15 && $8 == --max-time && $9 == 300 ]]
[[ ${10} == --header && ${11} == @- && ${12} == --header && ${13} == Expect: &&
    ${14} == --header && ${15} == 'Content-Type: application/octet-stream' ]]
[[ ${16} == --upload-file && ${18} == --output && ${19} == /dev/null &&
    ${20} == --write-out && ${21} == '%{http_code}' ]]
IFS= read -r header
[[ $header == "Authorization: token $MOCK_TOKEN" ]]
printf 'PUT %s -> %s\n' "${17}" "${22}" >>"$CURL_LOG"
cat -- "${17}" >>"$CURL_LOG"
if [[ $(grep -c '^attempt$' "$CURL_LOG") == "${MOCK_FAIL_AT:-0}" ]]; then
    if [[ ${MOCK_STATUS:-} == transport ]]; then
        printf 'transport failure: %s\n' "$header" >&2
        exit 28
    fi
    printf '%s' "$MOCK_STATUS"
else
    printf '201'
fi
EOF

cat >"$work/bin/uname" <<'EOF'
#!/usr/bin/env bash
[[ $* == '-s' ]] && printf 'Darwin\n'
EOF
cat >"$work/bin/git" <<'EOF'
#!/usr/bin/env bash
set -eu
[[ ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} ]]
case "$*" in
    'status --porcelain --untracked-files=normal') printf '%s' "${MOCK_DIRTY:-}" ;;
    'rev-parse HEAD') printf '%s\n' "$FIXTURE_COMMIT" ;;
    *) exit 1 ;;
esac
EOF
cat >"$work/packaging/apple.sh" <<'EOF'
#!/usr/bin/env bash
set -eu
[[ $# == 6 && $1 == macos && $2 == package && $3 == 0.1.0 && $4 == 6 ]]
[[ ! ${FORGEJO_ACCESS_TOKEN+x} && ! ${token+x} ]]
printf 'macOS build fixture\n' >"$5/$6"
EOF
chmod +x "$work/bin/"*

manifest() {
    local target=$1 commit=${2:-$FIXTURE_COMMIT} file
    artifact_metadata "$target" 0.1.0 6
    file="$out/$target/$artifact"
    jq -n --arg target "$target" --arg architecture "$architecture" --arg signature "$signature" \
        --arg file "$artifact" --arg commit "$commit" --argjson size "$(size "$file")" \
        --arg sha256 "$(sha256 "$file")" \
        '{app:"screenroom",$target,$architecture,version:"0.1.0",build:6,$commit,$signature,$file,$size,$sha256}' \
        >"$out/$target/manifest.json"
}

fixtures() {
    mkdir -p "$out"/{linux-deb-amd64,linux-deb-arm64,linux-arch-amd64}
    printf 'Package: screenroom\nVersion: 0.1.0-6\nArchitecture: amd64\n' >"$amd"
    printf 'Package: screenroom\nVersion: 0.1.0-6\nArchitecture: arm64\n' >"$arm"
    printf 'pkgname = screenroom\npkgver = 0.1.0-6\narch = x86_64\n' >"$arch"
    for target in "${linux_targets[@]}"; do manifest "$target"; done
    : >"$CURL_LOG"
}

run_just() { (cd -- "$work" && just "$@"); }
run_with_export() {
    (cd -- "$work" && env "FORGEJO_ACCESS_TOKEN=$MOCK_TOKEN" "token=$MOCK_TOKEN" SHELLOPTS=allexport just "$@")
}

expect_failure() {
    local reason=$1
    shift
    if result=$(FORGEJO_ACCESS_TOKEN="$MOCK_TOKEN" token="$MOCK_TOKEN" run_just "$@" 2>&1); then
        die "expected failure: $reason"
    fi
    [[ $result == *"$reason"* ]] || die "wrong failure, expected $reason: $result"
    [[ $result != *"$MOCK_TOKEN"* ]] || die 'token appeared in a failure message'
}

expect_no_upload() {
    expect_failure "$@"
    [[ ! -s $CURL_LOG ]] || die 'upload attempted before preflight passed'
}

fixtures
plan=$(run_just publish linux --dry-run)
[[ $plan == "$(printf 'Would upload %s -> %s\n' "$amd" "$deb_url" "$arm" "$deb_url" "$arch" "$arch_url")" ]]
[[ ! -s $CURL_LOG ]]
result=$(run_with_export publish linux)
[[ $result == "$(printf 'Uploaded %s -> %s\n' "$amd" "$deb_url" "$arm" "$deb_url" "$arch" "$arch_url")" ]]
{
    for pair in "$amd $deb_url" "$arm $deb_url" "$arch $arch_url"; do
        printf 'attempt\nPUT %s -> %s\n' "${pair% *}" "${pair##* }"
        cat "${pair% *}"
    done
} | diff - "$CURL_LOG"

fixtures
MOCK_VERSION=0.1.1 expect_no_upload 'does not match the Linux crate version' publish linux
expect_no_upload 'usage: just publish' publish linux --upload
expect_no_upload 'usage: just publish' publish macos --dry-run
expect_no_upload 'usage: just package' package linux-deb-amd64
expect_no_upload 'recipe `0.1.0`' package debian 0.1.0 6
expect_no_upload 'recipe `extra`' publish linux --dry-run extra
expect_no_upload 'recipe `extra`' publish-archive --dry-run extra
expect_no_upload 'recipe `publish-target`' publish-target
rm -- "$arch"
expect_no_upload 'expected just the package and manifest for linux-arch-amd64' publish linux

fixtures
printf 'changed\n' >>"$arm"
expect_no_upload 'checksum mismatch for linux-deb-arm64' publish linux
fixtures
manifest linux-arch-amd64 0000000000000000000000000000000000000000
expect_no_upload 'expected commit' publish linux
fixtures
manifest linux-deb-amd64 local
expect_no_upload 'clean Git commit' publish linux
fixtures
printf 'extra\n' >"${amd%/*}/.unexpected"
expect_no_upload 'expected just the package and manifest' publish linux
rm -- "${amd%/*}/.unexpected"

fixtures
printf 'Package: another-app\nVersion: 0.1.0-6\nArchitecture: arm64\n' >"$arm"
manifest linux-deb-arm64
expect_no_upload 'expected Package=screenroom' publish linux
printf 'Package: screenroom\nVersion: 0.1.0-6\nArchitecture: amd64\n' >"$arm"
manifest linux-deb-arm64
expect_no_upload 'Architecture=arm64' publish linux
fixtures
printf 'Package: screenroom\nVersion: 0.1.0-7\nArchitecture: amd64\n' >"$amd"
manifest linux-deb-amd64
expect_no_upload 'Version=0.1.0-6' publish linux
fixtures
printf 'pkgname = another-app\n' >>"$arch"
manifest linux-arch-amd64
expect_no_upload 'expected pkgname=screenroom, pkgver=0.1.0-6, arch=x86_64' publish linux

for status in 409 302 500 transport; do
    case "$status" in
        409) reason='already exists; no overwrite' ;;
        302) reason='Forgejo upload failed (HTTP 302)' ;;
        500) reason='the file may already exist; check Forgejo before retrying' ;;
        transport) reason='upload outcome unknown' ;;
    esac
    fixtures
    MOCK_FAIL_AT=2 MOCK_STATUS=$status expect_failure "$reason" publish linux
    [[ $result == *"Uploaded $amd -> $deb_url"* && $result != *"Uploaded $arm"* ]]
    [[ $(grep -c '^attempt$' "$CURL_LOG") == 2 ]]
done

: >"$CURL_LOG"
SCREENROOM_PACKAGE_LOCAL=1 expect_no_upload 'cannot upload local packages' publish macos
expect_no_upload 'build the macOS package first with just package macos' publish macos
[[ ! -e $mac ]]
local_out=$(SCREENROOM_PACKAGE_LOCAL=1 MOCK_DIRTY=' M a-file' run_just package macos)
[[ $local_out == "$work/target/packages/local/v0.1.0-6/macos" && ! -s $CURL_LOG ]]
jq -e '.commit == "local" and .signature == "ad-hoc"' "$local_out/manifest.json" >/dev/null
[[ $(run_just package macos) == "${mac%/*}" ]]
result=$(run_with_export publish macos)
[[ $result == "Uploaded $mac -> $mac_url" ]]
[[ $(grep -c '^attempt$' "$CURL_LOG") == 1 ]]
: >"$CURL_LOG"
build_fixture=$(cat "$mac")
expect_failure 'package already exists' package macos
result=$(FORGEJO_ACCESS_TOKEN="$MOCK_TOKEN" run_just publish macos)
[[ $result == "Uploaded $mac -> $mac_url" && $(cat "$mac") == "$build_fixture" ]]
[[ $(grep -c '^attempt$' "$CURL_LOG") == 1 ]]
: >"$CURL_LOG"
printf 'changed\n' >>"$mac"
expect_no_upload 'checksum mismatch for macos' publish macos

printf 'native publish mock tests passed\n'
