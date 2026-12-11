#!/usr/bin/env bash
set +x
set -euo pipefail
unset token
token=${FORGEJO_ACCESS_TOKEN:-}
export -n token
unset FORGEJO_ACCESS_TOKEN
source "$(dirname -- "${BASH_SOURCE[0]}")/common.sh"

die() { printf 'publish linux: %s\n' "$*" >&2; exit 1; }

dry_run=false
case $#:${1:-} in
    0:) ;;
    1:--dry-run) dry_run=true ;;
    *) die 'usage: just publish linux [--dry-run]' ;;
esac

if $dry_run; then unset token; else forgejo_token; fi
need cargo jq shasum dpkg-deb bsdtar awk
release_identity
check_package_version

deb_url="$forgejo_package_base/debian/pool/trixie/main/upload"
urls=("$deb_url" "$deb_url" "$forgejo_package_base/arch/screenroom")
files=() digests=()
shopt -s nullglob dotglob
read_commit "${linux_targets[0]}"
for target in "${linux_targets[@]}"; do
    validate_artifact "$target"
    files+=("$file")
    digests+=("$digest")
done

check_deb "${files[0]}" amd64 "$release_version-$release_build"
check_deb "${files[1]}" arm64 "$release_version-$release_build"
check_arch "${files[2]}" "$release_version-$release_build"

if $dry_run; then
    for i in "${!files[@]}"; do
        printf 'Would upload %s -> %s\n' "${files[i]}" "${urls[i]}"
    done
    exit
fi

need curl
for i in "${!files[@]}"; do
    file=${files[i]}
    [[ $(sha256 "$file") == "${digests[i]}" ]] || die "local file changed: $file"
    upload_package "$file" "${urls[i]}"
done
