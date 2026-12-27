# Performance

What matters in a typing test is the time between a key press and its letter on the screen. All
numbers compare `main` at `e73bae9` (before) to this version (after). Both were built with Rust
1.88 and measured in turns on an Apple M4.

## Results

| Key press until the screen is up to date | Before | After | |
| :--- | ---: | ---: | ---: |
| 80x24, 30 seconds, median | 689 µs | 54 µs | 13x |
| 80x24, 30 seconds, slowest 1% | 1088 µs | 129 µs | 8x |
| 200x60, 30 seconds, median | 1368 µs | 50 µs | 28x |
| 80x24, 5000 words, median | 3101 µs | 50 µs | 62x |
| 200x60, 5000 words, median | 2862 µs | 52 µs | 55x |
| 200x60, first 20 keys, while the screen fades, median | 1883 µs | 70 µs | 27x |

It no longer depends on the size of the terminal or the length of the test. That is with one key right
after the other. People leave the processor time to fall asleep in between, and it has to wake up
first. So this is what it takes with 100 ms between the keys, in a terminal with 120x40:

| Key press until the letter is sent | Median | Slowest 1% | CPU time per key |
| :--- | ---: | ---: | ---: |
| Before | 2222 µs | 2508 µs | 2480 µs |
| After | 76 µs | 175 µs | 68 µs |
| After, with the gliding caret | 70 µs | 146 µs | 358 µs |
| A C program that does nothing but send each key back | 70 µs | 145 µs | 40 µs |

There is nothing left to gain here: the rest is the kernel. The caret does not hold up any letter. It
costs CPU time, a seventh of what the version before took without one, and at 120 WPM that is 0.4%
of one core. In terminals without images it costs nothing.

| Resources | Before | After | |
| :--- | ---: | ---: | ---: |
| Idle: CPU time per second | 511 µs | 0 | |
| Idle: wakeups per second | 28 | 0 | |
| Idle: memory | 3216 KiB | 1520 KiB | 2.1x |
| Typing at 120 WPM: CPU time per second | 11.4 ms | 0.52 ms | 22x |
| Typing at 120 WPM: instructions per second | 51.4 M | 0.35 M | 147x |
| Typing at 120 WPM: memory | 3888 KiB | 1664 KiB | 2.3x |
| Typing at 800 WPM, 5000 words: CPU time per second | 172 ms | 3.3 ms | 52x |
| Typing at 800 WPM, 5000 words: memory | 11024 KiB | 2400 KiB | 4.6x |
| Output for a correct letter | 75 bytes | 1 byte | 75x |
| 1000 keys at once | 4.0 ms | 0.6 ms | 7x |
| Binary | 3945 KiB | 1954 KiB | 2.0x |
| Launch until the first screen | 18.8 ms | 10.0 ms | 1.9x |

These are without the caret, as the benchmark is not a terminal that can show images. For the launch,
`echo` takes 7.2 ms.

### In a race

Ghosts and bots move by themselves while you type. This is what the version before them and the
one that added them take, and the latter in a race against four others, the most there are. Letters
were not sent early yet, so only compare the columns to each other.

| | Without races | Nobody to race | Four others |
| :--- | ---: | ---: | ---: |
| Key press until the letter is there, 200x60, 30 seconds, median | 69 µs | 71 µs | 72 µs |
| The same, slowest 1% | 135 µs | 141 µs | 145 µs |
| Output for a correct letter, median | 1 byte | 1 byte | 1 byte |
| Typing at 120 WPM: instructions per second | 0.37 M | 0.37 M | 0.92 M |
| Typing at 120 WPM: wakeups per second | 1 | 1 | 10 |
| Idle: CPU time and wakeups | 0 | 0 | 0 |
| Idle: memory, no results yet | 1536 KiB | 1536 KiB | 1520 KiB |

With results there is something to look up, which happens after the first screen is there. With 250
of them it is there after 3 to 5 ms either way. Memory goes from about 1.5 to 2.0 MiB, as the
allocator keeps what SQLite needed for a moment.

## Measure it yourself

```sh
git worktree add /tmp/termitype-before e73bae9
(cd /tmp/termitype-before && cargo build --release)
cargo build --release
cargo bench --bench tty -- old=/tmp/termitype-before/target/release/termitype new=target/release/termitype
cargo bench --bench lib
```

`benches/tty.rs` runs the real programs in a pseudo-terminal, types what is below the cursor, and
knows nothing about how they work. So it can compare any two versions. CPU time, wakeups and memory
come from the operating system. On Linux it can not tell instructions and system calls.

It measures up to the point where the terminal has received the output. How long a terminal takes to
paint it comes on top, and is not measured. It has less to do now, as there is less output.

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

**Sleep until something happens.** There was a frame rate, so the app woke up 30 times per second
to find out that nothing had changed. Now it waits for a key, or for the next full second of a
running test. See `run` in `src/app.rs`.

**Touch only what changed.** Each key press used to walk over all letters of the test and draw the
whole screen, twice when counting the comparison to the previous one. Now the tracker knows which
letters changed, the view remembers where lines break, and only those cells are written. See
`src/tracker.rs` and `src/tui/components/typing_area.rs`.

**Remember the state of the terminal.** ratatui sets the colors and moves the cursor in every frame
and resets them after it. `src/tui/screen.rs` keeps track of both, so the echo of a correct letter
is just the letter. Everything goes out in one write, and larger updates ask the terminal to
[paint them at once](https://gist.github.com/christianparpart/d8a62cc1ab659194337d73e399004036).

**Animations end.** Changes fade in and out at 60 frames per second for at most 0.2 seconds, the
results take 0.65 and confetti 1.8. Then there are no frames any more, so an idle app still uses no
CPU at all. A key never waits for an animation: its letter is sent at once, and the next frame
carries on from there. See `src/tui/renderer.rs`.

**Frames do not pile up.** Over a slow connection 60 frames per second can be more than what gets
through, and then letters have to wait behind all of them. So there is a tiny question behind each
frame, which terminals answer when they get to it. When the answers are late, frames are left out
until the connection has caught up. There are no questions while you are just typing, and a terminal
that does not answer gets every frame. See `src/tui/pace.rs`.

**Races do not get in the way.** A racer is nothing but a position and the time of its next step.
The app sleeps until then, and at least 40 ms, so there are at most 25 updates per second, however
many take part. Only the cells between the old and the new position are written. A recorded test
takes one or two bytes for each key, less than a kilobyte for a minute. See `src/race.rs` and
`src/replay.rs`.

**Let the kernel watch.** On Omarchy termitype changes its colors along with the desktop. It neither
asks for them again and again nor has a thread for that. The kernel reports a new theme with the
signal that terminals send when their size changes, and the app wakes up from that anyway. See
`src/desktop.rs`.

**Prepare at compile time.** 438 themes and all word lists were parsed from text files at run time.
`build.rs` turns them into tables that need no parsing, no allocation and less space.

**Load less.** The database is opened after the first screen is there, and closed once the streak and
the ghost are known. SQLite is built without
full-text search and other parts that are not used (`.cargo/config.toml`), and nothing pulls in
macOS frameworks any more. The code that runs for each key is optimized for speed, the rest for
size (`Cargo.toml`).

## How we know that it still works

- The tests of the previous version still pass. One expected value changed on purpose, see
  `test_consistency_high_variation`.
- `tests/screen.rs` types thousands of random keys, with mistakes and corrections, in terminals of
  random sizes. After each step it feeds the output to a terminal emulator and compares every cell
  and the cursor to a screen that is drawn from scratch.
- The previous version and this one were run side by side with the same keys in four sizes, and
  every cell was compared. What differs is in [monkeytype-rules.md](monkeytype-rules.md).
