<div align="center">

# termitype

[![Crates.io](https://img.shields.io/crates/v/termitype.svg)](https://crates.io/crates/termitype)
[![Build Status](https://github.com/emanuel2718/termitype/workflows/CI/badge.svg)](https://github.com/emanuel2718/termitype/actions)
[![License: GPL-3](https://img.shields.io/badge/License-GPL3-blue.svg)](https://opensource.org/license/GPL-3.0)

<br />

<a href="https://raw.githubusercontent.com/emanuel2718/termitype/f4e2016f995ad57455685afbd5fe8a6f17291bf2/assets/demo.gif">
  <img src="https://raw.githubusercontent.com/emanuel2718/termitype/f4e2016f995ad57455685afbd5fe8a6f17291bf2/assets/demo.png" alt="Play the termitype 0.0.9 demo" width="640">
</a>
<br />
<sub>Recorded in 0.0.9 · <a href="#usage">Current controls</a></sub>

</div>

<br />

termitype is a typing test for your terminal. If you've used [Monkeytype](https://monkeytype.com), it should
feel familiar: speed, accuracy and consistency are calculated the same way, with a few
[differences](docs/monkeytype-rules.md). Your results stay on your computer and you don't need an account.

What's in it:

- Timed tests, or a set number of words, with punctuation, numbers and symbols if you want them
- Words in 20 languages, plus keywords from programming languages like Rust and Python
- Quotes from classic books in English, Spanish, French and German
- Races against bots or your own previous runs
- Practice for the words you got wrong
- Stats that show if you're getting faster, and which keys and words slow you down
- Neofetch-style results with ASCII art: a logo, your own, or a picture that depends on your speed
- [Badges](docs/badges.md) for speed, precision and endurance, with a banner for your three favorites
- Over 400 themes

## Installation

| With             | Run                                            |
| ---------------- | ---------------------------------------------- |
| Homebrew         | `brew install emanuel2718/termitype/termitype` |
| Arch Linux (AUR) | `yay -S termitype`                             |
| Cargo            | `cargo install termitype`                      |
| Nix              | `nix run github:emanuel2718/termitype`         |

The install script downloads the latest release for your platform:

```sh
curl -sSL https://raw.githubusercontent.com/emanuel2718/termitype/main/scripts/install.sh | bash
```

Binaries for macOS, Linux and Windows are on the
[releases page](https://github.com/emanuel2718/termitype/releases). The Nix flake also has an overlay,
`overlays.default`, that adds `pkgs.termitype`.

## Usage

```sh
termitype
```

The test starts when you start typing. If the terminal shrinks below 35 columns or 8 rows, the test
pauses. Enlarge the window and keep typing to resume.

| Key                 | What it does                                 |
| ------------------- | -------------------------------------------- |
| `tab`               | Next test                                    |
| `esc`               | Menu, with all settings                      |
| `←` `→`             | Switch modes before a test                   |
| `↑` `↓`             | Change the length before a test              |
| `ctrl+p`            | [Find anything](docs/command-palette.md)     |
| `ctrl+s`            | Your stats                                   |
| `ctrl+t`            | A random theme                               |
| `ctrl+c`            | Quit                                         |

Changes made in the menu are saved in `config.toml`, which you can also
[edit yourself](docs/config.md). Most settings are available as command line options too, which only count
for one session:

```sh
termitype -t 60                        # 60 seconds
termitype -c 100                       # 100 words
termitype -q short                     # a short quote from a book
termitype -l spanish                   # in Spanish
termitype -pn                          # with punctuation and numbers
termitype --theme "catppuccin-mocha"   # with another theme
```

<details>
<summary><b>All keys</b></summary>

<br />

| Where            | Key                                           | What it does                            |
| ---------------- | --------------------------------------------- | --------------------------------------- |
| Anywhere         | `ctrl+c` or `ctrl+z`                          | Quit                                    |
|                  | `ctrl+space`                                  | Open or close the menu                  |
|                  | `ctrl+s`                                      | Open or close the stats                 |
|                  | `ctrl+l`                                      | Open or close the leaderboard           |
|                  | `ctrl+t`                                      | Random theme                            |
| Test and results | `tab`                                         | Next test                               |
|                  | `esc`                                         | Open the menu                           |
|                  | `ctrl+p`                                      | Search for a command or theme           |
|                  | `ctrl+r`                                      | Choose who to race against              |
| Before a test    | `←` `→`                                       | Switch between time, words and quotes   |
|                  | `↑` `↓`                                       | Increase or decrease the test length    |
| During a test    | `ctrl+backspace`, `alt+backspace` or `ctrl+w` | Delete the word                         |
| Results          | `r`                                           | Repeat the test                         |
|                  | `p`                                           | Practice the words you missed           |
|                  | `c`                                           | Copy the result                         |
|                  | `←` `→`                                       | Switch between the views                |
|                  | `g` `n` `m` `b`                               | Graph, Neofetch, Minimal or Banner      |
|                  | `a`                                           | Open the badge case                     |
|                  | `f`                                           | Flip the banner to see first records    |
|                  | `s`, then `c` or `esc`                        | Preview a banner, then copy or cancel   |
|                  | `t`                                           | Try the challenge with fresh text       |
|                  | `↑` `↓`                                       | Next or previous ASCII art              |
|                  | `q`                                           | Quit                                    |
| Stats            | `←` `→`                                       | Previous or next page                   |
|                  | `↑` `↓`                                       | Previous or next key                    |
|                  | `r` `m` `l`                                   | Filter by date, test length or language |
|                  | `s`                                           | Sort keys and words                     |
|                  | `esc` or `q`                                  | Close                                   |
|                  | `b`                                           | Open the badge case                     |
| Badges           | `←` `→`                                       | Inspect a badge in this row             |
|                  | `↑` `↓` or `space`                            | Cycle skills, rare feats and trials     |
|                  | `enter`                                       | Try the selected badge                  |
|                  | `f`                                           | Follow or unfollow an unfinished goal  |
|                  | `p` or `1` `2` `3`                            | Pin, unpin or choose a slot             |
|                  | `esc`                                         | Cancel a replacement or go back         |
| Menu             | `↑` `↓`, `k` `j` or `ctrl+p` `ctrl+n`         | Previous or next item                   |
|                  | `enter`, `space` or `ctrl+y`                  | Select                                  |
|                  | `/`                                           | Search                                  |
|                  | `esc`                                         | Go back                                 |
|                  | `q`                                           | Close                                   |
| Command palette  | `↑` `↓` or `shift+tab` `tab`                  | Previous or next item                   |
|                  | `enter` or `ctrl+y`                           | Select                                  |
|                  | `ctrl+w` `ctrl+u`                             | Delete a word or the search             |
|                  | `esc`                                         | Go back or close                        |

Modes wrap around. Lengths stop at either end of the list. For quotes, `↑` steps from `any` to `short`,
then `medium` and `long`.

You can [change most keys](docs/config.md#keys), and `Keys` in the menu shows the ones that you have now.

The mouse does nothing. To select text with it, hold `shift` (some terminals use `alt` or `fn`).

</details>

<details>
<summary><b>All options</b></summary>

<br />

Command-line settings apply to one session. To keep a setting, change it in the menu or in the
[config file](docs/config.md). Choose at most one of `--stats`, `--badges`, `--challenge`, `--leaderboard`,
`--list`, `--delete-replays` and `--reset`. Deleting replays and resetting results are permanent.

| Option                                         | Description                                                                                |
| :--------------------------------------------- | :----------------------------------------------------------------------------------------- |
| `-t`, `--time <SECONDS>`                       | Test duration in seconds                                                                   |
| `-c`, `--count <COUNT>`                        | Number of words to type                                                                    |
| `-q`, `--quote [<LENGTH>]`                     | A passage from a book: any, short, medium or long                                          |
| `-w`, `--words <"WORD1 ..">`                   | Your own words                                                                             |
| `-n`, `--numbers`, `--no-numbers`              | Include numbers                                                                            |
| `-s`, `--symbols`, `--no-symbols`              | Include symbols                                                                            |
| `-p`, `--punctuation`, `--no-punctuation`      | Include punctuation                                                                        |
| `-l`, `--language <LANG>`                      | Language of the test                                                                       |
| `--race <OPPONENT>`                            | Who to race against, see `--help` for the list                                             |
| `--theme <THEME>`                              | The theme, or `random`                                                                     |
| `--ascii <ASCII>`                              | Show [ASCII art](#ascii-art) in Neofetch. Try `Launch`, `Slipstream`, `Tiers` or `Featured` |
| `--cursor <STYLE>`                             | beam, block, underline, blinking-beam, blinking-block or blinking-underline                |
| `--results <STYLE>`                            | graph, neofetch, minimal or banner                                                         |
| `--lines <COUNT>`                              | Maximum visible lines of text, 1 to 10                                                     |
| `--hide-live-wpm`, `--show-live-wpm`           | Whether to show your speed during the test                                                 |
| `--hide-notifications`, `--show-notifications` | Whether to show notifications                                                              |
| `--hide-hostname`, `--show-hostname`           | Whether the `Neofetch` results show the name of your computer                              |
| `--no-animations`, `--animations`              | Animations, such as the moving caret in Ghostty and kitty                                  |
| `--no-save`, `--save`                          | Whether to save results                                                                    |
| `--no-replays`, `--replays`                    | Whether results come with a [replay](#replays)                                             |
| `--badges`                                     | Open the [badge case](docs/badges.md)                                                      |
| `--challenge <BADGE>`                          | Try a badge once with the required test settings                                           |
| `--badge-goal <BADGE>`                         | Follow a badge until earned, or `none`                                                     |
| `--badge-pins <BADGES>`                        | Up to three earned badges in order, such as `bolt,1k,anchor`, or `none`                    |
| `--banner-name <NAME>`                         | Name on your banner, up to 24 columns                                                      |
| `--hide-badges`, `--show-badges`               | Whether Neofetch shows a line of pinned badges                                             |
| `--stats`                                      | Start with the stats                                                                       |
| `--leaderboard`                                | Start with the leaderboard                                                                 |
| `--list <WHAT>`                                | Print languages, themes, ascii (art), badges or keys                                       |
| `--delete-replays`                             | Delete all replays, but keep the results                                                   |
| `--reset`                                      | Delete results, badges, replays and settings. Asks first unless given `-y` or `--yes`       |

</details>

## Features

### Results

After a test, press `p` to practice the words you missed or `c` to copy the result as text. Over SSH, on
Windows, or on Linux without `wl-copy` or `xclip`, copying requires a terminal that supports OSC 52.

Press `ctrl+s` to open the stats, and `←` and `→` to switch pages:

- **overview**: speed over time, a calendar of the last year, and your slowest keys
- **keys**: how much each key slows you down, and what you type instead. Use `↑` and `↓` to select a key
- **words**: your slowest words and most common kinds of mistakes
- **habits**: how much you type, the time of day you are fastest, and accuracy at each speed

`r` filters by date, `m` by test length and `l` by language. Hold `shift` to go backwards. `s` changes the
sort order of keys and words. Both are based on the last 500 [replays](#replays), so they start empty.
Press `b` on any page to inspect your [badges](docs/badges.md) and `esc` to return with the same filters.

### Badges

Try `termitype --challenge bolt` for a 15-second sprint or `termitype --badges` to see the whole case.
The [four skills](docs/badges.md) turn the rim gold. Five rare feats and four trials are optional.
Press `↓` twice from Skills to inspect the trials. Pulse checks three splits over 30 seconds,
Seal rewards a clean first pass, and Quill tests long quotes. Use `termitype --challenge prompt`
for 300 characters of terminal syntax. Press `a` on results to choose your pins,
then `esc` and `b` to see your banner.
The score is from this run. Flip the banner with `f` to inspect each first qualifying test.
With no pins, your new awards appear on the banner for this result and are ready to share with `s`.

### Racing

Press `ctrl+r` to choose an opponent. Pick `best` or `last` to race a saved run with the same test settings.
For a bot that types a little faster than your usual speed, try `termitype --race rival`. Choose `colony`
to race up to four opponents at once, or `nobody` to type on your own again.

### Languages

There are words in Chinese (simplified and traditional), Czech, Danish, Dutch, English, Finnish, French, German,
Italian, Japanese (hiragana and katakana), Korean, Latin, Norwegian, Polish, Portuguese, Russian, Spanish, Swedish,
Turkish and Ukrainian. The word lists are in `assets/languages`.

Chinese, Japanese and Korean need the input method of your system. It has to type a space after each word, wide or
not. With a Korean one, a character arrives when the next one starts, so finish the last word with a space.

All three are tested with the input methods of macOS: Pinyin for simplified Chinese, Romaji for Japanese and 2-Set for
Korean. In Japanese, turn off Live Conversion in the keyboard settings, or it turns `ひと` into `人`. If another one does
not work, please [open an issue](https://github.com/emanuel2718/termitype/issues) and name it and your terminal.

### Quotes

A quote is a passage from a book, and the line above it says which one. All of them are in the public domain. There
are quotes in English, Spanish, French and German; in other languages you get an English one.
[docs/quotes.md](docs/quotes.md) says how to add more.

### Replays

termitype saves a replay of each test on your computer: the text, your timing and your mistakes. That's where the
stats on keys and words come from. If you don't want replays, turn off `Save replays` in the options.
[docs/replays.md](docs/replays.md) has the details, and how to delete the ones you have.

### Themes

The themes come from the
[iTerm2 Color Schemes](https://github.com/mbadolato/iTerm2-Color-Schemes/tree/master/ghostty)
collection.

On [Omarchy](https://omarchy.org), termitype uses your desktop theme by default and changes with it.

### ASCII art

Choose **ASCII art** in the menu, search for a name in the command palette, or use `--ascii` to open Neofetch.
Use ↑ and ↓ on the results to switch pictures.

- `termitype --ascii Launch` sends a little terminal from its desk into orbit. Your rhythm shapes its exhaust.
- `termitype --ascii Slipstream` draws your WPM in racing numerals.
- `termitype --ascii Tiers -t 60` gives you a grade from F to S and the next target. At 60 seconds, A takes 150 WPM and S takes 200.
- `termitype --ascii Featured` shows your featured [badge](docs/badges.md#wear-and-share).

See [how the tiers work](docs/ascii-art.md#tiers) or [add your own art](docs/ascii-art.md#adding-your-own).

## Development

You need Rust 1.89 or newer.

```sh
git clone https://github.com/emanuel2718/termitype.git
cd termitype
cargo run --release
```

If you use [Nix](https://nixos.org), `nix develop` opens a shell with the right compiler and tools. With direnv,
`direnv allow` does this automatically.

### Checks

```sh
cargo test                 # unit tests and rendering tests
./scripts/bench.sh         # compare local changes with the latest origin/main
cargo bench --bench lib    # time spent in termitype for each key press
cargo bench --bench tty    # the same from the outside, in a real pseudo-terminal
nix flake check            # formatting, clippy, tests and the package
```

On macOS and Linux, pass a local revision to skip the fetch. Each pull request also
gets a **Performance** check against its base. Open the run summary for the measurements
and any [changes worth checking](docs/performance.md#comparing-revisions).

```sh
./scripts/bench.sh HEAD                 # uncommitted changes
TTY_BENCH_ONLY=paste ./scripts/bench.sh HEAD~5
```

See [docs/performance.md](docs/performance.md) for notes on performance, and
[docs/monkeytype-rules.md](docs/monkeytype-rules.md) for the rules of the typing test.

## Roadmap

- [x] [Race bots and your previous runs](#racing)
- [ ] Multiplayer
- [x] A [config file](docs/config.md) that you can edit
- [x] Your own [key mappings](docs/config.md#keys)
- [ ] Your own themes
- [x] Your own ASCII art
- [ ] Better word lists
- [x] More languages, such as [Chinese](https://github.com/emanuel2718/termitype/issues/91)
- [x] Quotes
- [ ] A daily test with the same words for everyone
- [ ] An option to stop on mistakes
- [ ] Export results as CSV or JSON
- [x] [ASCII art that depends on your speed](https://github.com/emanuel2718/termitype/issues/71)
- [ ] [A light default theme for light terminals](https://github.com/emanuel2718/termitype/issues/57)

## Contributing

Issues and pull requests are welcome. Please run the [checks](#checks) before you open one.

## License

This project is licensed under the GPL-3.0 license - see [LICENSE](LICENSE) for details.

## Acknowledgments

- [Monkeytype](https://github.com/monkeytypegame/monkeytype) for the inspiration.
- [Ratatui](https://github.com/ratatui-org/ratatui) for the amazing TUI framework.
- [iTerm2 Ghostty Color Schemes](https://github.com/mbadolato/iTerm2-Color-Schemes/tree/master/ghostty) for the themes.
