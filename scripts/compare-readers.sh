#!/usr/bin/env bash
set -euo pipefail

usage() {
  echo "usage: compare-readers.sh <swiftleaf.csv> <readers.tsv> <output.csv>" >&2
  echo "readers.tsv columns: reader<TAB>version<TAB>cold_start_ms<TAB>first_page_ms<TAB>note" >&2
}

[ $# -eq 3 ] || { usage; exit 2; }
swiftleaf_csv=$1
readers_tsv=$2
output=$3

[ -f "$swiftleaf_csv" ] || { echo "missing $swiftleaf_csv" >&2; exit 2; }
[ -f "$readers_tsv" ] || { echo "missing $readers_tsv" >&2; exit 2; }

{
  echo "reader,version,cold_start_ms,first_page_ms,source,note"
  awk -F, 'NR > 1 && $2 == "open" { open = $3 / 1000 } NR > 1 && $2 == "render_page_0" { render = $3 / 1000 } END { printf "Swiftleaf,%s,%.1f,%.1f,bench example,debug or release build as invoked\n", "0.1.0", open, render }' "$swiftleaf_csv"
  awk -F '\t' '
    /^[[:space:]]*(#|$)/ { next }
    /^reader[[:space:]]/ { next }
    {
      note = $5
      gsub(/,/, ";", note)
      gsub(/\r/, "", note)
      if ($3 == "NA" || $4 == "NA") note = "incomplete " note
      printf "%s,%s,%s,%s,manual,%s\n", $1, $2, $3, $4, note
    }
  ' "$readers_tsv"
} > "$output"
echo "wrote $output"
