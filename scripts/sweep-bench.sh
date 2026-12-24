#!/usr/bin/env bash
# Sweep benchmark pipeline: run benchmarks, save CSV, generate plots.
#
# Usage:
#   ./scripts/sweep-bench.sh                      # full run (new dated run dir)
#   ./scripts/sweep-bench.sh --max-n 1000000      # cap N range
#   ./scripts/sweep-bench.sh --op insert          # one operation only
#   ./scripts/sweep-bench.sh --design-set all     # full design matrix
#   ./scripts/sweep-bench.sh --plot-only          # re-plot from latest CSV
#
# Storage:
#   A benchmark run writes into bench-results/runs/<ts>-<sha>/ unless
#   BENCH_RUN_DIR is exported (in which case it appends to that dir — used by
#   bench-overnight.sh to bundle multiple benches into one run).
#   --plot-only uses BENCH_RUN_DIR, then latest if it contains the sweep CSV,
#   otherwise the newest matching dated run. It only writes plots.
#
#     bench-results/
#     ├── runs/2026-06-01-220000-c137aee/
#     │   ├── sweep.csv
#     │   ├── plots/{insert,lookup_hit,...}.png
#     │   ├── stdout.sweep.log
#     │   └── meta.json
#     ├── latest -> runs/<...>           (most recent standalone or curated run)
#     └── (older flat files left as historical)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
RESULTS_DIR="$PROJECT_DIR/bench-results"

# Check for --plot-only flag
PLOT_ONLY=false
SWEEP_ARGS=()
for arg in "$@"; do
    if [[ "$arg" == "--plot-only" ]]; then
        PLOT_ONLY=true
    else
        SWEEP_ARGS+=("$arg")
    fi
done

CSV_NAME=sweep.csv
if [[ "$PLOT_ONLY" == true ]]; then
    source "$SCRIPT_DIR/sweep-run-dir.sh"
    RUN_DIR=$(resolve_sweep_run_dir "$RESULTS_DIR" "$CSV_NAME")
else
    mkdir -p "$RESULTS_DIR/runs"
    if [[ -z "${BENCH_RUN_DIR:-}" ]]; then
        TIMESTAMP=$(date +%Y-%m-%d-%H%M%S)
        SHA=$(git -C "$PROJECT_DIR" rev-parse --short HEAD 2>/dev/null || echo "nogit")
        RUN_DIR="$RESULTS_DIR/runs/${TIMESTAMP}-${SHA}"
    else
        RUN_DIR="$BENCH_RUN_DIR"
    fi
fi
mkdir -p -- "$RUN_DIR/plots"

write_meta_once() {
    local meta="$RUN_DIR/meta.json"
    if [[ -f "$meta" ]]; then return; fi

    local sha dirty branch host kernel governor rustc avx512 avx2
    sha=$(git -C "$PROJECT_DIR" rev-parse HEAD 2>/dev/null || echo "nogit")
    dirty=$(git -C "$PROJECT_DIR" status --porcelain 2>/dev/null | wc -l)
    branch=$(git -C "$PROJECT_DIR" rev-parse --abbrev-ref HEAD 2>/dev/null || echo "")
    host=$(hostname)
    kernel=$(uname -r)
    governor=$(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor 2>/dev/null || echo "unknown")
    rustc=$( ( cd "$PROJECT_DIR" && direnv exec . rustc --version ) 2>/dev/null || echo "unknown")
    avx2=$(grep -c avx2 /proc/cpuinfo | head -1)
    avx512=$(grep -c avx512f /proc/cpuinfo | head -1)

    cat >"$meta" <<EOF
{
  "started":   "$(date -Iseconds)",
  "host":      "$host",
  "kernel":    "$kernel",
  "governor":  "$governor",
  "rustc":     "$rustc",
  "git_sha":   "$sha",
  "git_branch":"$branch",
  "git_dirty_files": $dirty,
  "cpu_avx2_cores":   $avx2,
  "cpu_avx512_cores": $avx512,
  "rustflags": "${RUSTFLAGS:-}"
}
EOF
}

CSV="$RUN_DIR/$CSV_NAME"
LOG="$RUN_DIR/stdout.sweep.log"

if [[ "$PLOT_ONLY" == false ]]; then
    write_meta_once
    echo "Run dir: $RUN_DIR"
    echo "Args:    ${SWEEP_ARGS[*]:-<none>}"
    echo "Running sweep benchmark..."

    # Record what we ran
    printf '%s\n' "${SWEEP_ARGS[@]:-}" >"$RUN_DIR/sweep.args"

    # Cargo bench writes informational lines to stderr; the CSV stream goes to
    # stdout. Tee both — stdout into the CSV, stderr into a sibling log — so the
    # raw cargo output stays reproducible.
    ( cd "$PROJECT_DIR" && direnv exec . cargo bench --bench sweep -- "${SWEEP_ARGS[@]}" ) 2>"$LOG" >"$CSV"

    ROWS=$(( $(wc -l < "$CSV") - 1 ))
    echo "Saved $ROWS data rows to $CSV"
else
    echo "Re-plotting from $CSV"
fi

# ── Generate plots ───────────────────────────────────────────────────────
echo "Generating plots..."
# Keep caller paths out of the gnuplot expression and its awk commands.
( CDPATH= cd -- "$RUN_DIR/." && nix shell nixpkgs#gnuplot -c gnuplot \
    -e "csv='$CSV_NAME'; outdir='plots'" "$SCRIPT_DIR/sweep-plot.gp" )

shopt -s nullglob
PNGS=("$RUN_DIR/plots/"*.png)
if (( ${#PNGS[@]} )); then
    echo "Plots:"
    printf '  %s\n' "${PNGS[@]}"
else
    echo "Warning: no plots generated"
fi

# Update latest pointer (only if we created the dir ourselves, to avoid the
# overnight wrapper repeatedly clobbering the symlink mid-run).
if [[ "$PLOT_ONLY" == false && -z "${BENCH_RUN_DIR:-}" ]]; then
    ln -sfn "runs/$(basename "$RUN_DIR")" "$RESULTS_DIR/latest"
fi
