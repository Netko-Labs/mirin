# Latty at 120 Hz

The [interactive comparison](latty-120.html) covers the live app and
a direct replay. See [how Latty renders the terminal](latty.html#system)
for the path from the PTY through React to [Sumi](engine.md).
These runs used a 2× 120 Hz display on an M3 Pro, macOS 27.0.1,
Rust 1.99.0 and Bun 1.5.0 on 20 December 2026.

## Only the Rust host changed

Latty ran with a live PTY. The same compiled React driver
(`455ab9629f76`) and engine (`14445482c559`) used either the starting host
`79a0fa17` (`97f6adbf4294`) or `3640fe94` (`b8da76751be4`). The strings
in parentheses are SHA-256 prefixes. The later binary includes the
change that skips scheduling idle heap cleanup outside glibc Linux.
The remaining tests on this page use the earlier revisions noted below.

We alternated the launch order in eight pairs per grid. Each launch
had separate ten-second periods for CPU counters and display capture at
120 Hz. Host and app CPU use median milliseconds per second across
launches. One busy core costs 1,000 ms/s. Host RSS is resident memory
in MiB. We pooled the observed IDs for delays and gaps.
Each build received 9,600 writes per grid during capture. The CPU
pass uses a ten-bit marker. The capture pass uses thirteen bits to
identify distinct writes. Compare the same phase across builds.

| Cells | Build | Host CPU ms/s | Host M inst/s | Host RSS MiB | App CPU ms/s | Seen | Seen/s | Median ms | p95 ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 172 × 43 | Starting | 260.8 | 1862 | 104.1 | 415.3 | 9509 | 118.863 | 28.67 | 33.51 |
| 172 × 43 | Updated | 207.1 | 1106 | 101.5 | 412.7 | 9441 | 118.013 | 29.37 | 35.91 |
| 93 × 23 | Starting | 236.0 | 697 | 99.1 | 357.1 | 9518 | 118.975 | 17.35 | 26.96 |
| 93 × 23 | Updated | 228.5 | 482 | 98.6 | 364.7 | 9554 | 119.425 | 19.15 | 30.57 |

Host CPU fell 20.6% on the wide grid and 3.2% on the smaller grid.
The new host used less CPU in 8 of 8 wide pairs and 4 of 8 small
pairs. Median delay starts at the write and ends with the first
observation of that ID at the compositor. The median gap between
successive observations with the new host was 8.34 ms and
8.30 ms, respectively. Across all launches, 14.1% and 35.3% of scheduled writes
appeared in 16.67 ms. Missing IDs count against both deadline coverage
and the number seen per second.

On the wide grid the host executed 40.6% fewer instructions and used
39.5% fewer cycles per second. The same driver and PTY engine took
more CPU time despite changes of less than 1% in their instruction
counts. All three processes showed fewer cycles per millisecond of
CPU time. The wide app used 0.6% less CPU overall, with lower CPU in
three of eight pairs. We did not measure energy or CPU placement.
The longest gap was 53.08 ms on the new host. The probe and observer
also paused during this interval. We retained the entire launch.

On the smaller grid the host executed 30.8% fewer instructions, with
lower CPU in half the pairs. The app consumed 2.1% more CPU. The new
host showed every ID in 53 of 80 blocks of 120 scheduled writes here
and 37 of 80 in the wide window. A block can include late updates.
In total, 32 small and 190 wide writes met the 8.33 ms deadline with
the updated host.

## Repeat the live comparison

Build Mirin at `79a0fa17` and `3640fe94` with
`cargo build --locked --release --bin mirin-metal-host` in
`crates/mirin-metal`. Set `BEFORE` and `AFTER` to the absolute paths of
those binaries. In Latty `bc95398`, run `bun run build:app` after installing
its pinned packages and libghostty-vt. The probe needs
a quiet 120 Hz desktop, Screen Recording and event posting permissions.
It posts test keys to the selected terminal window.

```sh
set -e
cargo build --locked --release --example terminal_probe
export LATTY_AOT="$PWD/target/app/latty" LATTY_BASE_AOT="$PWD/target/app/latty"
export LATTY_ENGINE="$PWD/target/app/latty-engine" LATTY_BASE_ENGINE="$PWD/target/app/latty-engine"
export LATTY_BASE_HOST="$BEFORE" LATTY_METAL_HOST="$AFTER"
out=$(mktemp -d)
for grid in wide small
do
  if [ "$grid" = wide ]
  then
    cols=172 rows=43
    export LATTY_BENCH_SIZE=1386x840
  else
    cols=93 rows=23
    unset LATTY_BENCH_SIZE
  fi
  bun scripts/bench/terminals.ts --visual-only --steady --resources --long-visual \
    --terminals=base,aot --rounds=8 --cols="$cols" --rows="$rows" --out="$out/$grid.json"
  bun scripts/bench/terminals/archive.ts "$out/$grid.json" > "$out/$grid.ndjson"
  bun scripts/bench/terminals/metrics.ts "$out/$grid.ndjson"
  bun scripts/bench/terminals/rank.ts "$out/$grid.ndjson"
done
```

## Replay without the driver or PTY

The starting build is `79a0fa17` (SHA-256 prefix `97f6adbf4294`). The updated
one is `b2882219` (`331703e35c1a`). Both read the same 172 × 43 recording
(`a807ebc9c113`). Each redraw replaces six grids of coloured text,
wide characters and line drawing. A Bun sender plays the recorded patches
directly to the host without the PTY or React. The sender adds a
marker on the middle row.
The observer counts each ID once at the compositor. It cannot
measure panel scanout.

| Build | Seen of 14,400 | Within 16.67 ms | Median / p95 delay ms | Host CPU ms/s | M instructions/s | RSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Starting | 14,390 | 72.2% | 15.09 / 31.78 | 362.8 | 1,826 | 105.3 |
| Updated | 14,373 | 74.9% | 14.94 / 27.58 | 368.2 | 1,061 | 104.0 |

Host CPU rose 1.5%. Instructions fell 41.9%.
The two builds ran in three sets of four pairs. We alternated the first
build each round and reversed the order in the middle set.
Each launch had two ten-second passes at 120 writes/s. The second
measured CPU and memory with capture off. One busy core costs 1,000 ms/s.
Costs are medians across launches. Delay uses all observed IDs.
A missing ID counts against delivery and deadline coverage.

Host CPU fell in six of twelve pairs. The builds showed 119.92 and
119.78 distinct updates/s. The sender was at least one refresh late
on 24 writes to the updated build and none to the starting build.
All launches count, including these late sends. Lower instruction
counts did not predict a CPU saving here.

## Whole app and cursor workloads

The first two rows compare the same hosts as the replay, along with
changes in Latty. The starting app uses the driver from `5d4534d` and
engine from `c42c8e2`. The updated app uses the `bc95398` driver and the
engine from `f1bed8d`, which corrects up to 450 µs of timer lateness.
The driver groups up to eight rows per grid when at least three
quarters change twice in succession. A sparse edit splits that group.
Both cursor tests keep this driver and timer fixed and change only
the host. Each row is a separate four-pair experiment.

| Workload | Host CPU ms/s | Host M inst/s | App CPU ms/s | App RSS MiB | Seen/s | Median delay ms | p95 delay ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 172 × 43 | 290.4 → 200.3 | 2,228 → 1,110 | 444.1 → 395.9 | 163.7 → 166.1 | 112.125 → 119.050 | 12.47 → 26.76 | 20.50 → 35.43 |
| 93 × 23 | 235.5 → 206.1 | 902 → 483 | 342.8 → 327.9 | 152.0 → 153.9 | 113.475 → 118.525 | 14.12 → 22.65 | 22.23 → 26.24 |
| Moving cursor | 251.7 → 218.4 | 1,805 → 1,143 | 417.7 → 422.9 | 166.5 → 165.6 | 119.225 → 118.275 | 24.07 → 26.90 | 27.96 → 35.63 |
| Styled quotes | 244.8 → 199.8 | 1,657 → 1,154 | 413.6 → 390.0 | 167.3 → 167.4 | 119.375 → 118.925 | 21.41 → 21.40 | 27.35 → 33.13 |

The first two rows show 31.0% and 12.5% lower host CPU respectively.
App CPU fell 10.9% and 4.3%. Each build showed every 60 Hz marker.
The updated app's median gap between visible updates was
8.32 ms on the wide grid and 8.31 ms on the smaller grid.
In those runs 1.2% and 37.3% of writes reached the compositor in two
refresh intervals. A queue can deliver a new update every 8.33 ms
while each update spends longer than that in transit.

We also split each launch into ten blocks of 120 scheduled writes.
The updated app showed all 120 IDs in 20 of 40 wide blocks and 14
of 40 small blocks. The starting app had no full blocks. The longest
unbroken runs reached 1,115 and 1,054 IDs in the updated build. These
counts allow late updates. The p99 gaps were 10.59 and 15.96 ms.

The moving cursor test compares `674e3b9f` and `774784fd`. It advances a
block cursor along the bottom of the wide grid as the other cells
change. The styled test compares `540bb6fd` and `b2882219`. It also
ends each output row with dimmed, underlined `"ok"`. The first change
keeps [cursor edits](engine.md#redrawing-a-grid-and-moving-the-cursor) from
forcing a general decode. The second avoids re-reading
[decorated rows](engine.md#quotes-links-and-dimmed-output).

## Only the React driver changed

The Rows only panel compares two drivers on host `b2882219` and the
same PTY timer, in four pairs per grid. Grouping dense rows saved 10.1%
of host CPU and 24.8% of host instructions on the wide grid at 120 Hz.
The app saved 14.5% CPU at 60 Hz and 0.7% at 120 Hz. The small app
used 6.2% less CPU in the median at 120 Hz, with a saving in two of
four pairs. The small grid showed 119.55 updates/s, up from 118.08.
Its p95 write delay increased from 23.20 to 30.11 ms.

## Memory and the five-terminal comparison

The memory runs used the same starting and updated builds as the
whole-app test. We measured the driver, host and engine footprint
in MiB during eight bursts of 1,200 screen writes, with five seconds
of rest between bursts. Each row gives the median of two fresh
windows per build. Each window stayed open through all eight bursts.
The last column is a minute after output stopped. This test covers
about three minutes and cannot establish a long-term leak rate.

| Grid | Build | Burst 1 | Burst 8 | After 60 s |
| --- | --- | ---: | ---: | ---: |
| 172 × 43 | Starting | 235.9 | 215.5 | 102.8 |
| 172 × 43 | Updated | 236.9 | 211.6 | 98.3 |
| 93 × 23 | Starting | 165.8 | 165.5 | 56.4 |
| 93 × 23 | Updated | 163.9 | 162.7 | 54.4 |

After a minute of rest, summed app RSS changed by −0.4 MiB on the
wide grid and +2.7 MiB on the smaller one. Physical footprint fell
4.5 MiB and 2.0 MiB. RSS can count shared pages more than once.

The ranking used the updated app with host `b2882219`. Each terminal
ran five times at each size, with 6,000 writes per grid. Latty showed
118.16 updates/s on the wide grid, second to Rio at 119.76. On the
smaller grid Latty was first at 119.52, with Rio at 118.34. Latty came
second for median typing delay at rest and during output on both.
It used the most CPU on the wide grid and the second most on the
smaller one. Alacritty used the least CPU and had the lowest median
and p95 write delay at both sizes.
The comparison used Alacritty 0.17.0, Ghostty 1.4.0, Rio 0.5.32 and
WezTerm 20240203-110809-5046fc22.

## Repeat the standalone replay

Build the releases at `79a0fa17` and `b2882219` with
`cargo build --locked --release --bin mirin-metal-host` from
`crates/mirin-metal`. Save each executable separately and set
`BEFORE` and `AFTER` to their absolute paths. From a built Latty
`bc95398` checkout on macOS with screen recording enabled, run

```sh
set -e
export NODE_ENV=production
out=$(mktemp -d)
bun scripts/bench/driver.tsx 64 "$out/grid.ndjson" --mixed
for host in "$AFTER" "$BEFORE" "$BEFORE" "$AFTER" "$AFTER" "$BEFORE" "$BEFORE" "$AFTER" \
  "$BEFORE" "$AFTER" "$AFTER" "$BEFORE" "$BEFORE" "$AFTER" "$AFTER" "$BEFORE" \
  "$AFTER" "$BEFORE" "$BEFORE" "$AFTER" "$AFTER" "$BEFORE" "$BEFORE" "$AFTER"
do
  bun scripts/bench/host.ts "$host" "$out/grid.ndjson" >> "$out/runs.ndjson"
done
bun scripts/bench/terminals/host-results.ts "$out/runs.ndjson"
```

In the adjacent Latty checkout, `docs/benchmarks/row-groups.md` records
the component hashes and five-terminal comparison. The commands
are in `repeat-120.md`. Its `cursor-workloads.md` companion describes the two
cursor probes. All five apps used the same `ps` process
sampler in the rankings. The paired tests use per-process resource
counters and exclude the observer and test program. Compare CPU
within each experiment.
