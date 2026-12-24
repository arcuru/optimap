# Shared run lookup for the sweep scripts' --plot-only mode.
resolve_sweep_run_dir() {
    local results_dir=$1 csv_name=$2 run_dir newest= LC_ALL=C

    if [[ -n "${BENCH_RUN_DIR:-}" ]]; then
        if [[ -f "$BENCH_RUN_DIR/$csv_name" ]]; then
            printf '%s\n' "$BENCH_RUN_DIR"
            return
        fi
        printf 'No %s in BENCH_RUN_DIR=%s. Select a run containing that CSV.\n' \
            "$csv_name" "$BENCH_RUN_DIR" >&2
        return 1
    fi

    # Bind to the selected directory, not a pointer another run can move.
    if run_dir=$(cd "$results_dir/latest" 2>/dev/null && pwd -P) &&
        [[ -f "$run_dir/$csv_name" ]]; then
        printf '%s\n' "$run_dir"
        return
    fi

    # latest may point to a different sweep. Run names sort by timestamp.
    for run_dir in "$results_dir"/runs/*; do
        if [[ -f "$run_dir/$csv_name" && "$run_dir" > "$newest" ]]; then
            newest=$run_dir
        fi
    done
    if [[ -n "$newest" ]]; then
        printf '%s\n' "$newest"
        return
    fi

    printf 'No %s under %s/latest or %s/runs. Run without --plot-only first.\n' \
        "$csv_name" "$results_dir" "$results_dir" >&2
    return 1
}
