# Performance

What matters in a typing test is the time between a key press and its letter on the screen. In termitype
that is less than 0.1 milliseconds, no matter how large the terminal is or how long the test. While you
do nothing, it does nothing either.

The numbers on this page are from version 0.1.0, built with Rust 1.89, on an Apple M4.

## Typing

| Key press until the screen is up to date | Median | Slowest 1% |
| :--- | ---: | ---: |
| 80x24, 30 seconds | 51 µs | 105 µs |
| 200x60, 30 seconds | 49 µs | 118 µs |
| 80x24, 5000 words | 51 µs | 119 µs |
| 200x60, 5000 words | 54 µs | 119 µs |
| 200x60, first 20 keys, while the screen fades | 65 µs | 125 µs |

That is with one key right after the other. People leave the processor time to fall asleep in between,
and it has to wake up first. With 100 ms between the keys, in a terminal with 120x40, it is this:

| Key press until the letter is sent | Median | CPU time per key |
| :--- | ---: | ---: |
| termitype | 71 µs | 57 µs |
| termitype with the gliding caret | 64 µs | 240 µs |
| A C program that does nothing but send each key back | 76 µs | 33 µs |

The three medians change places from run to run, so termitype adds nothing that can be measured. The
rest is the kernel. The caret does not hold up any letter. It takes some CPU time, at 120 WPM about 0.3%
of one core, and none in terminals without images.

## Resources

| | |
| :--- | ---: |
| Idle: CPU time and wakeups | 0 |
| Idle: memory | 1.6 MiB |
| Typing at 120 WPM: CPU time per second | 0.7 ms |
| Typing at 120 WPM: memory | 1.7 MiB |
| Typing at 800 WPM, 5000 words: CPU time per second | 3.2 ms |
| Typing at 800 WPM, 5000 words: memory | 2.5 MiB |
| Output for a correct letter | 1 byte |
| 1000 keys at once | 0.8 ms |
| Binary | 2.4 MiB |
| Launch until the first screen | 11 ms |

These are without the caret, as the benchmark is not a terminal that can show images. For the launch,
`echo` takes 9 ms.

## In a race

Ghosts and bots move by themselves while you type. This is what a race against four others takes, the
most there are, at 80x24 and 30 seconds:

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

`benches/tty.rs` runs the program in a pseudo-terminal, types what is below the cursor, and knows nothing
about how it works. So it can also compare two versions:

```sh
cargo bench --bench tty -- old=/path/to/old/termitype new=target/release/termitype
```

CPU time, wakeups and memory come from the operating system. On Linux it can not tell instructions and
system calls. The time ends when the terminal has received the output. How long a terminal takes to
paint it comes on top, and is not measured. The table with 100 ms between the keys comes from a separate
program that is not part of the repository.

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

**Sleep until something happens.** There is no frame rate. The app waits for a key, or for the next full
second of a running test. See `run` in `src/app.rs`.

**Touch only what changed.** The tracker knows which letters a key press changed, the view remembers
where lines break, and only those cells are written. So the length of the test does not matter. See
`src/tracker.rs` and `src/tui/components/typing_area.rs`.

**Remember the state of the terminal.** `src/tui/screen.rs` keeps track of the colors and of the cursor,
and only sends what is different. So the echo of a correct letter is just the letter. Everything goes out
in one write, and larger updates ask the terminal to
[paint them at once](https://gist.github.com/christianparpart/d8a62cc1ab659194337d73e399004036).

**Animations end.** Changes fade in and out at 60 frames per second for at most 0.2 seconds, the
results take 0.65 and confetti 1.8. Then there are no frames until the next change. A key never waits
for an animation: its letter is sent at once, and the next frame carries on from there. See
`src/tui/renderer.rs`.

**Races do not get in the way.** A racer is nothing but a position and the time of its next step.
The app sleeps until then, and at least 40 ms, so there are at most 25 updates per second, however
many take part. Only the cells between the old and the new position are written. A recorded test
takes one or two bytes for each key, less than a kilobyte for a minute. The text comes on top of that,
and four to six bytes for each mistake. See `src/race.rs`, `src/replay.rs` and `src/mistakes.rs`.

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
