#!/usr/bin/env bash

install_files() {
    local stage=$1 elf
    install -Dm755 "$root/target/native-linux/$triple/release/screenroom-linux" "$stage/usr/bin/screenroom-linux"
    make -C "$root/apps/linux/data" install "DESTDIR=$stage" PREFIX=/usr
    desktop-file-validate "$stage/usr/share/applications/tv.screenroom.desktop"
    elf=$(LC_ALL=C readelf -h "$stage/usr/bin/screenroom-linux")
    case "$machine:$elf" in
        x86_64:*'Advanced Micro Devices X86-64'*|aarch64:*AArch64*) ;;
        *) die "unexpected ELF architecture for $target" ;;
    esac
}

package_linux() (
    local work=$1 artifact=$2 stage="$1/stage" release="$release_version-$release_build" deps
    cargo build --manifest-path "$root/apps/linux/Cargo.toml" --locked --release \
        --target "$triple" --target-dir "$root/target/native-linux" --bin screenroom-linux
    install_files "$stage"

    cd -- "$work"
    if [[ $format == arch ]]; then
        cp -- "$root/packaging/arch/PKGBUILD" .
        if [[ $EUID == 0 ]]; then
            local temp
            temp=$(mktemp -d)
            trap 'rm -rf -- "$temp"' EXIT
            cp -a stage PKGBUILD "$temp/"
            chown -R builder:builder "$temp"
            cd "$temp"
            runuser -u builder -- env SCREENROOM_VERSION="$release_version" SCREENROOM_BUILD="$release_build" \
                SCREENROOM_STAGE="$temp/stage" PKGEXT=.pkg.tar.zst makepkg --nocolor --nosign --nodeps
            install -m644 "$artifact" "$work/$artifact"
            cd "$work"
        else
            SCREENROOM_VERSION="$release_version" SCREENROOM_BUILD="$release_build" SCREENROOM_STAGE="$stage" \
                BUILDDIR="$work" PKGDEST="$work" SRCDEST="$work" LOGDEST="$work" PKGEXT=.pkg.tar.zst \
                makepkg --nocolor --nosign
        fi
        check_arch "$artifact" "$release"
    else
        mkdir -p -- debian "$stage/DEBIAN"
        printf 'Source: screenroom\n\nPackage: screenroom\nArchitecture: any\n' >debian/control
        deps=$(dpkg-shlibdeps -O -e stage/usr/bin/screenroom-linux)
        [[ $deps == shlibs:Depends=?* && $deps != *$'\n'* ]] || die 'could not derive shared library dependencies'
        cat >"$stage/DEBIAN/control" <<EOF
Package: screenroom
Version: $release
Architecture: $arch
Maintainer: Screenroom
Section: video
Priority: optional
Depends: ${deps#shlibs:Depends=}, gstreamer1.0-gtk4, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, gstreamer1.0-libav, gstreamer1.0-x
Description: Native Screenroom catalog and playback client
EOF
        dpkg-deb --root-owner-group --build "$stage" "$artifact"
        check_deb "$artifact" "$arch" "$release"
    fi
)
