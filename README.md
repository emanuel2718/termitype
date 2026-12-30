<div align="center">

# termitype

**A typing test in your terminal**

[![Crates.io](https://img.shields.io/crates/v/termitype.svg)](https://crates.io/crates/termitype)
[![Build Status](https://github.com/emanuel2718/termitype/workflows/CI/badge.svg)](https://github.com/emanuel2718/termitype/actions)
[![License: GPL-3](https://img.shields.io/badge/License-GPL3-blue.svg)](https://opensource.org/license/GPL-3.0)

<br />

<a href="assets/demo.gif"><img src="assets/demo.png" alt="The result of a test in termitype, shown like neofetch: a logo made of letters next to the speed, the accuracy and more. Click to play the video" width="640"></a>

</div>

<br />

If you know [Monkeytype](https://monkeytype.com), you already know how this works: open it, type, and
see how fast and how accurate you were.

- **Measured like Monkeytype.** Speed, accuracy and consistency follow its rules, and the few differences
  are [written down](docs/monkeytype-rules.md).
- **Remembers your progress.** Your best results, your streak and how you improve.
- **Looks how you like.** 440 themes, with a preview before you choose.
- **Stays on your computer.** No account, and your results are saved locally.

## Installation

| With             | Run                                            |
| ---------------- | ---------------------------------------------- |
| Homebrew         | `brew install emanuel2718/termitype/termitype` |
| Arch Linux (AUR) | `yay -S termitype`                             |
| Cargo            | `cargo install termitype`                      |
| Nix              | `nix run github:emanuel2718/termitype`         |

Or let the install script fetch the right binary:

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

Start typing and the test begins. These are the keys worth knowing:

| Key                 | What it does                                 |
| ------------------- | -------------------------------------------- |
| `tab`               | Next test                                    |
| `esc`               | Menu, with all settings                      |
| `←` `→` and `↑` `↓` | Before a test: its length, and time or words |
| `ctrl+p`            | Search for any command or theme              |
| `ctrl+s`            | Your stats                                   |
| `ctrl+t`            | A random theme                               |
| `ctrl+c`            | Quit                                         |

Everything in the menu is remembered. You can also choose from the command line:

```sh
termitype -t 60                        # 60 seconds
termitype -c 100                       # 100 words
termitype -l spanish                   # in Spanish
termitype -pn                          # with punctuation and numbers
termitype --theme "catppuccin-mocha"   # with another theme
```

<details>
<summary><b>All keys</b></summary>

<br />

| Mapping        | Mode      | Action                              |
| -------------- | --------- | ----------------------------------- |
| `<C-Space>`    | `Global`  | Toggle Menu                         |
| `<C-c>`        | `Global`  | Quit Application                    |
| `<C-z>`        | `Global`  | Quit Application                    |
| `<C-p>`        | `Global`  | Toggle Command Palette              |
| `<C-l>`        | `Global`  | Toggle Leaderboard Screen           |
| `<C-s>`        | `Global`  | Toggle Stats Screen                 |
| `<C-t>`        | `Global`  | Randomize Theme                     |
| `<Tab>`        | `Global`  | Next test, outside of menus         |
| `<C-r>`        | `Global`  | Choose who to race against          |
| `<Esc>`        | `Global`  | Toggle Menu                         |
| `<C-BS>/<C-w>` | `Typing`  | Delete the word (also `<M-BS>`)     |
| `<S-N>`        | `Results` | Restart                             |
| `r/<S-R>`      | `Results` | Redo last test                      |
| `p`            | `Results` | Practice missed words               |
| `c`            | `Results` | Copy the result                     |
| `<Left/Right>` | `Results` | Switch between the variants         |
| `<Left/Right>` | `Idle`    | Shorter or longer test              |
| `<Left/Right>` | `Stats`   | Previous or next page               |
| `<Up/Down>`    | `Stats`   | Look at the next or previous key    |
| `r` `m` `l`    | `Stats`   | Filter by range, length, language   |
| `s`            | `Stats`   | Sort keys and words                 |
| `<Up/Down>`    | `Idle`    | Switch between time and words       |
| `q`            | `Results` | Quit Application                    |
| `m`            | `Results` | Switch to `Minimal` Variant         |
| `n`            | `Results` | Switch to `Neofetch` Variant        |
| `g`            | `Results` | Switch to `Graph` Variant           |
| `<Up>`         | `Results` | Cycle to next ASCII Art             |
| `<Down>`       | `Results` | Cycle to previous ASCII Art         |
| `<Esc>`        | `Menu`    | Go back                             |
| `/`            | `Menu`    | Start Search                        |
| `<C-y>/<CR>`   | `Menu`    | Confirm selection                   |
| `<Space>`      | `Menu`    | Toggle selection (if toggable item) |
| `<C-n>/<Down>` | `Menu`    | Next item                           |
| `<C-p>/<Up>`   | `Menu`    | Previous item                       |
| `j/k`          | `Menu`    | Next/previous (in normal mode)      |

The mouse does nothing. To select text with it, hold `shift` (some terminals use `alt` or `fn`).

</details>

<details>
<summary><b>All options</b></summary>

<br />

| Option                       | Description                                                                                     |
| :--------------------------- | :---------------------------------------------------------------------------------------------- |
| `-t`, `--time <SECONDS>`     | Test duration in seconds. Enforces Time mode                                                    |
| `-w`, `--words <"WORD1 ..">` | Custom words for the test. Enforces Word mode                                                   |
| `-c`, `--count <COUNT>`      | Number (count) of words to type                                                                 |
| `-n`, `--numbers`            | Include numbers in the test word pool                                                           |
| `-s`, `--symbols`            | Include symbols in the test word pool                                                           |
| `-p`, `--punctuation`        | Include punctuation in the test word pool                                                       |
| `-l`, `--language <LANG>`    | Language dictionary the test will use                                                           |
| `--theme <THEME>`            | The theme of the application                                                                    |
| `--ascii <ASCII>`            | The ASCII art used in the `Neofetch` results                                                    |
| `--cursor <STYLE>`           | Cursor style variant: beam, block, underline, blinking-beam, blinking-block, blinking-underline |
| `--results <STYLE>`          | Results style variant: minimal, neofetch, graph                                                 |
| `--race <OPPONENT>`          | Who to race against, see [Racing yourself](#racing-yourself)                                                      |
| `--lines <COUNT>`            | Number of visible text lines, 1 to 10                                                           |
| `--hide-live-wpm`            | Hide live WPM counter                                                                           |
| `--hide-notifications`       | Hide notifications                                                                              |
| `--hide-hostname`            | Hide hostname on Neofetch results variant                                                       |
| `--no-save`                  | Do not save tests results this time                                                             |
| `--no-replays`               | Save results without a replay this time, see [Replays](#replays)                                |
| `--delete-replays`           | Deletes all replays, but keeps the results                                                      |
| `--no-animations`            | Show every change at once instead of animating it this time                                     |
| `--reset`                    | Resets everything back to default state                                                         |

</details>

## Good to know

### Results

After a test, `p` practices the words that you missed, and `c` copies the result as text. Through
SSH, on Windows, or without `wl-copy` or `xclip` on Linux, copying needs a terminal that supports
OSC 52.

`ctrl+s` opens your stats, and `←` and `→` go through the pages:

- **overview**: whether you get faster, a calendar with a year of tests, the slowest, average and fastest
  speed of each week below it, and which keys cost you speed
- **keys**: a QWERTY keyboard where the keys that slow you down stand out, how many wpm you would gain
  without that, and what you type instead. `↑` and `↓` pick a key
- **words**: the words that cost you the most time, the letters that hold you up in them, and what kind of
  mistakes you make
- **habits**: how much you type each week, whether it helps you to warm up, the time of day when you are
  fastest, and how accurate you are at each speed

`r` changes how far back they look, `m` shows a single length, and `l` a single language. With `shift`
they go the other way. `s` sorts keys and words by what they cost, how often you miss them, or how slow
they are. Both come from the last 500 [replays](#replays), so they start empty.

### Racing yourself

If you want something to chase, press `ctrl+r` and pick one of your own earlier runs or a bot.
`--race` does the same for a single session.

<details>
<summary><b>All opponents</b></summary>

<br />

| Opponent                                       | What you see                                                     |
| ---------------------------------------------- | ---------------------------------------------------------------- |
| `best`, `last`                                 | The ghost of your own run, moving through the text as you did it |
| `nymph`, `worker`, `soldier`, `alate`, `queen` | A bot with 30, 50, 75, 105 or 140 wpm and a lane below the text  |
| `rival`                                        | A bot that is always 5% faster than your average                 |
| `colony`                                       | Your best run, your rival and the two bots closest to your speed |
| `nobody`                                       | Just you, which is the default                                   |

Results from older versions have no recording, so their ghosts move at a steady speed.

</details>

### Replays

When a test is saved, termitype saves a replay with it: the text of the test, your timing and your
mistakes. Your ghost is made of that, and so are the keys and words in your stats.
termitype only sees what you type into it, and nothing leaves your computer.

You do not want that? Turn off `Save replays` in the options of the menu, and there are no more of them.
`termitype --delete-replays` deletes the ones that you have. Everything else works as before, only your
ghost moves at a steady speed and a part of your stats stays empty.

<details>
<summary><b>What exactly is in there</b></summary>

<br />

- What you typed right is not saved, as that is the text of the test.
- A mistake is saved with the letter that you typed instead. After more than three mistakes in a row
  the letters are left out: maybe you were in the wrong window, and that is nobody's business.
- With `--words` neither the text nor any letters are saved, only where the mistakes were.
- There is no replay of a test that does not get saved, for example because you did not finish it.

It is in a SQLite database next to the settings, in the tables `replays` and `mistakes`.

</details>

### Themes

The themes come from the
[iTerm2 Color Schemes](https://github.com/mbadolato/iTerm2-Color-Schemes/tree/master/ghostty)
collection.

On [Omarchy](https://omarchy.org) there is one more, `omarchy`, and it is the default for new users. It has the colors of your desktop, leaves the background to your terminal, and follows along when you pick another theme, even in the middle of a test.

### ASCII art

The `Neofetch` results come with more than sixty pictures, in the colors of your theme. Each of them
is there at several sizes, so there is always one that suits your terminal. The text next to it takes
its colors from the picture.

To add your own, put text files into the `ascii` folder next to the settings:

- Linux: `~/.config/termitype/ascii/My Art.txt`
- macOS: `~/Library/Application Support/termitype/ascii/My Art.txt`
- Windows: `%APPDATA%\termitype\ascii\My Art.txt`

They are in the menu the next time you start termitype. For more than one color, name them in the
first line and use `$1` to `$9` to switch between them. This also works for the logos of
[fastfetch](https://github.com/fastfetch-cli/fastfetch/tree/dev/src/logo/ascii).

```text
colors: yellow red
$1  /\_/\
 ( $2o.o$1 )
  > ^ <
```

There is `main`, `text`, `dim`, `red`, `orange`, `yellow`, `green`, `cyan`, `blue` and `magenta`, and
`cyan>blue` goes from one to the other, from the top to the bottom. A dollar sign is `$$`. To have
smaller versions for small terminals, put them below the first one, with a line of `---` in between.
An art with the name of a bundled one replaces it.

The bundled logos are drawn from vector images, see [art](art/README.md).

### The caret

In terminals that can show images ([Ghostty](https://ghostty.org), [kitty](https://sw.kovidgoyal.net/kitty/),
and others with the [same protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/)) the caret
glides from letter to letter. It never holds up what you type: the letter is always first. Elsewhere,
with a blinking cursor, and with `--no-animations` it is the cursor of the terminal.

## Development

### Prerequisites

- Rust 1.89+
- Cargo

Or [Nix](https://nixos.org), which brings everything else: `nix develop` opens a shell with the
right compiler and tools, or `direnv allow` to get there automatically.

### Quick Start

1. **Clone the repository**:

```sh
git clone https://github.com/emanuel2718/termitype.git
cd termitype
```

2. **Run the application**:

```sh
# Development build
cargo run

# Release build
cargo run --release
```

### Checks

```sh
cargo test                 # unit tests and rendering tests
cargo bench --bench lib    # time spent in termitype for each key press
cargo bench --bench tty    # the same from the outside, in a real pseudo-terminal
nix flake check            # formatting, clippy, tests and the package
```

To see what a change does to the typing experience, compare two builds:

```sh
cargo bench --bench tty -- old=/path/to/old/termitype new=target/release/termitype
```

How fast termitype is, and why, is in [docs/performance.md](docs/performance.md). The rules of the
typing test, and where they differ from Monkeytype, are in
[docs/monkeytype-rules.md](docs/monkeytype-rules.md).

## Roadmap

- [ ] A config file that you can edit, in `$XDG_CONFIG_HOME/termitype/config.toml`
- [ ] Your own key mappings
- [ ] Your own themes
- [x] Your own ASCII art
- [ ] Better word lists

## Contributing

Issues and pull requests are welcome. Please run the [checks](#checks) before you open one.

## License

This project is licensed under the GPL-3.0 license - see [LICENSE](LICENSE) for details.

## Acknowledgments

- [Monkeytype](https://github.com/monkeytypegame/monkeytype) for the inspiration.
- [Ratatui](https://github.com/ratatui-org/ratatui) for the amazing TUI framework.
- [iTerm2 Ghostty Color Schemes](https://github.com/mbadolato/iTerm2-Color-Schemes/tree/master/ghostty) for the themes.
