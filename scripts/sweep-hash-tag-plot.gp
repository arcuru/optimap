# Hash tag variant comparison plotter.
# Generates one PNG per (operation × base design) with data in the CSV.
#
# Usage:
#   gnuplot -e "csv='bench-results/sweep-hash-tag-latest.csv'; outdir='bench-results'" \
#       scripts/sweep-hash-tag-plot.gp
#
# Each plot shows the available variants for the same base design: /asm, /128, /pure.

if (!exists("csv"))    csv    = "bench-results/sweep-hash-tag-latest.csv"
if (!exists("outdir")) outdir = "bench-results"

set datafile separator ","
set terminal pngcairo size 1200,800 enhanced font "sans,12"

set xlabel "N (elements)"
set ylabel "ns/op"
set logscale x 10
set logscale y 10
set format x "10^{%T}"
set grid xtics ytics lt 0 lw 0.5 lc rgb "#dddddd"
set key top left font ",10" spacing 1.2

# Variant colors: asm=blue (default), 128=red, pure=gray
set linetype 1 lc rgb "#2166ac" lw 2.0 dt solid   # asm (default)
set linetype 2 lc rgb "#d6604d" lw 1.5 dt "-"     # 128-value
set linetype 3 lc rgb "#888888" lw 1.5 dt "."     # pure Rust

operations = "insert lookup_hit lookup_miss remove iterate"
# Keep historical labels separate so replotting never merges old and new series.
designs = "OvInline OvInlineGaps OvSplit TombWide Tomb64 hashbrown OptiMap UFM Gaps Splitsies IPO IPO64"
variants = "asm 128 pure"
keys = system("awk -F, 'BEGIN {ORS=\"\"} !seen[$1,$2]++ {print \" \" $1 \":\" $2 \" \"}' '" . csv . "'")
if (GPVAL_SYSTEM_ERRNO != 0) exit error "Could not read hash tag sweep CSV"

series(op, d, v) = sprintf("< awk -F, '$1==\"%s\" && $2==\"%s/%s\"' '%s'", op, d, v, csv)
style(v) = v eq "asm" ? 1 : v eq "128" ? 2 : 3
detail(v) = v eq "asm" ? "2i, 255v" : v eq "128" ? "1i, 128v" : "3i, 255v"

set print "-"
plotted = 0

do for [i=1:words(operations)] {
    op = word(operations, i)

    if (op eq "insert")      { t = "Insert" }
    if (op eq "lookup_hit")  { t = "Lookup Hit" }
    if (op eq "lookup_miss") { t = "Lookup Miss" }
    if (op eq "remove")      { t = "Remove" }
    if (op eq "iterate")     { t = "Iterate" }

    do for [j=1:words(designs)] {
        d = word(designs, j)

        present = ""
        do for [v in variants] {
            if (strstrt(keys, sprintf(" %s:%s/%s ", op, d, v))) {
                present = present . " " . v
            }
        }
        if (words(present) == 0) { continue }

        path = sprintf("%s/hash-tag-%s-%s.png", outdir, op, d)
        set output path
        set title sprintf("%s — %s — hash\\_tag", t, d)
        plot for [v in present] series(op, d, v) using 3:4 with lines lt style(v) title sprintf("%s/%s (%s)", d, v, detail(v))
        unset output
        print path
        plotted = plotted + 1
    }
}
if (!plotted) print "Warning: no plots generated"
