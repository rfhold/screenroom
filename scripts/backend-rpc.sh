#!/usr/bin/env bash

backend_bounded() {
  local input=()
  if [[ $1 == --stdin ]]; then input=(--stdin); shift; fi
  local limit=$1
  shift
  if [[ -n ${backend_deadline-} ]]; then
    local left=$((backend_deadline-SECONDS))
    (( left > 0 )) || return 1
    if (( left < limit )); then limit=$left; fi
  fi
  python3 scripts/backend-process.py ${input[@]+"${input[@]}"} "$limit" "$@"
}

backend_native() {
  local origin=$1 method=$2
  local data='{}'
  if [[ $method == screenroom.user.v1.AccountService/SignIn ]]; then data='{"action":{"operation":"status"}}'; fi
  backend_bounded 17 2097152 grpcurl -plaintext -max-time 15 -import-path proto \
    -proto screenroom/catalog/v1/catalog.proto -proto screenroom/user/v1/user.proto \
    -proto screenroom/operator/v1/operator.proto \
    -d "$data" "${origin#http://}" "$method"
}

backend_web() (
  local origin=$1 method=$2 output trace result
  local data='{}'
  if [[ $method == screenroom.user.v1.AccountService/SignIn ]]; then data='{"action":{"operation":"status"}}'; fi
  output=$(mktemp "${TMPDIR:-/tmp}/screenroom-rpc-output.XXXXXXXX") || exit 1
  trap 'rm -f "$output" "${trace:-}"' EXIT
  trace=$(mktemp "${TMPDIR:-/tmp}/screenroom-rpc-trace.XXXXXXXX") || exit 1
  NO_PROXY='127.0.0.1' no_proxy='127.0.0.1' backend_bounded 17 2097152 \
    buf curl --schema . --protocol grpcweb --timeout 15s --data "$data" \
    --log-format text --verbose \
    -H 'Origin: http://127.0.0.1:4173' -H 'X-Grpc-Web: 1' \
    "$origin/$method" >"$output" 2>"$trace" || exit 1
  LC_ALL=C awk '
    /^buf: < \(#1\) HTTP\// { responses++ }
    tolower($0) ~ /^buf: < \(#1\) access-control-allow-origin:/ {
      origins++; if ($5 == "http://127.0.0.1:4173" && NF == 5) allowed++
    }
    /^buf: } \(#1\) \[[0-9]+ bytes data\]$/ { sent += substr($4, 2) }
    /^buf: \{ \(#1\) \[[0-9]+ bytes data\]$/ { received += substr($4, 2) }
    END {
      exit !(responses == 1 && origins == 1 && allowed == 1 &&
        sent >= 5 && sent <= 65541 && received >= 5 && received <= 2097152)
    }' "$trace" || exit 1
  result=$(jq -ces 'select(length == 1 and (.[0] | type == "object")) | .[0]' "$output") || exit 1
  printf '%s\n' "$result"
)

backend_signin_status() {
  local origin=$1 method=screenroom.user.v1.AccountService/SignIn native web
  native=$(backend_native "$origin" "$method") || return 1
  web=$(backend_web "$origin" "$method") || return 1
  printf '%s\n%s\n' "$native" "$web" |
    jq -es 'length == 2 and .[0] == .[1] and (.[0].result.mode | IN("local","passkey","oidc"))' >/dev/null
}

backend_protected() {
  # grpcurl exits with 64 + gRPC status 16 for unauthenticated requests.
  if backend_native "$1" "$2" >/dev/null 2>&1; then return 1; else [[ $? == 80 ]]; fi
}
