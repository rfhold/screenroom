#!/usr/bin/env bash

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
linux_targets=(linux-deb-amd64 linux-deb-arm64 linux-arch-amd64)
targets=("${linux_targets[@]}" macos ios tvos android-tv android)
forgejo_package_base=https://git.holdenitdown.net/api/packages/rfhold

die() { printf '%s: %s\n' "${0##*/}" "$*" >&2; exit 1; }

need() {
    local tool
    for tool; do command -v "$tool" >/dev/null || die "required tool not found: $tool"; done
}

release_inputs() {
    [[ $1 =~ ^(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]?)\.(0|[1-9][0-9]?)$ ]] ||
        die 'use a numeric MAJOR.MINOR.PATCH version (minor and patch at most 99)'
    [[ $2 =~ ^[1-9][0-9]{0,3}$ ]] || die 'use a build number from 1 through 9999'
}

release_identity() {
    local version= build=
    source "$root/packaging/release.env"
    release_inputs "${version:-}" "${build:-}"
    release_version=$version release_build=$build
    release_dir="$root/target/packages/v$release_version-$release_build"
}

package_version() {
    cargo metadata --manifest-path "$root/apps/linux/Cargo.toml" --format-version 1 --frozen --no-deps |
        jq -er '[.packages[] | select(.name == "screenroom-linux") | .version]
            | select(length == 1) | .[0]'
}

check_package_version() {
    local cargo_version
    cargo_version=$(package_version) || die 'could not determine the Screenroom Linux crate version'
    [[ $cargo_version == "$release_version" ]] ||
        die "release version $release_version does not match the Linux crate version $cargo_version"
}

artifact_metadata() {
    local version=$2 build=$3
    signature=unsigned
    case "$1" in
        linux-deb-amd64) architecture=amd64; artifact="screenroom_${version}-${build}_amd64.deb" ;;
        linux-deb-arm64) architecture=arm64; artifact="screenroom_${version}-${build}_arm64.deb" ;;
        linux-arch-amd64) architecture=x86_64; artifact="screenroom-${version}-${build}-x86_64.pkg.tar.zst" ;;
        macos) architecture=arm64,x86_64; artifact="screenroom-macos-${version}-${build}.zip"; signature=developer-id-notarized ;;
        ios|tvos) architecture=arm64; artifact="screenroom-$1-${version}-${build}.xcarchive.zip" ;;
        android|android-tv) architecture=arm64-v8a,x86_64; artifact="screenroom-$1-${version}-${build}.apk" ;;
        *) die "unknown package target: $1 (choose ${targets[*]})" ;;
    esac
}

package_release() (
    local target=$1 commit dest work file status
    if [[ ${SCREENROOM_PACKAGE_LOCAL:-0} != 1 ]]; then
        commit=$(git rev-parse HEAD)
        status=$(git status --porcelain --untracked-files=normal)
        [[ -z $status ]] ||
            die 'a publishable package needs a clean tree (SCREENROOM_PACKAGE_LOCAL=1 for a local check)'
    fi
    release_identity
    check_package_version
    artifact_metadata "$target" "$release_version" "$release_build"
    if [[ ${SCREENROOM_PACKAGE_LOCAL:-0} == 1 ]]; then
        commit=local
        release_dir="$root/target/packages/local/v$release_version-$release_build"
        if [[ $target == macos ]]; then signature=ad-hoc; fi
    fi
    [[ ! -L $release_dir ]] || die "use a release directory, not a symlink: $release_dir"
    dest="$release_dir/$target"
    [[ ! -e $dest && ! -L $dest ]] || die "package already exists: $dest"
    mkdir -p "$release_dir"
    work=$(mktemp -d "$release_dir/.build-$target.XXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT

    case "$target" in
        linux-*) package_linux "$work" "$artifact" ;;
        macos|ios|tvos)
            bash "$root/packaging/apple.sh" "$target" package "$release_version" "$release_build" "$work" "$artifact" ;;
        android|android-tv)
            bash "$root/packaging/android.sh" "$target" "$release_version" "$release_build" "$work/$artifact" ;;
    esac

    file="$work/$artifact"
    [[ -f $file && -s $file && ! -L $file ]] || die "missing artifact: $artifact"
    if [[ $commit != local ]]; then
        status=$(git status --porcelain --untracked-files=normal)
        [[ -z $status && $(git rev-parse HEAD) == "$commit" ]] ||
            die 'source changed during the build'
    fi
    jq -n --arg app screenroom --arg target "$target" --arg architecture "$architecture" \
        --arg version "$release_version" --argjson build "$release_build" --arg commit "$commit" \
        --arg signature "$signature" --arg file "$artifact" \
        --argjson size "$(size "$file")" --arg sha256 "$(sha256 "$file")" \
        '{$app,$target,$architecture,$version,$build,$commit,$signature,$file,$size,$sha256}' >"$work/manifest.json"
    mkdir "$dest"
    mv -- "$file" "$work/manifest.json" "$dest/"
    printf '%s\n' "$dest"
)

sha256() { shasum -a 256 <"$1" | awk '{print $1}'; }
size() { wc -c <"$1" | tr -d '[:space:]'; }

read_commit() {
    local dir="$release_dir/$1" manifest
    manifest="$dir/manifest.json"
    [[ -d $release_dir && ! -L $release_dir ]] || die "use a release directory, not a symlink: $release_dir"
    [[ -d $dir && ! -L $dir && -f $manifest && ! -L $manifest ]] || die "missing manifest: $manifest"
    commit=$(jq -er '.commit | strings' "$manifest") || die "invalid commit: $manifest"
    [[ $commit =~ ^([0-9a-f]{40}|[0-9a-f]{64})$ ]] || die 'release requires packages from a clean Git commit'
}

validate_artifact() {
    local target=$1 dir="$release_dir/$1" manifest
    local entries
    artifact_metadata "$target" "$release_version" "$release_build"
    file="$dir/$artifact" manifest="$dir/manifest.json"
    entries=("$dir"/*)
    [[ -d $dir && ! -L $dir && ${#entries[@]} == 2 &&
       -f $file && -r $file && -s $file && ! -L $file && -f $manifest && ! -L $manifest ]] ||
        die "expected just the package and manifest for $target"
    digest=$(sha256 "$file")
    validated=$(jq -ecs --arg target "$target" --arg architecture "$architecture" \
        --arg version "$release_version" --argjson build "$release_build" --arg commit "$commit" \
        --arg signature "$signature" --arg file "$artifact" \
        --argjson size "$(size "$file")" --arg sha256 "$digest" \
        'select(. == [{app:"screenroom",$target,$architecture,$version,$build,$commit,$signature,$file,$size,$sha256}]) | .[0]' \
        "$manifest") || die "manifest or checksum mismatch for $target (expected commit $commit)"
}

check_deb() {
    local file=$1 arch=$2 release=$3 name version architecture
    name=$(dpkg-deb --field "$file" Package) &&
        version=$(dpkg-deb --field "$file" Version) &&
        architecture=$(dpkg-deb --field "$file" Architecture) ||
        die "could not read Debian package metadata: $file"
    [[ $name == screenroom && $version == "$release" && $architecture == "$arch" ]] ||
        die "expected Package=screenroom, Version=$release, Architecture=$arch in $file"
}

check_arch() {
    local file=$1 release=$2
    bsdtar -xOf "$file" .PKGINFO |
        awk -F ' = ' -v release="$release" '
            $1 == "pkgname" { names++; if (NF == 2) name = $2 }
            $1 == "pkgver"  { versions++; if (NF == 2) version = $2 }
            $1 == "arch"    { arches++; if (NF == 2) arch = $2 }
            END { exit !(names == 1 && name == "screenroom" &&
                         versions == 1 && version == release &&
                         arches == 1 && arch == "x86_64") }
        ' || die "expected pkgname=screenroom, pkgver=$release, arch=x86_64 in $file"
}

forgejo_token() {
    [[ ${token:-} =~ ^[A-Za-z0-9]+$ ]] ||
        die 'set FORGEJO_ACCESS_TOKEN to a Forgejo token with package write access'
}

upload_package() {
    local file=$1 url=$2 status
    status=$(printf 'Authorization: token %s\n' "$token" |
        curl --disable --silent --proto '=https' --http1.1 --connect-timeout 15 --max-time 300 \
            --header @- --header 'Expect:' --header 'Content-Type: application/octet-stream' \
            --upload-file "$file" --output /dev/null --write-out '%{http_code}' "$url" 2>/dev/null) ||
        die "upload outcome unknown for $file -> $url; check Forgejo before retrying"
    case $status in
        201) printf 'Uploaded %s -> %s\n' "$file" "$url" ;;
        409) die "package file already exists; no overwrite: $file -> $url" ;;
        5[0-9][0-9]) die "Forgejo returned HTTP $status for $file -> $url; the file may already exist; check Forgejo before retrying" ;;
        [1-9][0-9][0-9]) die "Forgejo upload failed (HTTP $status): $file -> $url" ;;
        *) die "upload outcome unknown for $file -> $url; check Forgejo before retrying" ;;
    esac
}

android_module() {
    case "$1" in
        android) printf '%s\n' mobile ;;
        android-tv) printf '%s\n' tv ;;
        *) die "unknown Android target: $1" ;;
    esac
}
