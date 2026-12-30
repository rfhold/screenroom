default:
    @just --list

build target:
    bash packaging/build.sh build {{ quote(target) }}

check target:
    bash packaging/build.sh check {{ quote(target) }}

ci platform:
    bash packaging/ci.sh {{ quote(platform) }}

[positional-arguments]
backend action *args:
    bash scripts/backend.sh "$@"

backend-test:
    bash scripts/backend-shell-tests.sh
    python3 scripts/backend-compose-tests.py
    python3 scripts/backend-packaging-tests.py

backend-contract:
    bash scripts/backend-contract.sh

backend-persistence owner_file:
    bash scripts/backend-persistence.sh {{ quote(owner_file) }}

proto-tools:
    cargo install --locked --root target/buf-tools protoc-gen-prost@0.5.0 protoc-gen-tonic@0.5.0

proto:
    buf lint
    PATH="$PWD/target/buf-tools/bin:$PATH" buf generate

package distro:
    ./packaging/package.sh {{ quote(distro) }}

publish platform mode="":
    #!/usr/bin/env bash
    case {{ quote(platform) }}:{{ quote(mode) }} in
        macos:) exec bash packaging/macos/package.sh --upload ;;
        linux:) exec bash packaging/publish-linux.sh ;;
        linux:--dry-run) exec bash packaging/publish-linux.sh --dry-run ;;
        android:|android-tv:|android:--dry-run|android-tv:--dry-run)
            exec bash packaging/publish-android.sh {{ quote(mode) }} ;;
        ios:|tvos:) exec bash packaging/publish-archive.sh {{ quote(platform) }} ;;
        ios:--dry-run|tvos:--dry-run)
            exec bash packaging/publish-archive.sh {{ quote(platform) }} --dry-run ;;
        *) echo 'usage: just publish macos | just publish PLATFORM [--dry-run] (linux, ios, tvos, android, android-tv)' >&2; exit 1 ;;
    esac

publish-archive mode="":
    @bash packaging/publish-archive.sh archive {{ quote(mode) }}
