#!/usr/bin/env bash
set -euo pipefail

root=${1:-target/criterion}
baseline=${2:-main}
current=${3:-pr}
threshold=${4:-10}

command -v jq >/dev/null || { echo "jq is required" >&2; exit 2; }

found=0
failed=0
while IFS= read -r current_file; do
  id_dir=${current_file%/$current/estimates.json}
  base_file="$id_dir/$baseline/estimates.json"
  [ -f "$base_file" ] || continue
  found=$((found + 1))
  base=$(jq -r '.median.point_estimate' "$base_file")
  value=$(jq -r '.median.point_estimate' "$current_file")
  change=$(awk -v b="$base" -v c="$value" 'BEGIN { printf "%.1f", (c - b) / b * 100 }')
  printf '%-32s %12.1f -> %12.1f ns  %+6.1f%%\n' "${id_dir#$root/}" "$base" "$value" "$change"
  if awk -v c="$change" -v t="$threshold" 'BEGIN { exit !(c > t) }'; then
    failed=$((failed + 1))
  fi
done < <(find "$root" -type f -path "*/$current/estimates.json" | sort)

if [ "$found" -eq 0 ]; then
  echo "no comparable benchmarks found in $root" >&2
  exit 2
fi
if [ "$failed" -gt 0 ]; then
  echo "$failed benchmark(s) regressed by more than $threshold%" >&2
  exit 1
fi
echo "all benchmarks within $threshold%"
