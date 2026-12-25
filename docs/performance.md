# Performance

What matters in a typing test is the time between a key press and its letter on the screen. All
numbers compare `main` at `e73bae9` (before) to this version (after). Both were built with Rust
1.88 and measured in turns on an Apple M4.

## Results

| Key press until the screen is up to date | Before | After | |
| :--- | ---: | ---: | ---: |
| 80x24, 30 seconds, median | 729 µs | 75 µs | 10x |
| 80x24, 30 seconds, slowest 1% | 1044 µs | 145 µs | 7x |
| 200x60, 30 seconds, median | 2085 µs | 76 µs | 28x |
| 80x24, 5000 words, median | 3862 µs | 73 µs | 53x |
| 200x60, 5000 words, median | 3994 µs | 74 µs | 54x |
| 200x60, first 20 keys, while the screen fades, median | 2033 µs | 104 µs | 20x |
| 200x60, first 20 keys, while the screen fades, slowest 1% | 2564 µs | 756 µs | 3.4x |

It no longer depends on the size of the terminal or the length of the test. About 50 µs of what is
left are the pseudo-terminal itself: that is what a C program takes that does nothing but send each
key back. termitype's own code, from the decoded key to the finished output, takes 0.4 µs.

| Resources | Before | After | |
| :--- | ---: | ---: | ---: |
| Idle: CPU time per second | 614 µs | 0 | |
| Idle: wakeups per second | 31 | 0 | |
| Idle: memory | 3280 KiB | 1536 KiB | 2.1x |
| Typing at 120 WPM: CPU time per second | 14.2 ms | 0.75 ms | 19x |
| Typing at 120 WPM: instructions per second | 53.3 M | 0.38 M | 139x |
| Typing at 120 WPM: memory | 3808 KiB | 1632 KiB | 2.3x |
| Typing at 800 WPM, 5000 words: CPU time per second | 269 ms | 3.8 ms | 71x |
| Typing at 800 WPM, 5000 words: memory | 10960 KiB | 2368 KiB | 4.6x |
| Output for a correct letter | 75 bytes | 1 byte | 75x |
| 1000 keys at once | 5.5 ms | 1.2 ms | 4.7x |
| Binary | 3945 KiB | 1874 KiB | 2.1x |
| `termitype --version` | 2.7 ms | 1.5 ms | 1.8x |
| Launch until the first screen | 19.8 ms | 10.3 ms | 1.9x |

For the last two, a program that does nothing takes 1.1 ms, and `echo` 7.2 ms.

### In a race

Ghosts and bots move by themselves while you type. This is what the version before them and this one
take, and this one in a race against four others, the most there are. The machine was less quiet
than for the tables above, so only compare the columns to each other.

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
