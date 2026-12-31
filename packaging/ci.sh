#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/common.sh"
cd "$root"
[[ $# == 1 && $1 == "${BUILD_PLATFORM:?}" ]] || die 'expected just ci BUILD_PLATFORM'
case "$1" in
    android|android-tv|ios|tvos|macos|arch|debian) ;;
    *) die "unsupported CI platform: $1" ;;
esac
[[ ${BUILD_OUTPUT_DIR:?} == /* && -d $BUILD_OUTPUT_DIR ]] || die 'expected an absolute output directory'
[[ ${BUILD_REVISION:?} =~ ^([0-9a-f]{40}|[0-9a-f]{64})$ ]] || die 'expected a full commit ID'
[[ ${BUILD_VERSION:?} =~ ^([0-9]+\.[0-9]+\.[0-9]+)(-rc\.[1-9][0-9]*)?$ ]] ||
    die 'expected MAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH-rc.N'
marketing=${BASH_REMATCH[1]}
release_inputs "$marketing" "${BUILD_NUMBER:?}"

export CARGO_HOME="$root/target/cargo" CARGO_TARGET_DIR="$root/target"
mkdir -p "$CARGO_HOME"
work=$(mktemp -d "$root/target/.ci.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
build() (
    local target=$1 version=$BUILD_VERSION format=$BUILD_PLATFORM arch machine triple
    case "$target" in
        linux-arch-amd64) machine=x86_64; version=${version/-rc./rc.} ;;
        linux-deb-*)
            version=${version/-rc./\~rc.}
            arch=${target##*-}
            machine=x86_64
            if [[ $arch == arm64 ]]; then
                machine=aarch64
                export DEB_HOST_ARCH=arm64 CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
                export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR=/usr/lib/aarch64-linux-gnu/pkgconfig:/usr/share/pkgconfig
            fi ;;
    esac
    artifact_metadata "$target" "$version" "$BUILD_NUMBER"
    output="$BUILD_OUTPUT_DIR/$artifact"
    [[ ! -e $output && ! -L $output ]] || die "output already exists: $artifact"
    case "$target" in
    linux-*)
        source packaging/linux.sh
        triple="$machine-unknown-linux-gnu"
        release_version=$version release_build=$BUILD_NUMBER
        mkdir "$work/$target"
        package_linux "$work/$target" "$artifact"
        mv "$work/$target/$artifact" "$work/" ;;
    android|android-tv)
        export GRADLE_USER_HOME="$root/target/gradle"
        bash packaging/android.sh "$1" "$BUILD_VERSION" "$BUILD_NUMBER" "$work/$artifact" ;;
    ios|tvos|macos)
        bash packaging/apple.sh "$1" ci "$marketing" "$BUILD_NUMBER" "$work" "$artifact" ;;
    esac
    [[ -f $work/$artifact && -s $work/$artifact && ! -L $work/$artifact ]] || die "missing $artifact"
    mv "$work/$artifact" "$output"
)

case "$1" in
    arch) build linux-arch-amd64 ;;
    debian) build linux-deb-amd64; build linux-deb-arm64 ;;
    *) build "$1" ;;
esac
