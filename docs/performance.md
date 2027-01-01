# Performance

The first three sections cover the 0.1.0 release. The [0.1.1 follow-up](#011-follow-up) compares
the rebased performance audit build with the changes to startup, rendering, Stats and bundled text.
The original audit and its scripts are in `docs/perf-audit-report.md` in the source checkout.

We measured termitype 0.1.0 on an Apple M4 with Rust 1.89. The median time from a key press to the
terminal receiving the update was under 0.1 ms at both sizes we tested. The terminal still has to
draw the update. At idle, the app recorded no CPU time or wakeups over eight seconds.

## Typing

We ran the terminal benchmark three times. Each column shows the median of that measurement across
the three runs. Each run measures 900 keys per test and 300 for the first-key case.

| Key press until the terminal receives the update | Median | 99th percentile |
| :--- | ---: | ---: |
| 80x24, 30 seconds | 41 µs | 486 µs |
| 200x60, 30 seconds | 44 µs | 336 µs |
| 80x24, 5000 words | 45 µs | 1,916 µs |
| 200x60, 5000 words | 38 µs | 2,449 µs |
| 200x60, first 20 keys, while the screen fades | 40 µs | 133 µs |

The slowest updates varied more from run to run. For example, the 99th percentile for 5000 words at
80x24 ranged from 0.16 ms to 4.93 ms.

The benchmark sends the next key as soon as the terminal goes quiet. In a separate, earlier test we
left 100 ms between keys in a 120x40 terminal so the processor had time to sleep.

| Key press until the letter is sent | Median | CPU time per key |
| :--- | ---: | ---: |
| termitype | 71 µs | 57 µs |
| termitype with the gliding caret | 64 µs | 240 µs |
| A C program that does nothing but send each key back | 76 µs | 33 µs |

The three medians changed places from run to run. At 120 WPM the gliding caret used about 0.3%
of one core. Terminals without image support skip the animation.

## Resources

| Measurement | Result |
| :--- | ---: |
| Idle CPU time and wakeups | 0 |
| Idle memory | 1.8 MiB |
| CPU time per second at 120 WPM | 0.6 ms |
| Memory at 120 WPM | 2.0 MiB |
| CPU time per second at 800 WPM, 5000 words | 1.7 ms |
| Memory at 800 WPM, 5000 words | 2.7 MiB |
| Median output for a correct letter | 1 byte |
| 1000 keys at once | 0.8 ms |
| macOS arm64 binary | 2.95 MiB |
| First launch until the first screen | 5.3 ms |
| Later launches | 4.9 ms |

These measurements come from one run without the gliding caret. The benchmark uses a pseudo-terminal
without image support. For comparison, launching `echo` took 3.2 ms.

## In a race

In an earlier 30-second test at 80x24, we measured the cost of moving four opponents while you type.

| | Nobody to race | Four others |
| :--- | ---: | ---: |
| Key press until the letter is there, median | 51 µs | 52 µs |
| The same, slowest 1% | 93 µs | 117 µs |
| Typing at 120 WPM: instructions per second | 0.37 M | 0.91 M |
| Typing at 120 WPM: wakeups per second | 1 | 11 |
| Idle: CPU time and wakeups | 0 | 0 |

## 0.1.1 follow-up

Both release binaries used Rust 1.89.0 on the same Apple M4 with bundled SQLite and the same
compiler settings. Each launch used a fresh settings directory. Memory here is the macOS physical
footprint of the app. It excludes the terminal emulator. The timings include process startup and
end when the pseudo-terminal receives the first complete synchronized frame.

| Terminal | Median footprint before | After | Median first frame before | After |
| :--- | ---: | ---: | ---: | ---: |
| 80×24 | 1.67 MiB | 1.45 MiB | 8.88 ms | 7.19 ms |
| 120×40 | 1.95 MiB | 1.52 MiB | 8.98 ms | 9.10 ms |
| 250×80 | 3.37 MiB | 1.56 MiB | 8.55 ms | 7.99 ms |

These are medians of 24 launches per binary and size, with the order shuffled each round.
The largest change in memory is on wide terminals. Blank space around a test no longer needs
two grids of cells. Full-window views can grow the grids again, and the allocator can keep that
memory after the view closes.

For typing at 120 WPM, we used the default effects and included the first key and the opening
fade. Each run typed the prompt chosen by the app. We sampled memory at 10 Hz and divided
process CPU time by elapsed time. A fully occupied core would read 100%.

| Terminal | Runs per build | Mean footprint before | After | CPU before | After |
| :--- | ---: | ---: | ---: | ---: | ---: |
| 120×40 | 10 × 10 s | 2.01 MiB | 1.59 MiB | 0.1047% | 0.0865% |
| 120×40 | 8 × 30 s | 2.03 MiB | 1.59 MiB | 0.0976% | 0.0936% |
| 250×80 | 6 × 5 s | 3.41 MiB | 1.61 MiB | 0.1943% | 0.0769% |

During the ten-second runs, the first 250 ms took 18.32 and 4.91 million instructions
on average before and after the change. The remaining 97 keys took 3.59 and 3.62 million.
Most of the saving came from the fade. CPU varied across runs and the shorter tests give the
fade more weight. Compare the two builds within each row. The same baseline executable
averaged 0.0528% CPU in an earlier set of ten short runs and 0.1047% in this one.

All 16 full-length tests saved one replay apiece and scored 120 WPM with 100% accuracy.
Including the next two seconds on the results screen, CPU averaged
0.148% and 0.127% of one core respectively.

With 25,000 results and 5,000 replays, a heap snapshot while Stats was open showed 480 KiB
less live memory. After closing Stats, live allocations totaled 1,040,880 bytes in both builds
at visits 1, 5 and 25. Across six processes per build, mean footprint after 25 visits was
9.18 MiB and 9.20 MiB respectively. A separate check of 80 paired launches measured the median
time from Ctrl+S to a complete report, including replay analysis. It took
23.09 ms and 23.00 ms respectively.

We also ran 250 consecutive ten-word tests per process with animations disabled and checked each
database for the expected result and replay counts, nonempty recordings and SQLite integrity.
In a 250×80 window with a fresh profile and no Stats visits, the final footprint measured
4.38 MiB before and 3.00 MiB after in one paired run. With a large history and ten Stats visits at
120×40, the two pairs finished between 9.50 and 10.53 MiB. The first-prompt figures above describe
a different part of the session.

The executable went from 3,328,960 to 3,114,832 bytes, saving 209 KiB. Compressing each executable
with gzip at level 9 produced 1,719,843 and 1,733,213 bytes respectively, an increase of 13 KiB.
The app expands individual word lists, quotes and pictures the first time it needs their text.
Opening every packed entry would keep about 328 KiB of decoded text in memory until exit.

## Measure it yourself

### Comparing revisions

Run these commands from a Git checkout on Linux or macOS. The full run takes several
minutes. The first run also builds the dependencies.

```sh
./scripts/bench.sh                            # fetch the latest origin/main
./scripts/bench.sh origin/main                # use the last fetched origin/main
./scripts/bench.sh HEAD                       # isolate uncommitted changes
./scripts/bench.sh HEAD~5                     # use an older local revision
TTY_BENCH_ONLY=startup,sustained,paste ./scripts/bench.sh
```

**Base** is the selected commit. Any local branch, tag or commit that builds with
`cargo build --locked --release` and supports the selected tests can serve as the base.
**Current** is the working tree, including staged and unstaged edits. The script extracts
the base into a temporary directory and builds both releases and the benchmark driver
separately under `target/bench`. It leaves the checkout, the usual release binary and
your typing history alone. Use `nix develop` if you need the project's Rust toolchain.

In each pull request, open **Performance → Compare with base** and the run summary.
It compares the base commit from the event with the result of applying the PR to
that commit. Both run on the same Linux runner. The summary lists the commit IDs,
highlights common workloads and includes the full table under **All measurements**.

Change is relative to the base. A negative change in cost is an improvement.
When a cost starts at zero the report shows the absolute increase. A `!` marks an
increase that reaches both thresholds in its row.

| Measurement | Relative increase | Minimum increase |
|---|---:|---:|
| Executable size | 2% | — |
| Memory footprint | 10% | 128 KiB |
| Idle or typing CPU | 20% | 250 µs/s (0.025 percentage points of one core) |
| Median launch, startup CPU, shutdown, burst or paste time | 20% | 0.5 ms |
| Median repaint or first-key latency, mean CPU time per key | 20% | 5 µs |
| Mean output per key | 20% | 4 bytes |
| Keys without observed cursor movement | — | 1 key |

These are review thresholds. A warning leaves the check green. Build errors and failed
benchmark assertions fail the check. Shared runners vary, especially at the tail, so repeat
a flagged workload locally before drawing conclusions. In the full table, divide CPU in
µs/s by 10,000 to get percent of one core. Memory is private dirty memory on Linux and the
process's physical footprint on macOS. Compare the two columns within a run.

### Running the benchmarks directly

```sh
cargo bench --bench tty    # the real program, from the outside
cargo bench --bench lib    # time spent in termitype for each key press
```

`benches/tty.rs` runs the program in a pseudo-terminal and types what is below the cursor.
To compare release binaries, build each version in its own checkout with a separate target
directory. Cargo can rebuild `target/release/termitype` with different dependency features
when compiling the benchmarks. Pass the two saved executables to the same driver.

```sh
cargo build --locked --release --target-dir target/standalone
cargo bench --locked --bench tty -- \
  old=/path/to/old/target/standalone/release/termitype \
  new=target/standalone/release/termitype
```

Use `TTY_BENCH_ONLY=startup,latency,sustained,flood,paste` to select cases. `flood` sends ordinary
keystrokes. `paste` sends a bracketed paste to the command palette and verifies that the key after
it closes the palette. The typing test ignores bracketed paste.

The historical tables above used the earlier harness. The current version reports the first
observed launch separately from launches with fresh and reused settings. None of these clears the
operating system's caches. Startup also measures Ctrl+C through process exit.

The clock stops when the benchmark reads the output. Terminal painting takes additional time.
The PTY can split or combine writes, so its read count cannot tell you how many writes the app made.
The benchmark counts keys without observed cursor movement separately. Paced runs at 60, 120, 250
and 800 WPM report how late keys were sent and how long cursor motion took from the intended send time.
The sender still waits for a reply or timeout before sending the next key. CPU time, wakeups and
memory come from the operating system. On Linux the instruction and system call counters are unavailable.

## How it works

**Start with saved settings.** With no arguments, `src/lib.rs` uses the command's defaults
directly and loads the usual settings and keys. Passing any arguments runs the full CLI parser.

**Answer first, think later.** While you are looking for the next key, everything that it will send
to the terminal is worked out already. If the key is the expected one, as nearly always, then its
letter is on its way before the app knows that there was a key. Counting, timing and drawing come
after that, and find that nothing is left to send. See `Screen::echo` in `src/tui/screen.rs`.

**Nothing between the key and the app.** `src/terminal.rs` reads the keys itself. There is one system
call to sleep, one to read and one to write.

**The caret glides, and letters do not wait for it.** It is a tiny image at the position of a pixel,
and moves at 120 frames per second. It sets off right after the letter, covers two thirds of the way
in 20 ms, and then the frames stop until the next key. macOS lets timers be late to save energy,
which makes such a movement stutter, so there the app asks the kernel for precise ones, and only
while something moves. See `src/tui/caret.rs`.

**Sleep until something happens.** The app waits for input or the next change on screen.
Stats shows the overview first, then processes replays in small batches and checks for input
between them. It uses the result count to reserve space and shares the selected tests between
the report and its summary. Close Stats to cancel the work. See `run` in `src/app.rs`.

**Touch only what changed.** The tracker knows which letters a key press changed, the view remembers
where lines break, and only those cells are written. So the length of the test does not matter. See
`src/tracker.rs` and `src/tui/components/typing_area.rs`.

**Keep the margins blank.** The live renderer stores the cells from the title through the
shortcuts and represents the empty margins with one background cell. A notification that fits
below the shortcuts can have its own small buffer. Menus, Stats, confetti, Neofetch results
and overlapping notifications get the full window. During the opening fade, only the title,
mode bar and shortcuts fade. Typing and racing continue to update individual cells.

**Remember the state of the terminal.** `src/tui/screen.rs` keeps track of the colors and of the cursor,
and only sends what is different. So the echo of a correct letter is usually just the letter.
Each flush groups its changes into a buffer, and larger updates ask the terminal to
[paint them at once](https://gist.github.com/christianparpart/d8a62cc1ab659194337d73e399004036).

**Animations end.** Changes fade in and out at 60 frames per second for at most 0.2 seconds, the
results take 0.65 and confetti 1.8. If a write takes a full frame interval, the next draw finishes
the effect so slow connections have less output to drain. The write itself can still block. See
`src/tui/renderer.rs`.

**Races do not get in the way.** A racer is nothing but a position and the time of its next step.
The app sleeps until then, and at least 40 ms, so there are at most 25 updates per second, however
many take part. Only the cells between the old and the new position are written. Replay timing usually
takes one or two bytes per advance. At 120 WPM, 600 advances spaced 100 ms apart take 1,200 bytes.
Jumps, mistakes and the saved text take additional space. See `src/race.rs`, `src/replay.rs` and
`src/mistakes.rs`.

**Let the kernel watch.** On Omarchy termitype changes its colors along with the desktop. It neither
asks for them again and again nor has a thread for that. The kernel reports a new theme with the
signal that terminals send when their size changes, and the app wakes up from that anyway. See
`src/desktop.rs`.

**Prepare at compile time.** `build.rs` validates the bundled text and produces the theme and
word tables. It packs each word list, quote collection or ASCII picture where DEFLATE saves at
least 512 bytes. The default English list stays ready to use. Listing or checking a name never
unpacks the file. Reading packed text expands it once and keeps it available for the rest of the
process, so browsing many pictures or languages can use more heap.

**Pictures are drawn before anybody asks for them.** Finding the letters that look like a logo takes far
longer than a frame may, so `examples/draw_art` does that once, for nine sizes, and the app only picks the
one that fits. What it shows about the computer comes from system calls, and never from another program.
The next picture takes 40 µs at 80x24, and is about 1 KiB of plain letters, which every terminal has at
hand.


**Load less.** The database is opened after the first screen is there, and closed once the streak and
the ghost are known. SQLite is built without full-text search and other parts that are not used
(`.cargo/config.toml`), and nothing pulls in macOS frameworks. The code that runs for each key is
optimized for speed, the rest for size (`Cargo.toml`).

## How it is tested

`tests/screen.rs` types thousands of random keys, with mistakes and corrections, in terminals of random
sizes. After each step it feeds the output to a terminal emulator and compares every cell and the cursor
to a screen that is drawn from scratch.
