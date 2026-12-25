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

It no longer depends on the size of the terminal or the length of the test. About 50 µs of what is
left are the pseudo-terminal itself: that is what a C program takes that does nothing but send each
key back. termitype's own code, from the decoded key to the finished output, takes 0.4 µs.

| Resources | Before | After | |
| :--- | ---: | ---: | ---: |
| Idle: CPU time per second | 614 µs | 0 | |
| Idle: wakeups per second | 31 | 0 | |
| Idle: memory | 3280 KiB | 1728 KiB | 1.9x |
| Typing at 120 WPM: CPU time per second | 14.2 ms | 0.75 ms | 19x |
| Typing at 120 WPM: instructions per second | 53.3 M | 0.38 M | 139x |
| Typing at 120 WPM: memory | 3808 KiB | 1824 KiB | 2.1x |
| Typing at 800 WPM, 5000 words: CPU time per second | 269 ms | 3.8 ms | 71x |
| Typing at 800 WPM, 5000 words: memory | 10960 KiB | 2560 KiB | 4.3x |
| Output for a correct letter | 75 bytes | 1 byte | 75x |
| 1000 keys at once | 5.1 ms | 1.3 ms | 3.9x |
| Binary | 3945 KiB | 1938 KiB | 2.0x |
| `termitype --version` | 2.7 ms | 1.5 ms | 1.8x |
| Launch until the first screen | 19.8 ms | 10.3 ms | 1.9x |

For the last two, a program that does nothing takes 1.1 ms, and `echo` 7.2 ms.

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

**Prepare at compile time.** 438 themes and all word lists were parsed from text files at run time.
`build.rs` turns them into tables that need no parsing, no allocation and less space.

**Load less.** The database is opened when it is needed for the first time. SQLite is built without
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
