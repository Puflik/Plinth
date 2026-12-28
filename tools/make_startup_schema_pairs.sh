#!/usr/bin/env bash
# Build only from core with Rust 1.98.1; output must be a NEW directory.
set -euo pipefail
repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
[[ $# == 1 ]] || { echo "usage: $0 NEW_OUTPUT_DIRECTORY" >&2; exit 2; }
out=$(realpath -m -- "$1")
[[ ! -e "$out" ]] || { echo "output already exists: $out" >&2; exit 2; }
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
stage=$(mktemp -d "${TMPDIR:-/tmp}/plinth-schema-maker.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT
cd "$repo/core"
cargo +1.98.1 rustc --locked --offline --lib -p plinth-ffi --message-format=json --crate-type rlib > "$stage/artifacts.jsonl"
python3 - "$stage/artifacts.jsonl" "$stage/artifacts.env" <<'PYART'
import json, shlex, sys
wanted = {"plinth_ffi", "plinth_sync", "plinth_library", "plinth_types"}
found = {}
for line in open(sys.argv[1]):
    item = json.loads(line)
    name = item.get("target", {}).get("name")
    if item.get("reason") == "compiler-artifact" and name in wanted:
        paths = [p for p in item["filenames"] if p.endswith(".rlib")]
        if len(paths) != 1:
            raise SystemExit(f"expected one exact rlib for {name}: {item['filenames']}")
        found[name] = paths[0]
if set(found) != wanted:
    raise SystemExit(f"missing compiler artifacts: {wanted - set(found)}")
with open(sys.argv[2], "w") as f:
    for name in sorted(found):
        f.write(name + "=" + shlex.quote(found[name]) + "\n")
PYART
source "$stage/artifacts.env"
rustc +1.98.1 --edition=2024 "$repo/tools/journal_ffi_fixture_seed.rs" -L "dependency=$(dirname "$plinth_sync")" --extern "plinth_ffi=$plinth_ffi" --extern "plinth_sync=$plinth_sync" --extern "plinth_library=$plinth_library" --extern "plinth_types=$plinth_types" -o "$stage/seed-driver"
"$stage/seed-driver" "$stage/seed"
cargo +1.98.1 run --locked --offline -p plinth-library --example make_startup_schema_pairs -- "$stage/seed" "$repo/core/library/tests/fixtures/db" "$out"
{
    rustc +1.98.1 --version
    cargo +1.98.1 --version
    cat "$stage/artifacts.env"
    printf '%s\n' "cargo +1.98.1 rustc --locked --offline --lib -p plinth-ffi --message-format=json --crate-type rlib"
    printf 'rustc +1.98.1 --edition=2024 %q -L dependency=%q --extern plinth_ffi=%q --extern plinth_sync=%q --extern plinth_library=%q --extern plinth_types=%q -o %q\n' "$repo/tools/journal_ffi_fixture_seed.rs" "$(dirname "$plinth_sync")" "$plinth_ffi" "$plinth_sync" "$plinth_library" "$plinth_types" "$stage/seed-driver"
    printf '%q %q\n' "$stage/seed-driver" "$stage/seed"
    printf 'cargo +1.98.1 run --locked --offline -p plinth-library --example make_startup_schema_pairs -- %q %q %q\n' "$stage/seed" "$repo/core/library/tests/fixtures/db" "$out"
} > "$out/build-artifacts.txt"
python3 - "$out/build-artifacts.txt" "$repo" "$stage" "$out" <<'PYNORMALIZE'
from pathlib import Path
import sys
p=Path(sys.argv[1])
s=p.read_text().replace(sys.argv[3], '${STAGE}').replace(sys.argv[4], '${OUTPUT}').replace(sys.argv[2], '${REPO}')
p.write_text(s)
PYNORMALIZE
(cd "$repo" && sha256sum core/library/tests/fixtures/db/v{1,2,3,4}.db) > "$out/input-sha256.txt"
