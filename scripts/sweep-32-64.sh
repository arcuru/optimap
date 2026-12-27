#!/usr/bin/env bash
# Historical 32/64-slot sweep (study revision: 73b3fbd).
# A reduced or relabeled roster could displace a complete CSV in the legacy readers.

printf '%s\n' \
    'Legacy 32/64-slot sweep unavailable: the original Hi128_Tomb baseline was removed.' \
    'The current Tomb uses different tag bits and is not a drop-in replacement.' \
    'Use an existing sweep CSV for the historical analysis. No new CSV was written.' >&2
exit 1
