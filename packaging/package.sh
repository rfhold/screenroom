#!/usr/bin/env bash
set -euo pipefail
umask 022
unset FORGEJO_ACCESS_TOKEN token
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"
cd -- "$root"

usage='usage: just package arch|debian|macos|ios|tvos|android|android-tv'
[[ $# == 1 ]] || die "$usage"
format=$1
case "$format" in
    arch|debian) ;;
    macos) exec bash packaging/macos/package.sh ;;
    ios|tvos|android|android-tv)
        need git cargo jq shasum
        package_release "$format"
        exit ;;
    *) die "$usage" ;;
esac

[[ $(uname -s) == Linux ]] || die 'packages must be built natively on Linux'
machine=$(uname -m)
case "$machine" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) die "unsupported architecture: $machine; use x86_64 or aarch64" ;;
esac
triple="$machine-unknown-linux-gnu"

[[ -r /etc/os-release ]] || die 'cannot identify the build distribution'
source /etc/os-release
case "$format" in
    arch)
        [[ $machine == x86_64 ]] || die 'Arch packages must be built on x86_64'
        [[ ${ID:-} == arch && $EUID != 0 ]] || die 'use Arch Linux as an unprivileged user'
        need makepkg bsdtar
        target=linux-arch-amd64 ;;
    debian)
        [[ ${ID:-} == debian && ${VERSION_ID:-} == 13 ]] || die 'use Debian 13 (trixie)'
        need dpkg dpkg-deb dpkg-shlibdeps
        [[ $(dpkg --print-architecture) == "$arch" ]] || die "use Debian $arch"
        target="linux-deb-$arch" ;;
esac
need git cargo rustc make jq shasum desktop-file-validate readelf
[[ $(rustc -vV | sed -n 's/^host: //p') == "$triple" ]] ||
    die "use a native Rust toolchain with host target $triple"

source packaging/linux.sh
package_release "$target"
