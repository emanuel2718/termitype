# Performance

These tables cover the 0.1.0 release. For before-and-after timings and scripts from the 0.1.1 audit,
see `docs/perf-audit-report.md` in the source checkout.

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

## Measure it yourself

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
between them. Close Stats to cancel the work. See `run` in `src/app.rs`.

**Touch only what changed.** The tracker knows which letters a key press changed, the view remembers
where lines break, and only those cells are written. So the length of the test does not matter. See
`src/tracker.rs` and `src/tui/components/typing_area.rs`.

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

**Prepare at compile time.** `build.rs` turns the themes and all word lists into tables that need no
parsing and no allocation when the app starts.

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
