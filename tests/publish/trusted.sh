#!/usr/bin/env bash
# Runs copies of scripts/publish.sh against stub cargo and curl and checks the
# Trusted Publishing login: which token each upload uses, when it is renewed, and
# that nothing is uploaded when the login fails or a crate does not exist yet.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
WORK=$(mktemp -d "${TMPDIR:-/tmp}/publish-trusted.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/bin"

cat >"$WORK/bin/cargo" <<'STUB'
#!/bin/sh
case "$1" in
    metadata) echo '{"packages":[
        {"name":"espeak-ng-oxide-data-phonemes","version":"1.0.0","publish":null},
        {"name":"espeak-ng-oxide","version":"1.0.0","publish":null}]}' ;;
    test) echo "${ACTIONS_ID_TOKEN_REQUEST_URL:-}${ACTIONS_ID_TOKEN_REQUEST_TOKEN:-}" >>"$STUB_DIR/identity" ;;
    publish) echo "$3 $CARGO_REGISTRY_TOKEN" >>"$STUB_DIR/uploads"
        echo "$*" >>"$STUB_DIR/publish-calls"
        echo "${ACTIONS_ID_TOKEN_REQUEST_URL:-}${ACTIONS_ID_TOKEN_REQUEST_TOKEN:-}" >>"$STUB_DIR/identity"
        if [ -n "$STUB_FAIL_UPLOAD" ]; then echo "error: crate is invalid"; exit 101; fi
        if [ -n "$STUB_RATE_LIMIT" ] && [ ! -e "$STUB_DIR/limited" ]; then
            touch "$STUB_DIR/limited"
            python3 -c 'import email.utils, time
print("429: try again after", email.utils.formatdate(time.time() + 1, usegmt=True))'
            exit 101
        fi
        touch "$STUB_DIR/live-$3" ;;
esac
STUB
cat >"$WORK/bin/curl" <<'STUB'
#!/bin/sh
out=/dev/stdout; url=""; method=GET; stdin=""
while [ $# -gt 0 ]; do
    case "$1" in
        -o) out=$2; shift ;;
        -X) method=$2; shift ;;
        -H) [ "$2" != @- ] || stdin=$(cat); shift ;;
        --data) method=POST; stdin=$(cat); shift ;;
        http*) url=$1 ;;
    esac
    shift
done
next() { echo x >>"$STUB_DIR/$1"; wc -l <"$STUB_DIR/$1" | tr -d ' '; }
case "$method $url" in
    "GET https://oidc.test/?v=1&audience=crates.io")
        [ "$stdin" = "Authorization: bearer request-secret" ] || exit 22
        jwt=$(next jwts)
        if [ "$jwt" -eq 1 ] && [ -n "$STUB_FIRST_IDENTITY" ]; then echo "$STUB_FIRST_IDENTITY"; exit "$STUB_FIRST_EXIT"; fi
        printf '{"value":"jwt-%s"}' "$jwt" ;;
    "POST https://crates.io/api/v1/trusted_publishing/tokens")
        exchange=$(next exchanges)
        case " $STUB_REFUSED " in
            *" $exchange "*) echo '{"errors":[{"detail":"no config found"}]}'; exit 22 ;;
        esac
        printf '%s\n' "$stdin" >>"$STUB_DIR/bodies"
        token=$(next tokens)
        if [ "$token" -eq 1 ] && [ -n "$STUB_FIRST_TOKEN" ]; then echo "$STUB_FIRST_TOKEN"; exit "$STUB_FIRST_EXIT"; fi
        printf '{"token":"tp-%s"}' "$token" ;;
    "DELETE https://crates.io/api/v1/trusted_publishing/tokens")
        case "$stdin" in "Authorization: Bearer "*) ;; *) exit 22 ;; esac
        [ -z "$STUB_REVOKE_FAILS" ] || exit 22
        printf '%s\n' "${stdin##* }" >>"$STUB_DIR/revoked" ;;
    "GET https://index.crates.io/"*)
        if [ -e "$STUB_DIR/live-${url##*/}" ]; then echo '{"vers":"1.0.0"}' >"$out"; echo 200
        elif [ -n "$STUB_NEW_CRATES" ]; then : >"$out"; echo 404
        else echo '{"vers":"0.9.0"}' >"$out"; echo 200; fi ;;
    *) echo "unexpected request: $method $url" >&2; exit 1 ;;
esac
STUB
chmod +x "$WORK/bin/cargo" "$WORK/bin/curl"

failed=0
fail() { echo "FAIL: $CASE: $*" >&2; sed 's/^/    /' "$DIR/out.log" >&2; failed=1; }

SCRIPT_ARGS=()   # extra publish.sh arguments for run

# run WANT_RC ENV... - publishes both crates from a job that may ask GitHub for an identity token.
run() {
    local want=$1 rc=0
    shift
    mkdir -p "$DIR/tree/scripts" "$DIR/stub"
    cp "$ROOT/scripts/publish.sh" "$DIR/tree/scripts/"
    : >"$DIR/tree/Cargo.toml"
    env -u CARGO_REGISTRY_TOKEN PATH="$WORK/bin:$PATH" CARGO_HOME="$DIR" STUB_DIR="$DIR/stub" \
        STUB_REFUSED="" STUB_FIRST_IDENTITY="" STUB_FIRST_TOKEN="" STUB_FIRST_EXIT=0 \
        STUB_REVOKE_FAILS="" STUB_NEW_CRATES="" STUB_RATE_LIMIT="" STUB_FAIL_UPLOAD="" \
        STATE_FILE="$DIR/state.tsv" INDEX_TIMEOUT=1 TOKEN_RETRY_SECS=0 \
        ACTIONS_ID_TOKEN_REQUEST_URL="https://oidc.test/?v=1" \
        ACTIONS_ID_TOKEN_REQUEST_TOKEN=request-secret "$@" \
        bash "$DIR/tree/scripts/publish.sh" publish --yes --allow-dirty --no-verify \
        ${SCRIPT_ARGS[@]+"${SCRIPT_ARGS[@]}"} >"$DIR/out.log" 2>&1 || rc=$?
    [ "$rc" -eq "$want" ] || fail "exit $rc, want $want"
}

# expect_file FILE LINES... - the stub's FILE holds exactly LINES; "" also matches no file.
expect_file() {
    local file="$DIR/stub/$1" name=$1 want got
    shift
    want=$(printf '%s\n' "$@")
    got=$(cat "$file" 2>/dev/null || true)
    [ "$got" = "$want" ] || fail "$name: got '$got', want '$want'"
}

expect_output() { grep -qF "$1" "$DIR/out.log" || fail "'$1' is not shown"; }

case_login() {
    run 0
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1" "espeak-ng-oxide tp-1"
    expect_file publish-calls \
        "publish -p espeak-ng-oxide-data-phonemes --locked --allow-dirty --no-verify" \
        "publish -p espeak-ng-oxide --locked --allow-dirty --no-verify"
    expect_file bodies '{"jwt":"jwt-1"}'
    expect_file revoked tp-1
    expect_file identity ""
    if [ "$(grep 'tp-1' "$DIR/out.log")" != '::add-mask::tp-1' ]; then
        fail "the token is printed outside its mask command"
    fi
    if grep -rq 'tp-1' "$DIR/tree/target/publish-logs"; then fail "the token is in the log file"; fi
}

case_renewal() {
    run 0 TOKEN_REFRESH_SECS=0
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1" "espeak-ng-oxide tp-2"
    expect_file bodies '{"jwt":"jwt-1"}' '{"jwt":"jwt-2"}'
    expect_file revoked tp-1 tp-2
}

case_renewal_after_pacing() {
    run 0 TOKEN_REFRESH_SECS=6 EXISTING_BURST=1 EXISTING_RATE=10
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1" "espeak-ng-oxide tp-2"
}

case_renewal_after_rate_limit() {
    run 0 TOKEN_REFRESH_SECS=5 STUB_RATE_LIMIT=1
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1" \
        "espeak-ng-oxide-data-phonemes tp-2" "espeak-ng-oxide tp-2"
}

case_refused_renewal() {
    run 0 TOKEN_REFRESH_SECS=0 STUB_REFUSED="2 3 4"
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1" "espeak-ng-oxide tp-1"
    expect_file revoked tp-1
    expect_output "keeping the current crates.io token"
}

case_refused_renewal_of_old_token() {
    run 1 TOKEN_REFRESH_SECS=0 VERIFY_MARGIN_SECS=1800 STUB_REFUSED="2 3 4"
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1"
    expect_file revoked tp-1
    expect_output "Trusted Publishing gave no crates.io token"
}

case_refused_renewal_without_upload_time() {
    run 1 TOKEN_REFRESH_SECS=0 VERIFY_MARGIN_SECS=0 TOKEN_UPLOAD_SECS=1800 STUB_REFUSED="2 3 4"
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1"
    expect_file revoked tp-1
    expect_output "Trusted Publishing gave no crates.io token"
}

case_deferred_renewal() {
    SCRIPT_ARGS=(--max-runtime 50)
    run 0 TOKEN_REFRESH_SECS=0 STUB_REFUSED=2 TOKEN_RETRY_SECS=60 VERIFY_MARGIN_SECS=0
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1" "espeak-ng-oxide tp-1"
    expect_file exchanges x x
    expect_file revoked tp-1
}

case_deferred_renewal_of_old_token() {
    SCRIPT_ARGS=(--max-runtime 1850)
    run 75 TOKEN_REFRESH_SECS=0 STUB_REFUSED=2 TOKEN_RETRY_SECS=60 VERIFY_MARGIN_SECS=1800
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1"
    expect_file exchanges x x
    expect_file revoked tp-1
}

case_two_refusals() {
    run 0 STUB_REFUSED="1 2"
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1" "espeak-ng-oxide tp-1"
    expect_file bodies '{"jwt":"jwt-3"}'
}

case_refused() {
    run 1 STUB_REFUSED="1 2 3"
    expect_file uploads ""
    expect_file exchanges x x x
    expect_output "no config found"
    expect_output "Trusted Publishing gave no crates.io token"
}

case_refused_near_deadline() {
    SCRIPT_ARGS=(--max-runtime 50)
    run 75 STUB_REFUSED=1 TOKEN_RETRY_SECS=30 VERIFY_MARGIN_SECS=0
    expect_file uploads ""
    expect_file exchanges x
}

case_deferred() {
    SCRIPT_ARGS=(--max-runtime 100)
    run 75 EXISTING_BURST=1 EXISTING_RATE=3600 VERIFY_MARGIN_SECS=0
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1"
    expect_file revoked tp-1
}

case_failed_upload() {
    run 1 STUB_FAIL_UPLOAD=1
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-1"
    expect_file revoked tp-1
}

case_failed_revocation() {
    run 0 STUB_REVOKE_FAILS=1
    expect_output "could not revoke the crates.io token"
}

case_no_identity() {
    run 0 STUB_FIRST_IDENTITY="{}" STUB_FIRST_EXIT=22
    expect_file bodies '{"jwt":"jwt-2"}'
    expect_output "GitHub gave no identity token"
}

case_empty_identity() {
    run 0 STUB_FIRST_IDENTITY='{"value":""}'
    expect_file bodies '{"jwt":"jwt-2"}'
}

case_null_token() {
    run 0 STUB_FIRST_TOKEN='{"token":null}'
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-2" "espeak-ng-oxide tp-2"
    expect_file revoked tp-2
    expect_output "crates.io sent no usable token"
}

case_numeric_token() {
    run 0 STUB_FIRST_TOKEN='{"token":1}'
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-2" "espeak-ng-oxide tp-2"
    expect_output "crates.io sent no usable token"
}

case_preflight_tests() {
    SCRIPT_ARGS=(--test --only phonemes)
    run 0
    expect_file identity "" ""
    [ "$(wc -l <"$DIR/stub/identity")" -eq 2 ] || fail "cargo did not run both the test and the upload"
}

case_cut_off_response() {
    run 0 STUB_FIRST_TOKEN='{"token":"tp-1"}' STUB_FIRST_EXIT=18
    expect_file uploads "espeak-ng-oxide-data-phonemes tp-2" "espeak-ng-oxide tp-2"
    if grep -rq 'tp-1' "$DIR/out.log" "$DIR/tree/target/publish-logs"; then
        fail "the token of a cut-off response is printed"
    fi
}

case_new_crate() {
    run 1 STUB_NEW_CRATES=1
    expect_file uploads ""
    expect_output "Trusted Publishing cannot create a crate"
}

case_own_token() {
    run 0 CARGO_REGISTRY_TOKEN=manual
    expect_file uploads "espeak-ng-oxide-data-phonemes manual" "espeak-ng-oxide manual"
    expect_file jwts ""
    expect_file revoked ""
}

pids=()
for CASE in login renewal renewal_after_pacing renewal_after_rate_limit refused_renewal \
    refused_renewal_of_old_token refused_renewal_without_upload_time deferred_renewal deferred_renewal_of_old_token two_refusals \
    refused refused_near_deadline deferred failed_upload failed_revocation no_identity \
    empty_identity null_token numeric_token preflight_tests cut_off_response new_crate \
    own_token; do
    DIR="$WORK/$CASE"
    ("case_$CASE"; exit "$failed") &
    pids+=("$!")
done
for pid in "${pids[@]}"; do wait "$pid" || failed=1; done

[ "$failed" -eq 0 ] || exit 1
echo "publish trusted: ok"
