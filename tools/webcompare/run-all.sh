#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 insideTheFlux
#
# Builds the web editor's side of every golden test from a RadioFoundry checkout, then runs the Rust tests against it.
# No radio, no radio image and no personal data are needed: the starting image is made up (make-base.mjs).
#
#   tools/webcompare/run-all.sh [PATH_TO_RADIOFOUNDRY_CHECKOUT]
#
# The checkout is also read from RFOUNDRY_DIR (default ~/rfoundry). Needs Node 18 or newer, Python 3.11 or newer, make and cargo.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
export RFOUNDRY_DIR="${1:-${RFOUNDRY_DIR:-$HOME/rfoundry}}"
if [ ! -f "$RFOUNDRY_DIR/site/static/js/codeplug/model.js" ]; then
  echo "No RadioFoundry checkout at $RFOUNDRY_DIR (set RFOUNDRY_DIR or pass the path)." >&2
  exit 2
fi
command -v node >/dev/null || { echo "node is needed" >&2; exit 2; }
command -v python3 >/dev/null || { echo "python3 is needed" >&2; exit 2; }

out="${WEBCOMPARE_OUT:-$(mktemp -d)}"
mkdir -p "$out"
echo "web editor from: $RFOUNDRY_DIR"
echo "fixtures in:     $out"
cd "$here"

echo "-- starting image"
node make-base.mjs "$out/base.bin"

echo "-- decode, encode, exports"
node golden.mjs "$out/base.bin" "$out/golden.json" >/dev/null
node edit_js.mjs "$out/base.bin" "$out/edited.bin" >/dev/null
node csv6_js.mjs "$out/base.bin" "$out/csv" >/dev/null
node chirp_js.mjs "$out/base.bin" "$out/chirp.csv" >/dev/null
mkdir -p "$out/qdmr"
node qdmr_js.mjs "$out/base.bin" "$out/qdmr" >/dev/null

echo "-- settings area, modes, systems"
node edit_kv.mjs "$out/base.bin" "$out/kv" >/dev/null
node edit_modes.mjs "$out/base.bin" "$out/modes" >/dev/null
node chirp_img_js.mjs "$out/chirpimg" >/dev/null
node stock_tyt_js.mjs "$out/stocktyt" >/dev/null
node patch_js.mjs gen "$out/patch" >/dev/null
node edit_systems.mjs "$out/base.bin" "$out/sys" >/dev/null
node edit_t3.mjs "$out/base.bin" "$out/t3" >/dev/null

echo "-- DTMF and APRS (tables, CSV, qdmr)"
node edit_aprs.mjs "$out/base.bin" "$out/aprs" >/dev/null
node csv6_js.mjs "$out/aprs/aprs1.bin" "$out/aprs/csv" >/dev/null
mkdir -p "$out/aprs/qdmr"
cp fixtures/rich_aprs.yaml "$out/aprs/qdmr/rich.yaml"
node qdmr_aprs_js.mjs "$out/aprs/aprs1.bin" "$out/base.bin" "$out/aprs/qdmr" >/dev/null

echo "-- text in other encodings"
node decode_js.mjs "$out/decode.txt" >/dev/null

echo "-- what a file, a copy of a radio's memory and a backup hold"
python3 radios.py "$RFOUNDRY_DIR" > "$out/radios.json"
node detect_js.mjs "$out/detect" "$out/radios.json" >/dev/null

echo "-- what a saved file leaves out"
node saved_js.mjs "$out/saved" >/dev/null

echo "-- codeplugs of the OpenGD77 CPS (.g77)"
node g77_js.mjs "$out/g77" >/dev/null

echo "-- merges (a RadioFoundry that has them)"
node merge_js.mjs "$out/merge" "${MERGE_PAIRS:-400}" >/dev/null

echo "-- satellites"
node satellite_js.mjs "$out/sat" >/dev/null

echo "-- codeplug.bin for USB network mode"
node tftp_js.mjs "$out/base.bin" "$out/tftp" >/dev/null

echo "-- the zip of CSV tables"
node csvzip_js.mjs save "$out/base.bin" "$out/csvzip" >/dev/null

echo "-- delete, move, renumber"
node order_js.mjs "$out/aprs/aprs1.bin" "$out/order" >/dev/null

echo "-- ID database and RadioID"
node iddb_gold.mjs "$out/iddb" >/dev/null
node iddbc_gold.mjs "$out/iddbc" >/dev/null
node rid_gold.mjs "$out/rid" >/dev/null
node ridapi_gold.mjs "$out/ridapi" >/dev/null

echo "-- random edits (differential): ${DIFF_SEEDS:-3} seeds of ${DIFF_CASES:-100} cases"
node differential_prep.mjs "$out/base.bin" "$out/prepared.bin" >/dev/null
for seed in $(seq 1 "${DIFF_SEEDS:-3}"); do
  node differential_gen.mjs "$out/prepared.bin" "$out/fuzz$seed" "${DIFF_CASES:-100}" "$seed" >/dev/null
done

echo "-- the Rust tests"
cd "$repo"
RFCPS_IMAGE="$out/base.bin" \
RFCPS_GOLDEN="$out/golden.json" \
RFCPS_EDITED_JS="$out/edited.bin" \
RFCPS_CSV_DIR="$out/csv" \
RFCPS_CHIRP_CSV="$out/chirp.csv" \
RFCPS_QDMR_DIR="$out/qdmr" \
RFCPS_KV_DIR="$out/kv" \
RFCPS_MODES_DIR="$out/modes" \
RFCPS_CHIRPIMG_DIR="$out/chirpimg" \
RFCPS_STOCKTYT_DIR="$out/stocktyt" \
RFCPS_SYS_DIR="$out/sys" \
RFCPS_T3_DIR="$out/t3" \
RFCPS_APRS_DIR="$out/aprs" \
RFCPS_ORDER_DIR="$out/order" \
RFCPS_TFTP_DIR="$out/tftp" \
RFCPS_DECODE="$out/decode.txt" \
RFCPS_DETECT_DIR="$out/detect" \
RFCPS_RADIOS="$out/radios.json" \
RFCPS_SAVED_DIR="$out/saved" \
RFCPS_G77_DIR="$out/g77" \
RFCPS_MERGE_DIR="$out/merge" \
RFCPS_SAT_DIR="$out/sat" \
RFCPS_IDDB_DIR="$out/iddb" \
RFCPS_IDDBC_DIR="$out/iddbc" \
RFCPS_RID_DIR="$out/rid" \
  cargo test -p rfcps-core --test golden -- --nocapture --test-threads=1 2>&1 | tee "$out/golden.log" | grep -E "^test |test result|panicked|skipped" || true
RFCPS_RIDAPI_DIR="$out/ridapi" \
  cargo test -p rfcps radioid_api::tests::from_api_matches_the_web_editor -- --nocapture 2>&1 | tee "$out/app.log" | grep -E "^test |test result|panicked|skipped" || true

rm -f "$out/differential.log"
for seed in $(seq 1 "${DIFF_SEEDS:-3}"); do
  RFCPS_FUZZ_DIR="$out/fuzz$seed" \
    cargo test -p rfcps-core --test differential -- --nocapture 2>&1 | tee -a "$out/differential.log" | grep -E "^test |test result|mismatch|panicked" || true
done
RFCPS_IMAGE="$out/base.bin" \
  cargo test -p rfcps a_real_image_draws_on_every_tab 2>&1 | tee -a "$out/app.log" | grep -E "^test |test result|panicked" || true
RFCPS_PATCH_DIR="$out/patch" \
  cargo test -p rfcps-link --test lz4_spec 2>&1 | tee "$out/lz4.log" | grep -E "^test |test result" || true
RFCPS_SAT_DIR="$out/sat" \
  cargo test -p rfcps-link --test satellites the_requests -- --nocapture 2>&1 | tee -a "$out/lz4.log" | grep -E "^test |test result|panicked|skipped" || true
# the zip of CSV tables, each editor's opened by the other
RFCPS_IMAGE="$out/base.bin" RFCPS_CSVZIP_DIR="$out/csvzip" \
  cargo test -p rfcps the_zip_of_tables_works_in_both_editors -- --nocapture 2>&1 | tee -a "$out/app.log" | grep -E "^test |test result|panicked" || true
(cd "$here" && node csvzip_js.mjs open "$out/base.bin" "$out/csvzip") || { echo "SOME TESTS FAILED: the web editor does not open this editor's zip of CSV tables" >&2; exit 1; }
# a backup packed by the web installer's code
RFCPS_DETECT_DIR="$out/detect" \
  cargo test -p rfcps the_web_installers_backup_opens -- --nocapture 2>&1 | tee -a "$out/app.log" | grep -E "^test |test result|panicked" || true
# the patches made here, decoded by the web editor's decoder
(cd "$here" && node patch_js.mjs check "$out/patch") || { echo "SOME TESTS FAILED: the web editor's decoder does not take this editor's patches" >&2; exit 1; }

passed=$(cat "$out/golden.log" "$out/app.log" "$out/differential.log" "$out/lz4.log" | sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' | awk '{n+=$1} END {print n+0}')
if grep -q "FAILED\|panicked" "$out/golden.log" "$out/app.log" "$out/differential.log" "$out/lz4.log" || ! grep -q "test result: ok" "$out/golden.log" "$out/app.log" "$out/differential.log" "$out/lz4.log"; then
  echo "SOME TESTS FAILED: see the logs in $out (golden.log, app.log, differential.log, lz4.log)" >&2
  exit 1
fi
skipped=$(cat "$out/golden.log" "$out/app.log" "$out/differential.log" "$out/lz4.log" | grep -c "not set: skipped" || true)
echo "$((passed - skipped)) tests passed (golden tests against the web editor, ${DIFF_SEEDS:-3} x ${DIFF_CASES:-100} random-edit cases, and the LZ4 stream rules); ${skipped} skipped: the stock-backup import needs a stock DM-32UV backup of your own"
