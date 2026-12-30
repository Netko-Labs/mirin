# Latency from the PTY to the compositor

With both [Sumi scheduling changes](engine.md#presenting-a-changed-window-on-macos),
median typing delay during 120 Hz output fell from 40.83 to 23.91 ms
on a wide grid and from 39.32 to 26.05 ms at Latty's default size.
Typing at rest changed little. The updated app used more CPU during
sustained 120 Hz output.

## Both scheduling changes

We ran six pairs of fresh app launches per grid. Each launch sent 30
keys at rest, 30 during 60 Hz redraws and 30 during 120 Hz redraws.
These are pooled median / p95 times in ms from synthetic key post to
the first matching compositor timestamp. They exclude the physical
keyboard, scanout and panel response.

| Grid | Build | Idle | During 60 Hz | During 120 Hz |
| --- | --- | ---: | ---: | ---: |
| 172 × 43 | Before | 11.11 / 19.95 | 20.28 / 28.63 | 40.83 / 45.01 |
| 172 × 43 | Both changes | 10.72 / 16.89 | 16.11 / 24.43 | 23.91 / 33.40 |
| 93 × 23 | Before | 10.68 / 18.88 | 19.72 / 28.12 | 39.32 / 44.53 |
| 93 × 23 | Both changes | 10.67 / 22.04 | 15.65 / 23.34 | 26.05 / 35.66 |

At 120 Hz both median and p95 fell in all twelve pairs. On the wide
grid the program received a key after 3.46 ms, down from 6.05 ms.
The time from receipt to visible echo fell from 35.24 to 21.51 ms.
The medians of individual segments need not add up to the overall median.

In four more pairs per grid we kept the updated driver and engine
fixed and changed only the Rust host. Median typing delay at 120 Hz
fell from 39.24 to 23.78 ms wide and from 41.41 to 23.80 ms at the
default size. Seven of eight pairs improved. That accounts for much
of the gain in the full app. During 120 Hz redraws without typing,
the host-only comparison missed 59 of 9,600 IDs with both changes,
up from five with the control. The [display link test](#typing-during-continuous-output)
isolates the second change. The individual gains cannot be added.

The same whole-app launches sent 7,200 full-screen writes per grid
and build at 120 Hz without typing. Seen/s counts distinct observed
markers per scheduled second. Delays pool the observed markers only.

| Grid | Build | Seen/s | Median ms | p95 ms | Seen within 16.67 ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 172 × 43 | Before | 118.633 | 26.30 | 32.93 | 0.67% |
| 172 × 43 | Both changes | 119.150 | 17.30 | 22.56 | 42.75% |
| 93 × 23 | Before | 118.450 | 16.71 | 29.43 | 48.76% |
| 93 × 23 | Both changes | 118.950 | 15.88 | 23.45 | 63.28% |

Median redraw delay fell in all six wide pairs and three default
pairs. The default median paired change was +1.68 ms despite the
lower pooled median. At 60 Hz the full-screen median rose by about
0.8 ms on both grids.

We reversed the starting order for eight fresh pairs per grid with
capture off. Median 120 Hz app CPU rose from 356.5 to 369.6 ms/s wide
and from 317.0 to 335.7 ms/s at the default size. App CPU rose in
14 of 16 pairs at 120 Hz and fell in 11 of 16 at 60 Hz. Median app
RSS changed by less than 1 MiB on each grid. CPU time varied across
sessions. We did not measure power use.

Use the [reproduction instructions](#reproduce-the-comparisons) with
Latty's probe at `0622d42` and add `--busy-hz=both` for visual runs.
Compare the original bundle with the one using both changes. For the
host-only comparison replace just that host with the control from
`431fbb1b`.

## Whole app

This earlier session predates the display link change. It compares
the original build with the intermediate build using Metal pacing.

Six pairs per grid alternated the launch order. Each build received
7,200 full-screen writes per grid. The clock starts before a PTY
write and ends when ScreenCaptureKit reports the first compositor
display time of that marker. The median and p95 pool visible markers.
Seen/s and the two-refresh deadline count every scheduled write.
CPU columns report median milliseconds per second over launches,
with capture off. One fully busy core uses 1,000 ms/s.

| Grid | Build | Observed | Seen/s | Median ms | p95 ms | By 16.67 ms | Host CPU | App CPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 172 × 43 | Before | 7,082 | 118.033 | 29.59 | 35.51 | 5.90% | 202.7 | 392.9 |
| 172 × 43 | Metal pacing | 7,169 | 119.483 | 16.42 | 23.15 | 52.03% | 201.1 | 399.0 |
| 93 × 23 | Before | 7,118 | 118.633 | 21.01 | 29.11 | 12.92% | 216.8 | 341.9 |
| 93 × 23 | Metal pacing | 7,175 | 119.583 | 16.04 | 19.93 | 66.56% | 235.8 | 369.8 |

Median delay fell in all twelve pairs, and p95 fell in nine. The
updated app missed 31 markers on the wide grid and 25 at the default
size. No 120 Hz write in the updated build appeared within 8.33 ms.
A rate close to 120 updates per second can coexist with several
updates in flight. We did not measure physical scanout or panel response.

At 60 Hz the full-screen median changed from 13.03 to 12.76 ms
on the wide grid and 11.31 to 11.59 ms on the default grid.
App CPU fell from 296.1 to 271.3 and 266.7 to 264.4 ms/s respectively.
At 120 Hz app RSS changed from 166.6 to 165.8 MiB and 154.5 to
152.8 MiB. The physical footprints changed by less than 0.5 MiB.

## Same driver and engine, different Rust host

These four pairs per grid used the updated engine and driver throughout.
Each host received 4,800 writes per grid. The control is the release
just before the transport and scheduling changes. Only the driver
uses the new transport code.

| Grid | Build | Observed | Seen/s | Median ms | p95 ms | By 16.67 ms | Host CPU | App CPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 172 × 43 | Before | 4,780 | 119.500 | 31.68 | 36.17 | 5.56% | 196.2 | 385.8 |
| 172 × 43 | Metal pacing | 4,771 | 119.275 | 17.04 | 21.92 | 33.23% | 230.1 | 445.4 |
| 93 × 23 | Before | 4,796 | 119.900 | 26.72 | 32.62 | 0.06% | 235.5 | 372.0 |
| 93 × 23 | Metal pacing | 4,784 | 119.600 | 18.82 | 21.91 | 5.42% | 261.9 | 406.3 |

The median fell in all eight pairs and the p95 fell in seven. The
change cost nine visible IDs on the wide grid and twelve on the
default grid. The default grid's 16.67 ms share for identical updated
binaries was 5.42% here and 66.56% in the whole-app comparison.
A different phase between the producer and display can put most
of a launch on the other side of a deadline. Compare pairs within
each experiment.

The [earlier trace](latty-120.md#how-much-time-a-frame-spends-waiting)
locates the waits. The median time to acquire a drawable fell from
6.37 to 0.03 ms. More of the wait now happens before drawing, while
the host can still accept a newer patch. Median time from submission
to the compositor fell from 19.14 to 10.84 ms. The instrumented
trace includes engine changes and cannot isolate the effect of
the host on its own.

## CPU in separate launches

We repeated each comparison in eight fresh pairs with capture off,
without posting keys. These are median CPU times in ms/s for the
120 Hz phase. Host M inst/s counts millions of instructions per
second in the Rust GUI process.

| Comparison | Build | App CPU | Host CPU | Host M inst/s |
| --- | --- | ---: | ---: | ---: |
| Wide app | Before | 367.3 | 183.9 | 1,054.2 |
| Wide app | Metal pacing | 384.9 | 193.1 | 1,103.2 |
| Default app | Before | 292.5 | 182.4 | 453.9 |
| Default app | Metal pacing | 315.9 | 201.5 | 477.6 |
| Wide host | Before | 377.5 | 191.4 | 1,108.2 |
| Wide host | Metal pacing | 383.9 | 195.0 | 1,104.4 |
| Default host | Before | 397.9 | 258.8 | 477.8 |
| Default host | Metal pacing | 401.9 | 260.4 | 477.1 |

On the wide grid the updated app used more CPU in every pair.
On the default grid its median CPU rose 8.0%. Changing only the host
increased median app CPU by 1.7% and 1.0% on the two grids.
The large increase on the default grid in the [first four pairs](latty-120.md)
did not recur. In that repeat app CPU changes ranged from −70.7
to +71.9 ms/s across pairs. Host instructions differed by less than
0.5% on both grids in the host comparison. Core placement and
energy use were outside the test.

## Typing during output

The original macOS probe used `poll` on `/dev/tty`. This returned
`POLLNVAL`, so the next read blocked until a key arrived and the
scheduled background writes arrived in bursts. The old key-under-load
numbers describe those bursts. The frame producer for the other
workloads used independent deadlines.

The new probe uses `pselect` and records each background write. Over
24 launches in the whole-app comparison, 3,945 writes gave a median
interval close to 16.6 ms in each group. One interval exceeded
33.33 ms. Each build received 180 targeted keys at rest and 180
during redraws per grid. Timing starts at the synthetic key post.

| Grid | Median at rest, ms | Median during output, ms | p95 during output, ms |
| --- | ---: | ---: | ---: |
| 172 × 43 | 11.07 → 11.26 | 20.01 → 19.58 | 28.46 → 27.77 |
| 93 × 23 | 10.86 → 10.91 | 18.48 → 18.58 | 27.25 → 26.61 |

We traced another 60 keys per condition in two wide launches.
With output running, the median time from event post to the native
key handler was 6.08 ms. From there through the host output thread,
Bun and the PTY engine to the test program took 0.59 ms. From
receipt to the visible echo took 11.37 ms. Each value describes
one segment. The median over the complete path was 19.14 ms.
The trace adds instrumentation, and the first segment includes
macOS event delivery.

## Typing during continuous output

We changed when Sumi pauses the macOS display link and repeated
the test on 21 December. The control already had the presentation
clock and Metal queue handling described above. Both sides used
the same compiled driver and PTY engine. We alternated the two
release hosts for four pairs on each grid.

Each launch posted 30 keys at rest, 30 during 60 Hz output and
30 during 120 Hz output in the same foreground window. The
observer waited for each echo before scheduling the next key.
Here are the median and p95 from key post to the compositor in ms.

| Grid | Build | Idle | During 60 Hz | During 120 Hz |
| --- | --- | ---: | ---: | ---: |
| 172 × 43 | Metal pacing | 10.58 / 15.86 | 20.54 / 28.84 | 31.34 / 44.73 |
| 172 × 43 | Both changes | 10.97 / 20.11 | 16.46 / 27.61 | 23.78 / 35.68 |
| 93 × 23 | Metal pacing | 10.50 / 18.37 | 18.64 / 26.97 | 27.37 / 36.95 |
| 93 × 23 | Both changes | 10.77 / 17.74 | 15.20 / 23.62 | 24.21 / 35.80 |

Median typing delay fell in all eight pairs during
60 Hz output and six of eight at 120 Hz. The p95
fell in seven and six respectively. At rest, median delay rose
0.39 ms on the wide grid and 0.27 ms at the default size.
The wide grid's idle p95 also rose by 4.25 ms.

At 120 Hz the median time from posting the key until the program
read it changed from 6.30 to 3.49 ms on the wide grid and
from 6.73 to 3.07 ms at the default size. At 60 Hz the
same segment changed from 5.72 to 1.51 ms and from 5.28 to 1.94 ms.
The time to show the reply can move independently of input delivery.

Each host also received 4,800 full-screen updates per grid at 120 Hz
with no key events. CPU is in ms/s during the separate capture-free
part of each launch.

| Grid | Build | Observed | Seen/s | Median ms | p95 ms | By 16.67 ms | Host CPU | App CPU |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 172 × 43 | Metal pacing | 4,772 | 119.300 | 19.32 | 24.85 | 32.15% | 252.8 | 483.9 |
| 172 × 43 | Both changes | 4,786 | 119.650 | 19.33 | 22.14 | 1.17% | 197.0 | 392.3 |
| 93 × 23 | Metal pacing | 4,734 | 118.350 | 18.14 | 26.67 | 32.19% | 269.7 | 414.0 |
| 93 × 23 | Both changes | 4,771 | 119.275 | 19.45 | 21.61 | 34.40% | 196.2 | 316.1 |

The updated host showed 51 more markers over the two grids. The
p95 improved in six of eight pairs. The median was nearly unchanged
on the wide grid and rose 1.31 ms on the default grid. On the wide
grid, just 1.17% of updated writes met the two-refresh deadline.
The alignment between the writer and the display matters at this rate.
The shorter p95 does not guarantee more writes by a fixed deadline.

App CPU time fell in seven of the eight 120 Hz pairs. Host instructions
per second changed by less than 1% in each grid's median. At 60 Hz
the app used 12.0% less CPU time on the wide grid and 14.5% more
at the default size. Treat these CPU differences as observations
from these launches. Processor scheduling also affects time per
instruction.

Eight more pairs per grid with capture off throughout showed a
smaller CPU difference. At 120 Hz, median app CPU changed from
472.7 to 464.9 ms/s wide and from 431.6 to 399.5 ms/s at the
default size. It fell in 11 of 16 pairs. Physical footprint rose
in 15 of 16 pairs, by 5.6 MiB wide and 3.0 MiB at the default
size when comparing medians.

To repeat this comparison, use Latty's probe at `0622d42` with
`--busy-hz=both` in addition to the host comparison options below.
Use the updated driver and engine from the table below, host
`3091fb851ac3` as the previous build and `75092afbfa7b` for the
new host. Start with `base,aot` on the wide grid and `aot,base`
at the default size.

## Clearing a late frame

On 2026-12-22 two release hosts that differ only in the
[redraw spacing and skipped tick](engine.md) ran the same Latty driver and
engine, six pairs per grid in alternating order. Both were the older
"Before" driver and engine [listed below](#reproduce-the-comparisons).
Values are milliseconds.

| Case | Grid | Before, mean / p95 | After, mean / p95 |
| --- | --- | ---: | ---: |
| 120 Hz redraw | 172 × 43 | 18.09 / 22.66 | 13.83 / 20.20 |
| 120 Hz redraw | 93 × 23 | 15.30 / 20.74 | 14.01 / 20.54 |
| Typing at rest | 172 × 43 | 12.68 / 20.48 | 12.32 / 18.59 |
| Typing at rest | 93 × 23 | 11.92 / 18.99 | 12.68 / 20.04 |
| Typing over 60 Hz output | 172 × 43 | 16.48 / 27.00 | 15.72 / 25.32 |
| Typing over 60 Hz output | 93 × 23 | 14.55 / 24.16 | 15.60 / 25.85 |
| Typing over 120 Hz output | 172 × 43 | 26.64 / 37.34 | 24.17 / 37.18 |
| Typing over 120 Hz output | 93 × 23 | 24.98 / 32.48 | 21.33 / 35.24 |

Over both grids the 120 Hz redraw was 2.8 ms faster (exact paired
p = 0.015), in 9 of 12 pairs. No typing difference over both grids was
significant. The default grid was 1.05 ms slower over 60 Hz output
(p = 0.06). In 9,600 simulated typing runs at rest and over 30 and 60 Hz
output, both schedulers drew the same frames at the same times.

The new host missed 303 of 14,400 updates and the old one 251. An earlier
pair of runs, whose new host used the same rules for a steady stream, had
150 and 428. Single launches of the old host ranged from 3 to 173, so
these runs show no change in delivery. Other apps used the CPU during both
runs, so they show nothing about CPU either.

We repeated the comparison that evening with the current driver and engine
(`721b6e5c3663`, `70b667841ef1`), four pairs per grid. The 120 Hz redraw
went from 20.5 to 17.7 ms and was faster in 6 of 8 pairs. The 95% interval
for the difference runs from 7.2 ms faster to 1.6 ms slower, so this run
alone does not confirm the gain. Typing showed no difference in any case.

Both hosts can still fall behind. During 120 Hz output, 12 of 16 launches
ran two or more refreshes late for 19 to 89 frames in a row. Only 10 of
2,844 frames appeared within 9 ms of their write. If every frame made the
first refresh after about 9.5 ms, we estimate the mean would be 14 ms.

## Clearing a queued frame

In the recordings above, 33 of 34 steps into a longer delay came without a
late write or a missed update, and all 58 steps back came with a missed
update. The display had kept one frame for a second refresh, and the stream
stayed behind until an update was lost. The host now
[measures that wait](engine.md#presenting-a-changed-window-on-macos) and
gives up one update by itself.

On 2026-12-22 we compared release hosts before (`6749f95c03a3`) and after
(`f3ec65cd0872`) that change, with the current driver and engine
(`721b6e5c3663`, `70b667841ef1`), 12 pairs per grid. We chose the pass rule
before the run. Values are mean milliseconds. The interval is the 95%
interval of the paired difference over both grids.

| Case | 172 × 43 | 93 × 23 | Both grids | Interval | Faster pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| 120 Hz redraw | 20.28 → 15.64 | 16.93 → 13.96 | 18.61 → 14.80 | −5.43 to −2.18 | 19 of 24 |
| Typing over 120 Hz output | 24.12 → 22.38 | 24.86 → 19.72 | 24.49 → 21.05 | −5.45 to −1.43 | 18 of 24 |
| Typing over 60 Hz output | 16.36 → 15.89 | 14.63 → 13.78 | 15.49 → 14.83 | −1.51 to +0.19 | 16 of 24 |
| Typing at rest | 12.74 → 12.57 | 12.44 → 12.81 | 12.59 → 12.69 | −0.31 to +0.51 | 12 of 24 |

Redraws are timed from the write and typing from the key event, both to the
first compositor observation. Missed updates at 120 Hz went from 2.48% to
1.76%. We did not measure CPU.

## Wheel and drag during output

macOS seems to hold input while a display link runs. The window paused the
link after a key press only, so a wheel event or drag during fast output
reached the program about 6 ms after it was posted. Wheel events, clicks and
drags now [pause it too](engine.md#presenting-a-changed-window-on-macos).

On 2026-12-23 we compared release hosts before (`f3ec65cd0872`) and after
(`9844c443e03f`) that change, with the same driver and engine
(`721b6e5c3663`, `70b667841ef1`), 24 pairs on the 93 × 23 grid during 120 Hz
output. Each launch posted 24 wheel events, 24 drag moves and 24 keys, 48 to
86 ms apart, and scored all but the first of each. We chose the pass rule
before the run. Values are mean milliseconds from the posted event. The
interval is the 95% interval of the paired difference.

| Input | Until | Before | After | Interval | Faster pairs |
| --- | --- | ---: | ---: | ---: | ---: |
| Wheel | Program reads it | 5.80 | 2.17 | −3.95 to −3.32 | 24 of 24 |
| Drag | Program reads it | 5.74 | 2.28 | −3.78 to −3.14 | 24 of 24 |
| Key | Program reads it | 3.08 | 2.50 | −1.45 to +0.29 | 16 of 24 |
| Wheel | Reply on screen | 23.64 | 19.90 | −5.73 to −1.75 | 18 of 24 |
| Drag | Reply on screen | 22.51 | 19.76 | −4.86 to −0.64 | 16 of 24 |
| Key | Reply on screen | 21.34 | 19.54 | −4.01 to +0.41 | 16 of 24 |

The gain comes from delivery. The time from the program reading an event to
its reply on screen showed no clear change. Key presses already paused the
link, and their differences are within the noise.

The events went to a terminal program that reads the mouse. The run did not
cover Latty's own scrollback or a `ScrollView`. A key more than 250 ms after the last input still
finds the link running. In eight earlier launches such keys reached the
program 1.4 ms later than quick ones, beyond their difference at rest, with
no measurable delay on screen. Pausing the link for them would mean pausing
it for every stream.

The system's capture service crashed during launch 14 of 48. We discarded
that launch and repeated it. The benchmark is `scripts/bench/input.ts` in
Latty at `b9ed0bb`.

### Smoothness and CPU

Continuous scrolling and dragging pause the link far more often than spaced
events do. On 2026-12-30 we compared hosts built from `7208ee06` without
(`5a886b19e299`) and with (`0938c0eb3cb8`) the change, using the same driver
and engine (`391a6f74747c`, `f80f298e32cd`), 12 pairs on the same grid. Each
launch wrote 540 numbered updates at 120 Hz three times: untouched, while
scrolling and while dragging, with an event posted every 9 ms. A stall is more
than 20 ms between updates on screen. CPU covers Latty's three processes.

| Measure | During | Before | After | 95% interval of the change |
| --- | --- | ---: | ---: | ---: |
| Missed updates | Scroll | 0.94% | 0.50% | −1.28 to +0.39 points |
| Missed updates | Drag | 0.62% | 0.53% | −0.73 to +0.55 points |
| Stalls per second | Scroll | 0.06 | 0.06 | −0.16 to +0.16 |
| Stalls per second | Drag | 0.04 | 0.09 | −0.02 to +0.11 |
| CPU, ms per second | Scroll | 191.9 | 193.4 | −7.0% to +8.5% |
| CPU, ms per second | Drag | 198.9 | 197.2 | −6.6% to +4.9% |

Before the run we required each interval to stay below 2 more points of missed
updates, 1 more stall per second and 5% more CPU. Smoothness passed for both.
CPU passed for dragging but not for scrolling, where the run was too noisy to
rule out 5%. The untouched phase, which the change does not affect, varied as
much (−6.2% to +7.7%).

Instruction counts vary less, so we looked at them after the run. They fell by
0.9% while scrolling (−1.2% to −0.6%) and 0.5% while dragging (−0.9% to −0.1%).
That argues against extra work but does not replace the CPU result. The delay
from writing an update to seeing it showed no clear change either, though the
intervals reach +5.1 ms for scrolling and +5.7 ms for dragging.

This is `--test=stream` of the same benchmark, in Latty at `35bfe6b`.

## Reproduce the comparisons

We used macOS 27.0.1 on an M3 Pro with a 2× 120 Hz display,
Bun 1.5.0 and Rust 1.99.0. These are the SHA-256 prefixes for the
compiled drivers, PTY engines and release hosts.

| Build | Latty driver | Latty engine | Mirin host |
| --- | --- | --- | --- |
| Before | `f7acb2dc9d62` | `14445482c559` | `b8da76751be4` |
| Metal pacing | `721b6e5c3663` | `70b667841ef1` | `3091fb851ac3` |
| Both changes | `721b6e5c3663` | `70b667841ef1` | `75092afbfa7b` |
| Host control | `721b6e5c3663` | `70b667841ef1` | `ca5eb0cec014` |

The earlier bundle used Latty code at `0f0d5f8` and Mirin `3640fe94`.
The updated driver uses Mirin `c09988e6` with Latty `582a064`.
That version avoids a second serialization pass on terminal text
containing the word `null`. The test stream did not contain that word.
The engine at `8410bc5` collects split writes for up to 200 µs and
allows a visible PTY update to arrive early without advancing the
following deadline. Build the intermediate host at Mirin `d9a50f21`,
the host with both changes at `122f9819` and the control at `431fbb1b`.

Run the [paired desktop test](latty-120.md#repeat-the-live-comparison)
with the corrected Latty probe at `375987e` or later. For the full app
set all three `LATTY_BASE_*` paths to the earlier bundle and use six
rounds. For the host comparison change only `LATTY_BASE_HOST` from the
updated bundle and use four rounds. Start with `base,aot` on the
wide grid and `aot,base` on the default grid. For CPU-only repeats,
reverse each starting order and use eight rounds. Keep `--steady` and
`--resources`. Omit `--visual-only`, `--long-visual` and `--busy-hz`.
