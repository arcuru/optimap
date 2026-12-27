#!/usr/bin/env bash
# Run one allocation of the dispatch repeatability pilot from the repo root.
# A/A2 repeat raw IPO; S uses raw FlatBTree as a sensitivity contrast.
# No pinned wrapper is measured.
set -euo pipefail
shopt -s globstar nullglob

case ${1:-} in
    1) order=(A A2 S) ;;
    2) order=(A2 S A) ;;
    3) order=(S A A2) ;;
    *) echo "Usage: $0 {1|2|3}" >&2; exit 2 ;;
esac

work=''
stage=setup
timestamp() { date -u +%FT%TZ; }
finish() {
    local status=$?
    printf 'allocation=%s stage=%s end=%s elapsed_seconds=%s exit=%s\n' "$1" "$stage" "$(timestamp)" "$SECONDS" "$status"
    if [[ -n $work ]]; then rm -rf -- "$work"; fi
    exit "$status"
}
SECONDS=0
trap 'finish "$1"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

printf 'allocation=%s order="%s" start=%s run_id=%s run_attempt=%s runner_image=%s runner_version=%s\n' \
    "$1" "${order[*]}" "$(timestamp)" "${GITHUB_RUN_ID:-local}" "${GITHUB_RUN_ATTEMPT:-local}" \
    "${ImageOS:-local}" "${ImageVersion:-local}"
sha=$(git rev-parse HEAD)
printf 'checkout_sha=%s expected_sha=%s\n' "$sha" "${GITHUB_SHA:-local}"
[[ $sha == "${GITHUB_SHA:-$sha}" ]]
lscpu
rustc -vV
cargo -V
printf 'features=default RUSTFLAGS=%q CARGO_ENCODED_RUSTFLAGS=%q\n' "${RUSTFLAGS:-}" "${CARGO_ENCODED_RUSTFLAGS:-}"

work=$(mktemp -d)
export CARGO_TARGET_DIR="$work/target"
stage=build
build_start=$SECONDS
printf 'stage=build start=%s\n' "$(timestamp)"
cargo bench --locked --bench dispatch --no-run --message-format=json-render-diagnostics \
    -Z lockfile-path --config 'resolver.lockfile-path="scripts/bench-repeatability/Cargo.lock"' > "$work/build.jsonl"
binary=$(jq -ser '
    [.[] | select(.reason == "compiler-artifact" and .target.name == "dispatch"
        and .target.kind == ["bench"] and .executable != null) | .executable]
    | if length == 1 then .[0] else error("expected one dispatch executable") end
' "$work/build.jsonl")
printf 'stage=build end=%s elapsed_seconds=%s exit=0\n' "$(timestamp)" "$((SECONDS - build_start))"

opts=(--bench --exact --noplot --warm-up-time 1 --measurement-time 3 --sample-size 30)
for trial in "${order[@]}"; do
    stage=$trial
    if [[ $trial == S ]]; then backend=FlatBTree_raw; else backend=Ipo_raw; fi
    id="dispatch/lookup_hit/$backend/medium"
    trial_start=$SECONDS
    printf 'trial=%s benchmark=%s start=%s args="%s"\n' "$trial" "$id" "$(timestamp)" "${opts[*]}"
    export CRITERION_HOME="$work/$trial"
    "$binary" "$id" "${opts[@]}"

    samples=("$CRITERION_HOME"/**/new/sample.json)
    if (( ${#samples[@]} != 1 )); then
        printf 'trial=%s expected one new/sample.json, found %s\n' "$trial" "${#samples[@]}" >&2
        exit 1
    fi
    jq -e --arg id "$id" '.full_id == $id' "${samples[0]%/*}/benchmark.json" >/dev/null
    jq -ce --arg trial "$trial" --arg id "$id" '
        if ([.iters, .times] | all(type == "array" and length == 30 and all(type == "number" and isfinite and . > 0)))
        then {trial: $trial, benchmark: $id, iters, times}
        else error("expected 30 positive iteration counts and times") end
    ' "${samples[0]}"
    printf 'trial=%s end=%s elapsed_seconds=%s exit=0\n' "$trial" "$(timestamp)" "$((SECONDS - trial_start))"
done
stage=complete
