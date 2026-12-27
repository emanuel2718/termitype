<div align="center">

# 🦀 termitype

[![Crates.io](https://img.shields.io/crates/v/termitype.svg)](https://crates.io/crates/termitype)
[![Build Status](https://github.com/emanuel2718/termitype/workflows/CI/badge.svg)](https://github.com/emanuel2718/termitype/actions)
[![License: GPL-3](https://img.shields.io/badge/License-GPL3-blue.svg)](https://opensource.org/license/GPL-3.0)

**Feature-rich terminal typing test**

<p align="center">
    Heavily inspired by a certain typing test you might know.
    <br />
    <a href="#features">Features</a>
    ·
    <a href="#installation">Installation</a>
    ·
    <a href="#usage">Usage</a>
    ·
    <a href="#mappings">Mappings</a>
    ·
    <a href="#options">Options</a>
    ·
    <a href="#development">Development</a>
    ·
    <a href="#contributing">Contributing</a>
    ·
    <a href="#roadmap">Roadmap</a>
    ·
    <a href="#acknowledgments">Acknowledgments</a>
  </p>

</div>

<br />
<p align="center">
  <img src="https://raw.githubusercontent.com/emanuel2718/termitype/main/assets/demo.gif" alt="Termitype demo" width="600">
</p>

## Features

- **Races** against the ghosts of your own runs, or against bots from 30 to 140 wpm. See [Racing](#racing)
- **Stats**: a streak, a calendar of all days, your best results and how they change
- **A caret that glides** from letter to letter, in terminals that can show images
- **438 themes**, each shown in a small picture of the app before you pick it
- **Practice** for the words that you missed
- **The rules of Monkeytype** for speed, accuracy and consistency
- **English, Spanish and Latin**, and words from six programming languages and git
- **No waiting**: a letter is on its way to the terminal before anything else happens

## Installation

### Quick Install

Install the latest pre-built binary for your platform (recommended):

```sh
curl -sSL https://raw.githubusercontent.com/emanuel2718/termitype/main/scripts/install.sh | bash
```

Binaries are available on the [GitHub releases page](https://github.com/emanuel2718/termitype/releases).

### Homebrew

```sh
brew tap emanuel2718/termitype
brew install termitype
```

### Arch Linux (AUR)

```sh
yay -S termitype
```

### From Crates.io

```sh
cargo install termitype
```

### Nix

```sh
nix run github:emanuel2718/termitype
```

The flake also has an overlay, `overlays.default`, that adds `pkgs.termitype`.

### From Source

```sh
cargo install --git https://github.com/emanuel2718/termitype.git termitype
```

## Usage

### Basic Usage

```sh
# Start typing
termitype

# See available CLI arg options (all options can also be configured via the in-game menu)
termitype --help
```

### The caret

In terminals that can show images ([Ghostty](https://ghostty.org), [kitty](https://sw.kovidgoyal.net/kitty/),
and others with the [same protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/)) the caret
glides from letter to letter. It never holds up what you type: the letter is always first. Elsewhere,
with a blinking cursor, and with `--no-animations` it is the cursor of the terminal.

### Racing

If you want company, pick somebody with `<C-r>` or in the menu. `--race` is for a single session:

| Opponent                                       | What you see                                                     |
| ---------------------------------------------- | ---------------------------------------------------------------- |
| `best`, `last`                                 | The ghost of your own run, moving through the text as you did it |
| `nymph`, `worker`, `soldier`, `alate`, `queen` | A bot with 30, 50, 75, 105 or 140 wpm and a lane below the text  |
| `rival`                                        | A bot that is always 5% faster than your average                 |
| `colony`                                       | Your best run, your rival and the two bots closest to your speed |
| `nobody`                                       | Just you, which is the default                                   |

Results from older versions have no recording, so their ghosts move at a steady speed.

### Coming back

`<C-s>` opens your stats: the streak, a calendar with all days, the best result for each length and
where it is going. The current streak and the result to beat are at the top of the screen.

After a test, `p` practices the words that you missed, and `c` copies the result as text. Copying
needs a terminal that supports OSC 52.

### The score

Speed, accuracy and consistency follow the rules of Monkeytype, which are in
[docs/monkeytype-rules.md](docs/monkeytype-rules.md). Up to version 0.0.11 mistakes cost less: the
right letters of a wrong word counted, and mistakes that you corrected did not lower the accuracy. So
your first results after an update may look worse than you are used to. The old ones stay as they are.

## Mappings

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

## Options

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
| `--race <OPPONENT>`          | Who to race against, see [Racing](#racing)                                                      |
| `--lines <COUNT>`            | Number of visible text lines, 1 to 10                                                           |
| `--hide-live-wpm`            | Hide live WPM counter                                                                           |
| `--hide-notifications`       | Hide notifications                                                                              |
| `--hide-hostname`            | Hide hostname on Neofetch results variant                                                       |
| `--no-save`                  | Do not save test results, from now on                                                           |
| `--no-animations`            | Show every change at once instead of animating it                                               |
| `--reset`                    | Resets everything back to default state                                                         |

termitype remembers what you choose here for the next time, except for the text of `--words`, for
`--race` and for `--reset`. To change it back, use the menu. Saving results, for example, is under
`options`.

### Examples

```sh
# All of the options below can also be changed at runtime via the menu.
termitype -t 60                        # Run a 60-second typing test
termitype -c 100                       # Test will contain exactly 100 random words
termitype --theme "catppuccin-mocha"   # Use catppuccin-mocha theme
termitype -l spanish                   # Use Spanish test words
termitype -spn                         # Enable symbols, punctuation, and numbers
termitype --results neofetch           # Use neofetch inspired results
termitype --race colony                # Race against ghosts and bots
termitype --no-save                    # Do not save test results until you turn it on again
termitype --hide-notifications         # Do not show notifications
```

## Development

### Prerequisites

- Rust 1.88+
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

How it works and what it is worth is in [docs/performance.md](docs/performance.md). The rules of the
typing test, and where they differ from Monkeytype, are in
[docs/monkeytype-rules.md](docs/monkeytype-rules.md).

## Themes

Termitype includes a curated collection of themes sourced from the [iTerm2 Ghostty Color Schemes Repo](https://github.com/mbadolato/iTerm2-Color-Schemes/tree/master/ghostty) repository. Themes can be previewed and changed in real-time.

On [Omarchy](https://omarchy.org) there is one more, `omarchy`, and it is the default for new users. It has the colors of your desktop, leaves the background to your terminal, and follows along when you pick another theme, even in the middle of a test.

## Contributing

Issues and pull requests are welcome. Before you open a pull request, run these checks:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org), such as
`fix: save a test that ends right after a break`.

## Roadmap

### Upcoming Features

- [ ] **nixpkgs**: Homebrew, the AUR and a flake are there already
- [ ] **User config file**: Have a user editable config file in `$XDG_CONFIG_HOME/termitype/config.toml`
- [ ] **Configurable Mappings**: Custom mappings
- [ ] **Custom ASCII arts**: Allow usage of custom ASCII arts
- [ ] **Custom theme**: Allow setting custom themes with names
- [ ] **Wordlist Improvements**: Improve the quality and distribution of words
- [ ] **Multiplayer**: Race other people in realtime with private rooms of sort (will use websockets for this)
- [x] **Ghosts and bots**: Race against your own runs and against bots
- [x] **Local Results Tracking**: Track test results over time (best use case is to track highest WPM on specific modes) with opt-out option

## License

This project is licensed under the GPL-3.0 license - see [LICENSE](LICENSE) for details.

## Acknowledgments

- [Monkeytype](https://github.com/monkeytypegame/monkeytype) for the inspiration.
- [Ratatui](https://github.com/ratatui-org/ratatui) for the amazing TUI framework.
- [iTerm2 Ghostty Color Schemes](https://github.com/mbadolato/iTerm2-Color-Schemes/tree/master/ghostty) for the themes.
