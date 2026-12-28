#!/usr/bin/env bash
# Runs `scripts/publish.sh package` in a scratch tree with stub cargo and curl. Like the real
# cargo, the stub refuses a library whose new data crates are neither on the index nor in the
# same call.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
WORK=$(mktemp -d "${TMPDIR:-/tmp}/publish-package.XXXXXX")
trap 'rm -rf "$WORK"' EXIT

TREE="$WORK/tree"
mkdir -p "$WORK/bin" "$TREE/scripts"
cp "$ROOT/scripts/publish.sh" "$TREE/scripts/"
: >"$TREE/Cargo.toml"

cat >"$WORK/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "$1" in
    metadata)
        printf '{"target_directory":"%s","packages":[' "$STUB_TARGET"
        printf '{"name":"%s","version":"2.0.0","publish":null},' "$PHONEMES" "$DICT"
        printf '{"name":"%s","version":"2.0.0","publish":null}]}\n' "$LIBRARY" ;;
    package)
        args=" $* "
        for data in "$PHONEMES" "$DICT"; do
            if [[ "$args" == *" -p $LIBRARY "* && "$args $STUB_LIVE " != *" $data "* ]]; then
                echo "error: failed to select a version for the requirement \`$data = \"^2.0.0\"\`" >&2
                exit 101
            fi
        done
        echo "$*" >>"$PACKAGE_LOG"
        mkdir -p "$STUB_TARGET/package"
        while [ $# -gt 0 ]; do
            if [ "$1" = -p ]; then
                shift
                size=100
                [ "$1" != "$STUB_LARGE" ] || size=$((${MAX_CRATE_BYTES:-10485760} + 1))
                [ "$1" = "$STUB_MISSING" ] \
                    || head -c "$size" /dev/zero >"$STUB_TARGET/package/$1-2.0.0.crate"
            fi
            shift
        done ;;
esac
STUB
cat >"$WORK/bin/curl" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
out="" url=""
while [ $# -gt 0 ]; do
    case "$1" in -o) out=$2; shift ;; http*) url=$1 ;; esac
    shift
done
if [[ " $STUB_LIVE " == *" ${url##*/} "* ]]; then echo '{"vers":"2.0.0"}' >"$out"; echo 200
else : >"$out"; echo 404; fi
STUB
chmod +x "$WORK/bin/cargo" "$WORK/bin/curl"

export PHONEMES=espeak-ng-oxide-data-phonemes DICT=espeak-ng-oxide-data-dict-en
export LIBRARY=espeak-ng-oxide PACKAGE_LOG="$WORK/package.log" STUB_TARGET="$TREE/target"
export MAX_CRATE_BYTES=1000 STUB_LIVE="" STUB_LARGE="" STUB_MISSING=""
unset CARGO_TARGET_DIR

run() {
    rc=0
    rm -rf "$STUB_TARGET"
    : >"$PACKAGE_LOG"
    PATH="$WORK/bin:$PATH" bash "$TREE/scripts/publish.sh" package --yes --allow-dirty \
        --skip-data-check "$@" >"$WORK/out.log" 2>&1 || rc=$?
}

failed=0
fail() { echo "FAIL: $*" >&2; sed 's/^/    /' "$WORK/out.log" >&2; failed=1; }
expect_rc() { [ "$rc" -eq "$2" ] || fail "$1: exit $rc, want $2"; }
expect_message() { grep -qF -- "$2" "$WORK/out.log" || fail "$1: no '$2' in the output"; }
expect_call() { [ "$(cat "$PACKAGE_LOG")" = "$2" ] || fail "$1: cargo got '$(cat "$PACKAGE_LOG")'"; }

run
expect_rc "a new version of every crate" 0
expect_message "a new version of every crate" "all crates package cleanly"
expect_call "a new version of every crate" "package -p $PHONEMES -p $DICT -p $LIBRARY --allow-dirty"

STUB_LIVE="$PHONEMES $DICT"
run
expect_rc "only the library is left" 0
expect_call "only the library is left" "package -p $LIBRARY --allow-dirty"
STUB_LIVE=""

run --only '^espeak-ng-oxide$'
expect_rc "cargo package fails" 1
expect_message "cargo package fails" "failed to select a version"
expect_message "cargo package fails" "cargo package failed"

for STUB_LARGE in "$PHONEMES" "$LIBRARY"; do
    run
    expect_rc "$STUB_LARGE over the limit" 1
    expect_message "$STUB_LARGE over the limit" "$STUB_LARGE 2.0.0 packages to"
    expect_message "$STUB_LARGE over the limit" "1 crate(s) failed the size check"
done

unset MAX_CRATE_BYTES
run
expect_rc "one byte over the crates.io limit" 1
expect_message "one byte over the crates.io limit" "over the 10.00 MB crates.io limit"
export MAX_CRATE_BYTES=1000
STUB_LARGE=""

STUB_MISSING=$PHONEMES
run
expect_rc "cargo leaves no crate file" 1
expect_message "cargo leaves no crate file" "so its size is unknown"
STUB_MISSING=""

STUB_TARGET="$WORK/other-target"
run
expect_rc "cargo has another target directory" 0
expect_message "cargo has another target directory" "all crates package cleanly"

echo '[patch.crates-io]' >"$TREE/Cargo.toml"
run
expect_rc "a preflight check fails" 1
expect_message "a preflight check fails" "1 preflight check(s) failed; refusing to package"
expect_call "a preflight check fails" ""

[ "$failed" -eq 0 ] || exit 1
echo "publish package: ok"
