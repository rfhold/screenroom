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
export BUILD_OUTPUT_DIR="$PWD/out" BUILD_NUMBER=20 BUILD_VERSION=0.1.0-rc.20
export BUILD_REVISION=0123456789abcdef0123456789abcdef01234567
export BUILD_PLATFORM
for BUILD_PLATFORM in android android-tv ios tvos; do
    case "$BUILD_PLATFORM" in
        android*) ext=apk ;;
        *) ext=xcarchive.zip ;;
    esac
    name="screenroom-$BUILD_PLATFORM-0.1.0-rc.20-20.$ext"
    pattern=$(jq -er --arg platform "$BUILD_PLATFORM" '.platforms[$platform].artifacts[0]' .build.yaml)
    [[ $name == $pattern ]]
    just ci "$BUILD_PLATFORM"
    files=(out/*)
    [[ ${#files[@]} == 1 && -s out/$name ]]
    if just ci "$BUILD_PLATFORM" 2>/dev/null; then exit 1; fi
    rm "out/$name"
done
export BUILD_PLATFORM=ios
if just ci tvos 2>/dev/null; then exit 1; fi
if BUILD_VERSION=0.1.0-rc.0 just ci ios 2>/dev/null; then exit 1; fi
if BUILD_NUMBER=0 just ci ios 2>/dev/null; then exit 1; fi
if BUILD_REVISION=short just ci ios 2>/dev/null; then exit 1; fi
if BUILD_PLATFORM=macos just ci macos 2>/dev/null; then exit 1; fi
