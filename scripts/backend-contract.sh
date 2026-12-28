#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/backend-rpc.sh

fail() { printf 'backend contract: %s\n' "$1" >&2; exit 1; }
if [[ $# == 0 ]]; then
  descriptor=$(bash scripts/backend.sh status) || fail 'no verified local attachment'
  origin=$(jq -er '.publicOrigin' <<< "$descriptor")
elif [[ $# == 1 ]]; then
  origin=$1
else
  fail 'usage: bash scripts/backend-contract.sh [LOOPBACK_ORIGIN]'
fi
[[ $origin =~ ^http://127\.0\.0\.1:([0-9]{1,5})$ ]] || fail 'expected a loopback origin'
port=${BASH_REMATCH[1]}
(( 10#$port >= 1024 && 10#$port <= 65535 )) || fail 'invalid loopback port'
backend_deadline=$((SECONDS+120))

backend_signin_status "$origin" || fail 'sign-in status check failed'
for method in screenroom.operator.v1.OperatorService/Health \
  screenroom.catalog.v1.BrowseService/GetHome \
  screenroom.catalog.v1.CatalogService/GetCatalogInfo \
  screenroom.catalog.v1.BrowseService/ListLibraries \
  screenroom.catalog.v1.SearchService/GetSearchCapabilities \
  screenroom.user.v1.UserService/GetCurrentUser; do
  backend_protected "$origin" "$method" || fail "expected unauthenticated: $method"
done

for path in /screenroom.catalog.operator.v1.IngestionService/GetPolicy \
  /screenroom.user.operator.v1.JellyfinUserService/SetLink \
  /screenroom.user.internal.v1.PlaybackStateService/GetContinueWatching /ready; do
  code=$(printf '\0\0\0\0\0' | backend_bounded --stdin 6 8192 curl --silent --show-error --noproxy '*' --max-time 5 \
    --request POST --header 'Content-Type: application/grpc-web+proto' \
    --data-binary @- \
    --output /dev/null --write-out '%{http_code}' "$origin$path") || fail 'private-route check failed'
  [[ $code == 404 ]] || fail "private route did not return 404: $path"
done
jq -nc '{nativeGrpc:true,grpcWeb:true,privateRoutesAbsent:true,protectedRoutesRequireAuth:true}'
