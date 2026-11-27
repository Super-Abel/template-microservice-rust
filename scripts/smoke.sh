#!/usr/bin/env bash
# Smoke test over a booted process. The workspace tests call the router in-process, so they
# cannot see a binary that refuses to start, an environment variable nobody read, a gateway
# configuration that does not parse, or a header a client actually receives. This script boots
# the real service, mints its own HS256 token with openssl, and talks to it over a socket.
#
#   make smoke                 # builds, then boots target/debug/svc-template on 18099
#   SMOKE_PORT=19000 make smoke
#   SMOKE_BIN=/path/to/binary bash scripts/smoke.sh   # skip the build
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The gate builds what it boots: a stale target/debug binary would otherwise certify a process
# this tree no longer contains. SMOKE_BIN opts out, to point the gate at an already-built one.
if [ -z "${SMOKE_BIN:-}" ]; then
    command -v cargo >/dev/null 2>&1 || {
        echo "cargo is not on PATH — the gate boots the binary it just built"
        exit 1
    }
    (cd "$ROOT" && cargo build -p svc-template) || exit 1
fi
BIN="${SMOKE_BIN:-$ROOT/target/debug/svc-template}"
[ -f "$BIN.exe" ] && BIN="$BIN.exe"
[ -x "$BIN" ] || { echo "missing binary $BIN — run: cargo build -p svc-template"; exit 1; }

PORT="${SMOKE_PORT:-18099}"
BASE="http://127.0.0.1:$PORT"
DEV_SECRET='smoke-development-secret-32-bytes!'
CURSOR='smoke-cursor-secret-32-bytes-long!'
TEMPLATE_CURSOR='template-cursor-secret-32-bytes!'
HEADERS="$(mktemp)"
BODY="$(mktemp)"
LOG="$(mktemp)"
PID=""
PASS=0
FAIL=0

check() { # check <what> <expected> <actual>
    if [ "$2" = "$3" ]; then
        printf '  ok   %s\n' "$1"
        PASS=$((PASS + 1))
    else
        printf '  FAIL %s: expected [%s], got [%s]\n' "$1" "$2" "$3"
        FAIL=$((FAIL + 1))
    fi
}

contains() { # contains <what> <needle> <haystack-file>
    if grep -qF -- "$2" "$3"; then
        printf '  ok   %s\n' "$1"
        PASS=$((PASS + 1))
    else
        printf '  FAIL %s: [%s] not in %s\n' "$1" "$2" "$3"
        FAIL=$((FAIL + 1))
    fi
}

b64url() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }

mint() { # mint <quoted permission list> <unix expiry seconds>
    local header payload signature
    header="$(printf '%s' '{"alg":"HS256","typ":"JWT"}' | b64url)"
    payload="$(printf '{"sub":"smoke","org":"org-1","aud":"api","permissions":[%s],"exp":%s}' \
        "$1" "$2" | b64url)"
    signature="$(printf '%s' "$header.$payload" |
        openssl dgst -sha256 -hmac "$DEV_SECRET" -binary | b64url)"
    printf '%s.%s.%s' "$header" "$payload" "$signature"
}

# -X utf8 pins both directions. Without it python decodes the body and prints it back in the
# console's code page, so "version a changé" arrives as a byte that no longer spells the accent.
field() { # field <dotted.path> — reads the last response body, empty for a key not there
    python -X utf8 - "$1" "$BODY" <<'PY'
import json, sys

node = json.load(open(sys.argv[2], encoding="utf-8"))
missing = object()
for step in sys.argv[1].split("."):
    if not isinstance(node, (list, dict)):
        node = missing
        break
    if isinstance(node, list):
        node = node[int(step)] if step.isdigit() and int(step) < len(node) else missing
    else:
        node = node.get(step, missing)
print("" if node is missing or node is None else node)
PY
}

count() { # count <dotted.path> — how many items the last response put there
    python -X utf8 - "$1" "$BODY" <<'PY'
import json, sys

node = json.load(open(sys.argv[2], encoding="utf-8"))
for step in sys.argv[1].split("."):
    node = node[int(step)] if step.isdigit() else node.get(step)
print(len(node) if node else 0)
PY
}

call() { # call <method> <path> <token> <idempotency-key> <json-body> [extra curl args…]
    local args=(-s -o "$BODY" -D "$HEADERS" -w '%{http_code}' -X "$1" "$BASE$2")
    [ -n "$3" ] && args+=(-H "Authorization: Bearer $3")
    [ -n "$4" ] && args+=(-H "Idempotency-Key: $4")
    [ -n "$5" ] && args+=(-H 'Content-Type: application/json' --data "$5")
    shift 5
    curl "${args[@]}" "$@" --max-time 10
}

gql() { # gql <token> <idempotency-key> <document> — one call through the document door
    call POST /graphql "$1" "$2" "$3"
}

header_value() { # header_value <name>
    tr -d '\r' <"$HEADERS" | grep -i "^$1:" | head -1 | sed 's/^[^:]*: *//'
}

win_pid() {
    # `ps -W` spells the columns PID PPID PGID WINPID — the third one is the process *group*, and
    # taskkill answers "SUCCESS" to nothing at all. Only the fourth is a pid Windows can stop.
    ps -W 2>/dev/null | awk -v p="$PID" '$1 == p { print $4; exit }'
}

stop() {
    [ -n "$PID" ] || return 0
    case "$(uname -s)" in
        # A plain `kill` does not reach a native Windows binary: the port keeps answering and
        # the next boot would then be tested against the previous process.
        MINGW* | MSYS* | CYGWIN*)
            local wpid
            wpid="$(win_pid)"
            [ -n "$wpid" ] && taskkill //F //PID "$wpid" >/dev/null 2>&1
            ;;
        *) kill "$PID" 2>/dev/null ;;
    esac
    PID=""
    local tick
    for tick in $(seq 50); do
        curl -s -o /dev/null --max-time 1 "$BASE/health/live" || return 0
        sleep 0.1
    done
    # Fatal, not counted: every boot after this one would certify the process still holding the
    # port, so a green line below this point would be a lie about a binary nobody started.
    echo "  FAIL the service still answers on $PORT — stopping here, the next boot would test it"
    rm -f "$HEADERS" "$BODY" "$LOG"
    exit 1
}

start() { # start <KEY=VAL ...> — the base set is applied first, so an argument overrides it
    stop
    local base=(
        KIT_APP_ENV=development KIT_HOST=127.0.0.1 "KIT_PORT=$PORT"
        KIT_DATABASE_URL=memory://template KIT_SERVICE_NAME=svc-template
        KIT_JWT_AUDIENCE=api KIT_SERVICES_ACTIFS=api
        "KIT_DEV_JWT_SECRET=$DEV_SECRET" "KIT_CURSOR_SECRET=$CURSOR"
    )
    : >"$LOG"
    env "${base[@]}" "$@" "$BIN" >"$LOG" 2>&1 &
    PID=$!
    local tick
    for tick in $(seq 100); do
        [ "$(curl -s -o /dev/null -w '%{http_code}' --max-time 1 "$BASE/health/live")" = "200" ] &&
            return 0
        kill -0 "$PID" 2>/dev/null || return 1
        sleep 0.1
    done
    return 1
}

trap 'stop; rm -f "$HEADERS" "$BODY" "$LOG"' EXIT

if ! command -v openssl >/dev/null 2>&1 || ! command -v python >/dev/null 2>&1; then
    echo "openssl and python are required (Git Bash ships both)"
    exit 1
fi

NOW="$(date +%s)"
READ_WRITE='"samples:read","samples:write"'
WRITER="$(mint "$READ_WRITE" "$((NOW + 300))")"
EXPIRED="$(mint "$READ_WRITE" "$((NOW - 10))")"

echo
echo "== boot: development, memory store, port $PORT"
start || { echo "  FAIL the service did not come up"; sed 's/^/       /' "$LOG"; exit 1; }

check "GET /health/live" 200 "$(call GET /health/live '' '' '')"
check "GET /health/ready" 200 "$(call GET /health/ready '' '' '')"
check "one name per fact: the bare /health is gone" 404 "$(call GET /health '' '' '')"

check "a document without a token is a 401 problem" 401 \
    "$(gql '' '' '{"query":"{ __typename }"}')"
check "  and carries the REST slug" "urn:kit:error:token-refused" "$(field type)"
check "an expired token says so" "urn:kit:error:token-expired" \
    "$(gql "$EXPIRED" '' '{"query":"{ __typename }"}' >/dev/null; field type)"

echo
echo "== the cycle, written over REST and read over GraphQL"
CREATED="$(call POST /template/samples "$WRITER" smoke-1 '{"name":"  Alpha  "}')"
check "POST /template/samples" 201 "$CREATED"
ID="$(field id)"
check "the create mints an ETag" '"1"' "$(header_value ETag)"
contains "the create answers with a Location" "/template/samples/$ID" "$HEADERS"

READ_ROW="$(printf '{"query":"query($id: ID!) { sample(id: $id) { id name version } }","variables":{"id":"%s"}}' "$ID")"
check "the same row reads over GraphQL" 200 "$(gql "$WRITER" '' "$READ_ROW")"
check "  trimmed by the same domain" "Alpha" "$(field data.sample.name)"
check "  and the ETag travels as a field" 1 "$(field data.sample.version)"

UPDATE="$(printf '{"query":"mutation($id: ID!) { updateSample(id: $id, name: \\"beta\\", ifMatch: 1) { version } }","variables":{"id":"%s"}}' "$ID")"
check "a GraphQL write bumps the version" 2 "$(gql "$WRITER" smoke-2 "$UPDATE" >/dev/null; field data.updateSample.version)"
check "  and REST reports it as an ETag" '"2"' \
    "$(call GET "/template/samples/$ID" "$WRITER" '' '' >/dev/null; header_value ETag)"

STALE="$UPDATE"
check "the now-stale version conflicts in both envelopes" "version-conflict" \
    "$(gql "$WRITER" smoke-3 "$STALE" >/dev/null; field errors.0.extensions.code)"
check "  with the status beside it" 409 "$(field errors.0.extensions.status)"
check "  and the same message REST sends" "La version a changé." "$(field errors.0.message)"
check "REST answers the same slug as a urn" "urn:kit:error:version-conflict" \
    "$(call PATCH "/template/samples/$ID" "$WRITER" smoke-4 '{"name":"gamma"}' \
        -H 'If-Match: "7"' >/dev/null; field type)"

echo
echo "== the key, one header for both doors"
NOKEY='{"query":"mutation { createSample(name: \"first\") { id } }"}'
check "a mutation without a key refuses" "idempotency-key-required" \
    "$(gql "$WRITER" '' "$NOKEY" >/dev/null; field errors.0.extensions.code)"
check "a query never needs one" "Query" "$(gql "$WRITER" '' '{"query":"{ __typename }"}' >/dev/null; field data.__typename)"

REPLAY="$NOKEY"
PADDED='{ "query": "mutation { createSample(name: \"first\") { id } }" }'
FIRST_ID="$(gql "$WRITER" smoke-5 "$REPLAY" >/dev/null; field data.createSample.id)"
SAME_ID="$(gql "$WRITER" smoke-5 "$REPLAY" >/dev/null; field data.createSample.id)"
check "the same key and document replay" "$FIRST_ID" "$SAME_ID"
OTHER="$(gql "$WRITER" smoke-5 "$PADDED" >/dev/null; field errors.0.extensions.code)"
check "the same key and padded bytes conflict" "idempotency-key-reused" "$OTHER"

echo
echo "== one page policy, one cursor"
call POST /template/samples "$WRITER" smoke-6 '{"name":"second"}' >/dev/null
REST_CURSOR="$(call GET '/template/samples?limit=2' "$WRITER" '' '' >/dev/null; field next_cursor)"
check "REST mints a cursor for the third row" "yes" "$(test -n "$REST_CURSOR" && echo yes)"
PAGE="$(printf '{"query":"query($c: String) { samples(cursor: $c, limit: 2) { items { name } nextCursor } }","variables":{"c":"%s"}}' "$REST_CURSOR")"
check "GraphQL reads the page it points at" "second" \
    "$(gql "$WRITER" '' "$PAGE" >/dev/null; field data.samples.items.0.name)"
check "  and the walk ends there" 1 "$(gql "$WRITER" '' "$PAGE" >/dev/null; count data.samples.items)"
GQL_PAGE='{"query":"{ samples(limit: 1) { items { id } nextCursor } }"}'
gql "$WRITER" '' "$GQL_PAGE" >/dev/null
GQL_CURSOR="$(field data.samples.nextCursor)"
GQL_FIRST="$(field data.samples.items.0.id)"
check "a cursor minted by GraphQL walks REST" 200 \
    "$(call GET "/template/samples?cursor=$GQL_CURSOR&limit=1" "$WRITER" '' '')"
check "  and the page is the size asked for" 1 "$(count items)"
check "  and it starts past the row GraphQL already returned" "no" \
    "$(test "$(field items.0.id)" = "$GQL_FIRST" && echo yes || echo no)"

echo
echo "== the console and the shape bounds"
check "GET /graphql serves the console" 200 "$(call GET /graphql '' '' '')"
contains "  pinned, hash-checked assets" 'integrity="sha384-' "$BODY"
contains "  not the library page" "graphiql@3.8.3" "$BODY"
# Same three refusals, over a socket, on both templates: an extractor is wired at boot, so a
# test that builds the router by hand could pass while the process nobody starts refused nothing.
check "a body that is not JSON is the kit urn on the document door" 400 \
    "$(call POST /graphql "$WRITER" '' '{oops')"
contains "  as a problem document" "application/problem+json" "$HEADERS"
contains "  carrying the urn REST already sent" "urn:kit:error:body-invalid" "$BODY"
check "a JSON scalar is not a document either" 400 "$(call POST /graphql "$WRITER" '' '42')"
check "  and the answer is the same refusal" "urn:kit:error:body-invalid" "$(field type)"

BIG="$(mktemp)"
printf '{"query":"__typename","variables":{"pad":"' >"$BIG"
head -c 3000000 /dev/zero | tr '\0' 'x' >>"$BIG"
printf '"}}' >>"$BIG"
check "three megabytes are refused, not buffered" 413 \
    "$(call POST /graphql "$WRITER" '' '' -H 'Content-Type: application/json' \
        --data-binary "@$BIG")"
check "  with the same problem document" "urn:kit:error:body-too-large" "$(field type)"
check "  and axum's plain text is gone" "no" \
    "$(grep -qi 'text/plain' "$HEADERS" && echo yes || echo no)"
rm -f "$BIG"

stop
echo
echo "== boot: the shape bounds a document cannot walk past"
DEEP='{"query":"{ samples { items { id } } }"}'
WIDE='{"query":"{ samples(limit: 3) { items { a: id b: id c: id d: id e: id f: id } } }"}'
start KIT_GRAPHQL_MAX_DEPTH=2 KIT_GRAPHQL_MAX_COMPLEXITY=200 || {
    echo "  FAIL refused to boot"; sed 's/^/       /' "$LOG"; exit 1
}
check "  depth=2 refuses the deepest page" "Query is nested too deep." \
    "$(gql "$WRITER" '' "$DEEP" >/dev/null; field errors.0.message)"
check "  and says nothing else beside it" "" "$(field errors.0.extensions.code)"
start KIT_GRAPHQL_MAX_DEPTH=5 KIT_GRAPHQL_MAX_COMPLEXITY=6 || {
    echo "  FAIL refused to boot"; sed 's/^/       /' "$LOG"; exit 1
}
check "  complexity=6 refuses an aliased fan-out" "Query is too complex." \
    "$(gql "$WRITER" '' "$WIDE" >/dev/null; field errors.0.message)"
check "  and admits the same page read once" "" \
    "$(gql "$WRITER" '' '{"query":"{ samples(limit: 3) { items { a: id } } }"}' >/dev/null; field errors)"
stop

echo
echo "== boot: a blank KIT_GRAPHQL_MAX_DEPTH falls back instead of refusing"
start KIT_GRAPHQL_MAX_DEPTH= || { echo "  FAIL refused to boot"; sed 's/^/       /' "$LOG"; exit 1; }
check "the shipped depth admits the page" "" \
    "$(gql "$WRITER" '' "$DEEP" >/dev/null; field errors)"
stop

echo
echo "== boot: staging"
start KIT_APP_ENV=staging KIT_DEV_JWT_SECRET= || {
    echo "  FAIL refused to boot"; sed 's/^/       /' "$LOG"; exit 1
}
check "the console is not served" 404 "$(call GET /graphql '' '' '')"
check "  as a problem document" "application/problem+json" "$(header_value Content-Type)"
check "a document without a token is still a 401" 401 "$(gql '' '' '{"query":"{ __typename }"}')"
stop

echo
echo "== boot: staging still carrying the template cursor secret"
start KIT_APP_ENV=staging KIT_DEV_JWT_SECRET= KIT_CURSOR_SECRET="$TEMPLATE_CURSOR"
REFUSED=$?
check "the process refused to start" 1 "$REFUSED"
contains "  and said why" "KIT_CURSOR_SECRET" "$LOG"

echo
echo "== gateway: the shipped nginx.conf parses, and liveness is all it publishes"
if ! command -v docker >/dev/null 2>&1; then
    echo "  skip docker is not installed"
elif ! docker info >/dev/null 2>&1; then
    echo "  skip the docker daemon is not reachable"
else
    # The config is copied into the container, not bind mounted: Git Bash mangles a `-v` path
    # into a host directory named `nginx.conf;C`, and nginx then tests its own image default —
    # a green line about a file nobody read.
    docker rm -f kit-smoke-upstream kit-smoke-gateway >/dev/null 2>&1
    docker network rm kit-smoke-gw >/dev/null 2>&1
    if docker network create kit-smoke-gw >"$LOG" 2>&1 &&
        docker run -d --name kit-smoke-upstream --network kit-smoke-gw --network-alias api \
            nginx:1.27-alpine sh -c 'echo "server { listen 8080; location / { return 200 \$request_uri; } }" >/etc/nginx/conf.d/default.conf && nginx -g "daemon off;"' \
            >>"$LOG" 2>&1 &&
        docker run -d --name kit-smoke-gateway --network kit-smoke-gw nginx:1.27-alpine \
            >>"$LOG" 2>&1 &&
        docker cp "$ROOT/deploy/compose/nginx.conf" \
            kit-smoke-gateway:/etc/nginx/conf.d/default.conf >>"$LOG" 2>&1 &&
        docker exec kit-smoke-gateway sh -c 'nginx -t && nginx -s reload' >>"$LOG" 2>&1; then
        echo "  ok   nginx accepted deploy/compose/nginx.conf"
        PASS=$((PASS + 1))
        sleep 1
        # The upstream answers with the path it was handed, which is the only fact a rewrite
        # can get wrong and the one no `nginx -t` will ever notice.
        received() {
            docker exec kit-smoke-gateway sh -c \
                "wget -q -O - -T 3 http://127.0.0.1:8080$1" 2>/dev/null
        }
        check "the gateway publishes liveness" "/health/live" \
            "$(received /api/template/health/live)"
        check "  a readiness probe lands in the authenticated prefix instead" \
            "/template/health/ready" "$(received /api/template/health/ready)"
        check "  the document door arrives whole" "/graphql" "$(received /graphql)"
    else
        echo "  FAIL the gateway would not boot with the shipped config:"
        sed 's/^/       /' "$LOG"
        FAIL=$((FAIL + 1))
    fi
    docker rm -f kit-smoke-upstream kit-smoke-gateway >/dev/null 2>&1
    docker network rm kit-smoke-gw >/dev/null 2>&1
fi

printf '\n%s checks passed, %s failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
