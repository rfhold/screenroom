# Build and release

The root `justfile` runs the native tools. Install `just`, then run `just` to list commands.
The current pnpm, Cargo, Gradle, and Xcode commands still work.

| Command | Outcome |
| --- | --- |
| `just build <target>` | Builds one target. It does not deploy a service, sign a release, or use a device. |
| `just check <target>` | Runs a local check for one target. See [Testing](testing.md) for separate E2E and database procedures. |
| `just proto-tools` | Installs the pinned Buf plugins under `target/buf-tools`. |
| `just proto` | Lints the protobuf schema and regenerates the Rust files. |
| `just check release` | Tests package inputs and the publisher with a local transport stub. |

Build and check targets: `backend`, `core`, `web`, `website`, `linux`, `macos`, `ios`, `tvos`, `android`, and `android-tv`.
Build also accepts `core-bindings`, `core-wasm`, `core-apple`, and `core-android`.
Apple build and check use simulator SDKs for iOS and tvOS. Android build and check use debug variants.

## Create native packages

Run `just package <platform>` from a clean Git revision.
Set the release version and build number in [`packaging/release.env`](../packaging/release.env), then use that commit on each host.
The version must match the Linux crate version. Increment the build number before publishing another build of that version.
Use a minor and patch from 0 through 99, and a build number from 1 through 9999.
The build number sets the Linux package revision and the Apple and Android build version.

| Command | Host and tools | Artifact |
| --- | --- | --- |
| `just package debian` | Native Debian 13 `amd64` or `arm64`, `dpkg-deb`, `dpkg-shlibdeps` | `.deb` for the host architecture |
| `just package arch` | Native Arch Linux `x86_64`, unprivileged `makepkg`, `bsdtar` | `.pkg.tar.zst` |
| `just package macos` | macOS, Xcode, XcodeGen, Rust Apple targets, Developer ID Application identity, notarytool profile | Universal Developer ID-signed and notarized `.app` ZIP |
| `just package ios` | Same Apple host with the iOS device SDK | Unsigned arm64 `.xcarchive` ZIP for iPhone and iPad |
| `just package tvos` | Same Apple host with the tvOS device SDK | Unsigned arm64 `.xcarchive` ZIP |
| `just package android-tv` | Android SDK and NDK on macOS or x86_64 Linux | Unsigned TV APK |
| `just package android` | Same Android host | Unsigned mobile APK |

All package targets require `jq` and `shasum`. Linux also requires `readelf`, `desktop-file-validate`, and the [native build dependencies](../apps/linux/README.md#native-run).
See the [Apple](../apps/apple/README.md) and [Android](../apps/android/README.md) guides for SDK and Rust prerequisites.
Android package inspection uses SDK Build-Tools 36.0.0 by default. Set `ANDROID_BUILD_TOOLS_VERSION` to use another installed version.
Run only one Apple or Android build at a time in a checkout because the core artifact paths are shared.

Each target writes one package and `manifest.json` to `target/packages/v<version>-<build>/<target>/`.
The manifest records the source commit, version, target, architecture, signature status, size, and SHA-256.
For a local check from a dirty tree, set `SCREENROOM_PACKAGE_LOCAL=1`.
That mode writes under `target/packages/local/`, and the publisher rejects its manifest.
For macOS, local mode uses an ad hoc signature and skips notarization.

Unsigned Apple device archives and Android APKs do not install as delivered.
For a publishable macOS ZIP, set `SCREENROOM_MACOS_SIGN_IDENTITY` to a Developer ID Application certificate name or SHA-1 fingerprint.
Set `SCREENROOM_MACOS_NOTARY_PROFILE` to a stored `notarytool` Keychain profile.
The package script signs the app with hardened runtime, submits it to Apple, staples the ticket, and checks Gatekeeper.
These packages do not grant access to a private Screenroom instance.

Apple and Linux use `tv.screenroom`. Android mobile uses `tv.screenroom`, and Android TV uses `tv.screenroom.tv`.
Apple and Android builds that replace the old `org.screenroom` IDs start with fresh local settings.
The old builds retain their settings. Linux keeps its settings path.

## Publish Linux packages to Forgejo

Assemble the Debian `amd64` and `arm64` and Arch `x86_64` package directories from the same commit in `target/packages/v<version>-<build>/`.
Keep each package with its manifest. The publisher needs Cargo, `jq`, `shasum`, `dpkg-deb`, and `bsdtar`.

```sh
just publish linux --dry-run
just publish linux
```

The dry run checks all three packages and lists the destinations without network access or a token.
For a live upload, provide a package-write `FORGEJO_ACCESS_TOKEN`.
Forgejo signs the native feeds and Arch packages. The publisher does not need a local feed-signing key.
Debian uses the shared `rfhold` `trixie/main` feed. Arch uses the `rfhold/arch/screenroom` group.
If an upload fails or the result is uncertain, check which files Forgejo accepted before any retry. A rerun starts at the first file and stops on a conflict; it does not resume a partial upload. Preserve accepted packages and publish only verified missing files through the appropriate Forgejo endpoint.

### One-time client setup

Arch clients need the Screenroom feed and the trusted [Forgejo Arch public key](https://git.holdenitdown.net/api/packages/rfhold/arch/repository.key).
Verify the fingerprint through a trusted source before you import and locally sign the key with `pacman-key`.
Add this entry to `/etc/pacman.conf` if it is not already present:

```ini
[rfhold.screenroom.git.holdenitdown.net]
SigLevel = Required
Server = https://git.holdenitdown.net/api/packages/rfhold/arch/screenroom/$arch
```

Use `sudo pacman -Syu screenroom` for the first install and `sudo pacman -Syu` for later updates.

On Debian 13, use the shared Forgejo source with the [Forgejo Debian public key](https://git.holdenitdown.net/api/packages/rfhold/debian/repository.key).
Verify the fingerprint before you install the key at the `signed-by` path:

```text
deb [signed-by=/etc/apt/keyrings/rfhold-debian.asc] https://git.holdenitdown.net/api/packages/rfhold/debian trixie main
```

Run `sudo apt update` and `sudo apt install screenroom` for the first install. Use `sudo apt upgrade` for later updates after a refresh.
Both feeds need direct access to Forgejo.

## Publish native downloads

Run `just package macos` to build the notarized ZIP, then `just publish macos` to upload it to `https://git.holdenitdown.net/api/packages/rfhold/generic/screenroom`. Publication does not rebuild or notarize the package.
For Obtainium, build `just package android` and `just package android-tv` from the same clean commit.
Push the signed `native-v<version>-<build>` tag first. On the signing host, set `ANDROID_HOME`
and run `just publish android --dry-run` to validate both unsigned packages and the local tag.
Either `just publish android` or `just publish android-tv` publishes **both** APKs together.
Supply a repository-write `FORGEJO_ACCESS_TOKEN` and point `SCREENROOM_ANDROID_SIGNING_DIR`
at a private temporary directory containing the shared Android `keystore` (decoded),
`key-alias`, `store-password` and `key-password` files. Keep these outside the checkout
and remove them after signing. The publisher checks the shared certificate fingerprint,
verifies each uploaded APK before publishing the draft, and refuses to overwrite conflicts.
If interrupted, inspect the draft and attachments before taking further action.

In Obtainium, add `https://git.holdenitdown.net/rfhold/screenroom`, override the source
to **Forgejo (Codeberg)** and filter APK names with `^screenroom-android-[0-9]` for mobile
or `^screenroom-android-tv-` for TV. Switching from a debug signer requires uninstalling
the old app first, which clears local app data.

To upload a built Apple mobile package, run `just publish ios` or `just publish tvos`. Add `--dry-run` to validate it without an upload.
Apple mobile uploads and full archives use the same generic repository by default. For these commands, set `SCREENROOM_PACKAGE_URL` to change the destination to an approved generic package URL without a version suffix.
The generic destination must reject writes to files that already exist.

For a complete generic archive, gather all eight target directories from the same commit, then run `just publish-archive --dry-run` followed by `just publish-archive`.
The archive publisher checks all eight manifests and package hashes, reads back each upload, and publishes `release.json` last.
Linux feed publication does not require this archive.

Package publication does not submit to app stores or trigger [Pantheon deployment](deployment.md).
Use a `native-v<version>-<build>` tag for the native release. Stable `v<version>` tags belong to the server promotion workflow.
