#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/common.sh"
cd "$root"
[[ $# == 1 && $1 == "${BUILD_PLATFORM:?}" ]] || die 'expected just ci BUILD_PLATFORM'
case "$1" in
    android|android-tv|ios|tvos) ;;
    *) die "unsupported CI platform: $1" ;;
esac
[[ ${BUILD_OUTPUT_DIR:?} == /* && -d $BUILD_OUTPUT_DIR ]] || die 'expected an absolute output directory'
[[ ${BUILD_REVISION:?} =~ ^([0-9a-f]{40}|[0-9a-f]{64})$ ]] || die 'expected a full commit ID'
[[ ${BUILD_VERSION:?} =~ ^([0-9]+\.[0-9]+\.[0-9]+)(-rc\.[1-9][0-9]*)?$ ]] ||
    die 'expected MAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH-rc.N'
marketing=${BASH_REMATCH[1]}
release_inputs "$marketing" "${BUILD_NUMBER:?}"
artifact_metadata "$1" "$BUILD_VERSION" "$BUILD_NUMBER"
output="$BUILD_OUTPUT_DIR/$artifact"
[[ ! -e $output && ! -L $output ]] || die "output already exists: $artifact"

export CARGO_HOME="$root/target/cargo" CARGO_TARGET_DIR="$root/target"
mkdir -p "$CARGO_HOME"
work=$(mktemp -d "$root/target/.ci.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
case "$1" in
    android|android-tv)
        export GRADLE_USER_HOME="$root/target/gradle"
        bash packaging/android.sh "$1" "$BUILD_VERSION" "$BUILD_NUMBER" "$work/$artifact" ;;
    ios|tvos)
        bash packaging/apple.sh "$1" ci "$marketing" "$BUILD_NUMBER" "$work" "$artifact" ;;
esac
[[ -f $work/$artifact && -s $work/$artifact && ! -L $work/$artifact ]] || die "missing $artifact"
mv "$work/$artifact" "$output"
