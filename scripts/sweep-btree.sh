#!/usr/bin/env bash
# Sorted-map sweep pipeline: run sweep_btree, save CSV, generate plots.
#
# Usage:
#   ./scripts/sweep-btree.sh                       # full run (new dated run dir)
#   ./scripts/sweep-btree.sh --max-n 1000000       # cap N range
#   ./scripts/sweep-btree.sh --op insert           # one operation only
#   ./scripts/sweep-btree.sh --plot-only           # re-plot from latest CSV
#
# Honours BENCH_RUN_DIR for bench-overnight.sh bundling and --plot-only.
# See the sweep-bench.sh header for run selection and storage layout.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
RESULTS_DIR="$PROJECT_DIR/bench-results"

PLOT_ONLY=false
SWEEP_ARGS=()
for arg in "$@"; do
    if [[ "$arg" == "--plot-only" ]]; then
        PLOT_ONLY=true
    else
        SWEEP_ARGS+=("$arg")
    fi
done

CSV_NAME=sweep-btree.csv
if [[ "$PLOT_ONLY" == true ]]; then
    source "$SCRIPT_DIR/sweep-run-dir.sh"
    RUN_DIR=$(resolve_sweep_run_dir "$RESULTS_DIR" "$CSV_NAME")
else
    mkdir -p "$RESULTS_DIR/runs"
    if [[ -z "${BENCH_RUN_DIR:-}" ]]; then
        TIMESTAMP=$(date +%Y-%m-%d-%H%M%S)
        SHA=$(git -C "$PROJECT_DIR" rev-parse --short HEAD 2>/dev/null || echo "nogit")
        RUN_DIR="$RESULTS_DIR/runs/${TIMESTAMP}-${SHA}-btree"
    else
        RUN_DIR="$BENCH_RUN_DIR"
    fi
fi
mkdir -p -- "$RUN_DIR/plots"

CSV="$RUN_DIR/$CSV_NAME"
LOG="$RUN_DIR/stdout.sweep-btree.log"

if [[ "$PLOT_ONLY" == false ]]; then
    echo "Run dir: $RUN_DIR"
    echo "Args:    ${SWEEP_ARGS[*]:-<none>}"
    echo "Running sweep_btree benchmark..."

    printf '%s\n' "${SWEEP_ARGS[@]:-}" >"$RUN_DIR/sweep-btree.args"
    ( cd "$PROJECT_DIR" && direnv exec . cargo bench --bench sweep_btree -- "${SWEEP_ARGS[@]}" ) 2>"$LOG" >"$CSV"

    ROWS=$(( $(wc -l < "$CSV") - 1 ))
    echo "Saved $ROWS data rows to $CSV"
else
    echo "Re-plotting from $CSV"
fi

echo "Generating plots..."
( CDPATH= cd -- "$RUN_DIR/." && nix shell nixpkgs#gnuplot -c gnuplot \
    -e "csv='$CSV_NAME'; outdir='plots'" "$SCRIPT_DIR/sweep-btree-plot.gp" )

shopt -s nullglob
PNGS=("$RUN_DIR/plots/"btree-*.png)
if (( ${#PNGS[@]} )); then
    echo "Plots:"
    printf '  %s\n' "${PNGS[@]}"
else
    echo "Warning: no plots generated"
fi

if [[ "$PLOT_ONLY" == false && -z "${BENCH_RUN_DIR:-}" ]]; then
    ln -sfn "runs/$(basename "$RUN_DIR")" "$RESULTS_DIR/latest"
fi
