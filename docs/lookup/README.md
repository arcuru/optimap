# Reproducing the lookup curves

[lookup.csv](lookup.csv) holds three passes through the same size grid. Each time is the median of five trials in ns/op, as printed by [the sweep harness](../../benches/sweep.rs). The charts show the median and full range of those three times, not confidence intervals. No points are smoothed or discarded.

The harness grows each `u64 → u64` map from empty with the same pseudorandom keys (seed 42). It times `get` separately from insertion. Hits read in insertion order, starting at the first key; misses use a separate stream (seed 9999). The harness calibrates the number of queries at each size, so a hit trial need not visit the whole map. Equal N does not guarantee equal load factors.

## Measure

From the repository root at `8e900ff466a634bd1e05ccf151e6a342c2b331de`, run this in `nix develop` with default features. Keep all runs in one session. Cargo.lock is not tracked, so check dependency versions when comparing runs.

```bash
set -e
out=$(mktemp -d)
for pass in 1 2 3; do
  for op in lookup_hit lookup_miss; do
    for design in OptiMap hashbrown Tomb; do
      cargo bench --bench sweep -- --op "$op" --design "$design" \
        --max-n 1000000 --trials 5 > "$out/pass$pass-$op-$design.csv"
    done
  done
done
cd "$out"
```

## Combine and plot

In the output directory, join the three matching runs for each series:

```bash
echo 'operation,design,n,pass1_ns,pass2_ns,pass3_ns' > lookup.csv
for op in lookup_hit lookup_miss; do
  for design in OptiMap hashbrown Tomb; do
    paste -d, pass{1,2,3}"-$op-$design.csv" | awk -F, 'NR > 1 {
      if ($1 != $5 || $1 != $9 || $2 != $6 || $2 != $10 || $3 != $7 || $3 != $11) exit 1
      print $1","$2","$3","$4","$8","$12
    }' >> lookup.csv
  done
done
```

To redraw the published charts without benchmarking, start here in `docs/lookup` with the checked-in CSV. Run `nix shell nixpkgs#gnuplot -c gnuplot` and paste:

```gnuplot
set terminal pngcairo size 1200,480 font 'DejaVu Sans,16'
set datafile separator ','
set logscale x 10
set xtics ('100' 100, '1k' 1000, '10k' 10000, '100k' 100000, '1M' 1000000)
set xrange [100:1000000]
set logscale y 2
set ytics (1,2,4,8,16,32)
set yrange [1:32]
set grid ytics
set xlabel 'N (entries)'
set ylabel 'ns/op'
set key outside top center horizontal
set style fill transparent solid 0.2 noborder
set linetype 1 lc rgb '#0065AD'
set linetype 2 lc rgb '#CF5200'
set linetype 3 lc rgb '#008361'
min(a,b) = a < b ? a : b
max(a,b) = a > b ? a : b
lo(a,b,c) = min(a,min(b,c))
hi(a,b,c) = max(a,max(b,c))
mid(a,b,c) = a+b+c-lo(a,b,c)-hi(a,b,c)
series(op,i) = sprintf("< grep '^lookup_%s,%s,' lookup.csv", op, word('OptiMap hashbrown Tomb',i))
do for [op in 'hit miss'] {
  set output op.'.png'
  set title (op eq 'hit' ? 'Lookup hits' : 'Lookup misses')
  plot for [i=1:3] series(op,i) using 3:(lo($4,$5,$6)):(hi($4,$5,$6)) with filledcurves lt i notitle, \
       for [i=1:3] series(op,i) using 3:(mid($4,$5,$6)) with lines lt i lw 2.5 title word('OptiMap-Auto hashbrown Tomb',i)
}
unset output
```
