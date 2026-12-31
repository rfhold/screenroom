#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/../common.sh"
need just jq
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
mkdir "$fixture"/{packaging,cache,out}
cp "$root/justfile" "$root/.build.yaml" "$fixture/"
cp "$root/packaging/"{common,ci}.sh "$fixture/packaging/"
cd "$fixture"
ln -s cache target
cat >packaging/android.sh <<'EOF'
set -eu
[[ $1 == "$BUILD_PLATFORM" && $2 == "$BUILD_VERSION" && $3 == "$BUILD_NUMBER" ]]
[[ $GRADLE_USER_HOME == "$PWD/target/gradle" && $CARGO_HOME == "$PWD/target/cargo" ]]
printf 'apk' >"$4"
EOF
cat >packaging/apple.sh <<'EOF'
set -eu
[[ $1 == "$BUILD_PLATFORM" && $2 == ci && $3 == 0.1.0 && $4 == "$BUILD_NUMBER" ]]
[[ $CARGO_TARGET_DIR == "$PWD/target" ]]
printf 'archive' >"$5/$6"
EOF
cat >packaging/linux.sh <<'EOF'
package_linux() {
    [[ $release_build == "$BUILD_NUMBER" && $format == "$BUILD_PLATFORM" ]]
    case "$target" in
        linux-arch-amd64) [[ $release_version == 0.1.0rc.20 && $triple == x86_64-unknown-linux-gnu ]] ;;
        linux-deb-amd64) [[ $release_version == '0.1.0~rc.20' && $arch == amd64 && $triple == x86_64-unknown-linux-gnu ]] ;;
        linux-deb-arm64) [[ $release_version == '0.1.0~rc.20' && $arch == arm64 && $triple == aarch64-unknown-linux-gnu &&
            $DEB_HOST_ARCH == arm64 && $CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER == aarch64-linux-gnu-gcc ]] ;;
        *) exit 1 ;;
    esac
    printf 'package' >"$1/$2"
}
EOF
export BUILD_OUTPUT_DIR="$PWD/out" BUILD_NUMBER=20 BUILD_VERSION=0.1.0-rc.20
export BUILD_REVISION=0123456789abcdef0123456789abcdef01234567
export BUILD_PLATFORM
for BUILD_PLATFORM in android android-tv ios tvos macos arch debian; do
    case "$BUILD_PLATFORM" in
        android*) names=("screenroom-$BUILD_PLATFORM-0.1.0-rc.20-20.apk") ;;
        ios|tvos) names=("screenroom-$BUILD_PLATFORM-0.1.0-rc.20-20.xcarchive.zip") ;;
        macos) names=(screenroom-macos-0.1.0-rc.20-20.zip) ;;
        arch) names=(screenroom-0.1.0rc.20-20-x86_64.pkg.tar.zst) ;;
        debian) names=(screenroom_0.1.0~rc.20-20_{amd64,arm64}.deb) ;;
    esac
    just ci "$BUILD_PLATFORM"
    files=(out/*)
    [[ ${#files[@]} == "${#names[@]}" ]]
    for i in "${!names[@]}"; do
        pattern=$(jq -er --arg platform "$BUILD_PLATFORM" --argjson i "$i" '.platforms[$platform].artifacts[$i]' .build.yaml)
        [[ ${names[i]} == $pattern && -s out/${names[i]} ]]
    done
    if just ci "$BUILD_PLATFORM" 2>/dev/null; then exit 1; fi
    rm "${files[@]}"
done
export BUILD_PLATFORM=ios
if just ci tvos 2>/dev/null; then exit 1; fi
if BUILD_VERSION=0.1.0-rc.0 just ci ios 2>/dev/null; then exit 1; fi
if BUILD_NUMBER=0 just ci ios 2>/dev/null; then exit 1; fi
if BUILD_REVISION=short just ci ios 2>/dev/null; then exit 1; fi
if BUILD_PLATFORM=windows just ci windows 2>/dev/null; then exit 1; fi
