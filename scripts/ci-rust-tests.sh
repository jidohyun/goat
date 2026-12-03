#!/usr/bin/env bash
# Rust test shards for CI (.github/workflows/ci.yml, job "Rust tests"). Measured on CI run 47138377133: the one Rust job
# spent 11m45s compiling test binaries and 9m15s running them, nearly all of it goat2-host. Each shard here compiles
# only its own test targets, so the runners split the compile as well as the run.
#
# Tests run under cargo-nextest (.config/nextest.toml, profile "ci"): the tests of all of a shard's binaries run in
# parallel, each in its own process, where cargo test ran the binaries one after another (goat2 run 47222786865: the
# core shard's 145 binaries took 168 s that way). nextest does not run doc tests, so the shards that ran them still
# run them with cargo test --doc.
# host-lib stays on cargo test: it is one binary, so nextest has no binaries to overlap and only adds a process start
# per test (branch run 47229123764: 87 s under nextest against 62 s under cargo test on goat2 run 47222786865).
#
# usage: scripts/ci-rust-tests.sh <shard> [--print]
#   core              goat2-contracts, goat2-memory, goat2-mesh, goat2-control, goat2-thread-store (all their
#                     targets, doc tests included)
#   host-crates       every goat2-host-* crate split out of goat2-host (all targets, doc tests included)
#   host-lib          goat2-host library unit tests
#   host-it-<i>-of-<n> goat2-host integration test targets, round robin over their sorted names (i = 1..n); shard 1
#                     also runs goat2-host's bin targets and doc tests
#   --print           print the cargo commands instead of running them
# Integration targets come from cargo metadata, so a new tests/*.rs or goat2-host-* crate lands in a shard by itself.
# Needs cargo-nextest (CI installs a pinned release; locally: https://nexte.st/docs/installation/pre-built-binaries/).
set -euo pipefail

SHARD=${1:-}
PRINT=${2:-}
[ -n "$SHARD" ] || { echo "usage: scripts/ci-rust-tests.sh <core|host-lib|host-it-<i>-of-<n>> [--print]" >&2; exit 2; }
cd "$(git rev-parse --show-toplevel)"

META=$(cargo metadata --format-version 1 --no-deps --locked)
# Prints one line per match: package names for "core" and "host-crates" (with "-doc": only those with doc tests),
# goat2-host test target names for "host-tests".
meta() {
  python3 -c '
import json, sys
meta = json.load(sys.stdin)
names = {p["name"] for p in meta["packages"]}
kind, _, doc = sys.argv[1].partition("-doc")
if kind == "core":
    core = ["goat2-contracts", "goat2-memory", "goat2-mesh", "goat2-control", "goat2-thread-store"]
    missing = [c for c in core if c not in names]
    if missing:
        sys.exit("core crate(s) missing from the workspace: " + " ".join(missing))
    picked = core
elif kind == "host-crates":
    picked = sorted(n for n in names if n.startswith("goat2-host-"))
    if not picked:
        sys.exit("no goat2-host-* crates in the workspace")
else:
    host = [p for p in meta["packages"] if p["name"] == "goat2-host"][0]
    print("\n".join(sorted(t["name"] for t in host["targets"] if "test" in t["kind"])))
    sys.exit(0)
if doc:
    # cargo test runs doc tests for a package whose library target has doctest = true (the default).
    by_name = {p["name"]: p for p in meta["packages"]}
    picked = [n for n in picked if any(t.get("doctest") for t in by_name[n]["targets"])]
print("\n".join(picked))
' "$1" <<<"$META"
}

NEXTEST="cargo nextest run --locked --profile ci --no-fail-fast --no-tests=fail"
DOCTEST="cargo test --locked --no-fail-fast --doc"
USES_NEXTEST=1
CMDS=()
case "$SHARD" in
  core|host-crates)
    # Command substitution (not < <(...)) so a failed lookup, e.g. a renamed core crate, stops the shard under set -e.
    names=$(meta "$SHARD")
    doc_names=$(meta "$SHARD-doc")
    args=(); doc_args=()
    while IFS= read -r c; do args+=(-p "$c"); done <<<"$names"
    while IFS= read -r c; do [ -n "$c" ] && doc_args+=(-p "$c"); done <<<"$doc_names"
    CMDS+=("$NEXTEST ${args[*]}")
    if [ "${#doc_args[@]}" -gt 0 ]; then
      CMDS+=("$DOCTEST ${doc_args[*]}")
    fi
    ;;
  host-lib)
    CMDS+=("cargo test --locked --no-fail-fast -p goat2-host --lib")
    USES_NEXTEST=
    ;;
  host-it-*-of-*)
    rest=${SHARD#host-it-}; i=${rest%%-of-*}; n=${rest#*-of-}
    case "$i$n" in *[!0-9]*|"") echo "bad shard: $SHARD" >&2; exit 2 ;; esac
    if [ "$i" -lt 1 ] || [ "$i" -gt "$n" ]; then echo "bad shard: $SHARD (i must be 1..n)" >&2; exit 2; fi
    names=$(meta host-tests)
    args=(); k=0
    while IFS= read -r t; do
      [ -n "$t" ] || continue
      [ $((k % n + 1)) -eq "$i" ] && args+=(--test "$t")
      k=$((k + 1))
    done <<<"$names"
    [ "$k" -gt 0 ] || { echo "goat2-host has no integration test targets" >&2; exit 1; }
    # Shard 1 runs goat2-host's bin targets in the same nextest run as its integration tests.
    [ "$i" -eq 1 ] && args+=(--bins)
    if [ "${#args[@]}" -gt 0 ]; then
      CMDS+=("$NEXTEST -p goat2-host ${args[*]}")
    fi
    if [ "$i" -eq 1 ]; then
      CMDS+=("$DOCTEST -p goat2-host")
    fi
    ;;
  *) echo "unknown shard: $SHARD" >&2; exit 2 ;;
esac

JUNIT=target/nextest/ci/junit.xml
if [ "$PRINT" != --print ] && [ -n "$USES_NEXTEST" ]; then
  cargo nextest --version >/dev/null 2>&1 || {
    echo "cargo-nextest is not installed (https://nexte.st/docs/installation/pre-built-binaries/)" >&2
    exit 1
  }
  rm -f "$JUNIT"
fi

rc=0
for cmd in "${CMDS[@]}"; do
  echo "+ $cmd"
  [ "$PRINT" = --print ] && continue
  # Crate and target names hold no spaces or globs, so word splitting rebuilds the argument list.
  # shellcheck disable=SC2086
  $cmd || rc=1
done

# The job page's summary: counts, failing tests and the slowest tests of this shard's nextest run.
if [ "$PRINT" != --print ] && [ -n "$USES_NEXTEST" ] && [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  python3 - "$JUNIT" "$SHARD" >>"$GITHUB_STEP_SUMMARY" <<'PY' || rc=1
import os, sys, xml.etree.ElementTree as ET
path, shard = sys.argv[1], sys.argv[2]
print(f"### Rust tests ({shard})\n")
if not os.path.exists(path):
    print(f"No JUnit report at {path}: nextest did not finish; see the job log.")
    sys.exit(0)
cases = []
for suite in ET.parse(path).getroot().iter("testsuite"):
    for case in suite.iter("testcase"):
        failed = case.find("failure") is not None or case.find("error") is not None
        cases.append((float(case.get("time") or 0), suite.get("name"), case.get("name"), failed))
failed = [c for c in cases if c[3]]
print(f"{len(cases)} tests run, {len(failed)} failed (nextest; ignored tests are not run, doc tests are in the job log).\n")
if failed:
    print("Failed:\n")
    for _, binary, name, _ in failed:
        print(f"- {binary} {name}")
    print()
print("| slowest tests | s |\n|---|---|")
for t, binary, name, _ in sorted(cases, reverse=True)[:10]:
    print(f"| {binary} {name} | {t:.1f} |")
PY
fi
exit "$rc"
