# The config file

All settings are in `config.toml`:

| System  | Path                                                  |
| ------- | ----------------------------------------------------- |
| Linux   | `~/.config/termitype/config.toml`                     |
| macOS   | `~/Library/Application Support/termitype/config.toml` |
| Windows | `%APPDATA%\termitype\config.toml`                     |

On Linux and macOS, setting `$XDG_CONFIG_HOME` moves the file to `$XDG_CONFIG_HOME/termitype/config.toml`.
`About` in the menu shows the path on your computer.

termitype writes the file with all settings the first time that it starts. If you had an older version, your
settings are taken over. The file is read once, at the start.

- What you change in the menu is saved here when you quit. Only the values that you changed are replaced: your
  comments, the order and everything else stay as they are.
- Options on the command line only count for one session and are never saved.
- Settings that are missing have their default value.
- If a value is wrong, termitype says so and uses the default. The others still count.
- If the file contains invalid TOML, termitype leaves it untouched and uses the defaults. These save results and
  replays. Use `--no-save` to skip both or `--no-replays` to save only results while you fix the file.
- The file can be a link, for example to a folder with your dotfiles.

If another program locks the results database, you can keep typing. termitype retries pending
results in order between tests. When you quit, it waits up to five seconds for the lock.
Quit again to stop waiting. If any results could not be saved, termitype reports how many
after restoring the terminal and exits with an error.

## Settings

| Setting         | Values                                                                                          | Default                       |
| --------------- | ----------------------------------------------------------------------------------------------- | ----------------------------- |
| `mode`          | `"time"`, `"words"` or `"quote"`                                                                | `"time"`                      |
| `time`          | Seconds of a timed test, 1 to 300                                                               | `30`                          |
| `words`         | Words of a test with a number of words, 1 to 5000                                               | `50`                          |
| `quote`         | `"any"`, `"short"`, `"medium"` or `"long"`                                                        | `"any"`                       |
| `language`      | One of the languages in the menu                                                                | `"english"`                   |
| `punctuation`   | `true` or `false`                                                                               | `false`                       |
| `numbers`       | `true` or `false`                                                                               | `false`                       |
| `symbols`       | `true` or `false`                                                                               | `false`                       |
| `race`          | `"nobody"`, `"best"`, `"last"`, `"rival"`, `"colony"`, or a bot from the menu                   | `"nobody"`                    |
| `theme`         | One of the themes in the menu                                                                   | `"tokyonight"`                |
| `cursor`        | `"beam"`, `"block"`, `"underline"`, `"blinking-beam"`, `"blinking-block"`, `"blinking-underline"` | `"beam"`                      |
| `lines`         | Maximum visible lines of text, 1 to 10                                                          | `3`                           |
| `results`       | `"graph"`, `"neofetch"`, `"minimal"` or `"banner"`                                              | `"graph"`                     |
| `ascii`         | `"Launch"`, `"Slipstream"`, `"Tiers"`, `"Featured"`, a logo or [your own art](ascii-art.md)     | The logo of your system       |
| `banner_name`   | Name on the banner, up to 24 columns. Blank displays `typist`                                   | `""`                          |
| `badge_goal`    | One [badge](badges.md) ID to follow until earned, or `"none"`                                   | `"none"`                      |
| `badge_pins`    | Up to three badge IDs in order, such as `"bolt,1k,anchor"`. Only earned pins appear             | `"none"`                      |
| `show_badges`   | Show a line of pins in Neofetch                                                                 | `true`                        |
| `live_wpm`      | `true` or `false`                                                                               | `true`                        |
| `notifications` | `true` or `false`                                                                               | `true`                        |
| `animations`    | `true` or `false`                                                                               | `true`                        |
| `hostname`      | Whether the name of your computer is in the neofetch results                                    | `false`                       |
| `save_results`  | `true` or `false`                                                                               | `true`                        |
| `save_replays`  | `true` or `false`, see [Replays](replays.md)                                                    | `true`                        |

`termitype --reset`, or `Reset everything` in the options, deletes your results and badges and starts with
a new file. It asks first. The old file is kept as `config.toml.bak`.

## Keys

Put your own keys into `[keys]` and the sections below it. A list is for more than one key, and an empty list for
none:

```toml
[keys]
random_theme = "f2"
toggle_stats = "f3"
toggle_leaderboard = "f4"

[keys.test]
next_test = ["tab", "ctrl+n"]

[keys.results]
copy = "y"
quit = []

[keys.stats]
next_page = "n"

[keys.leaderboard]
close = "x"
```

The older names `stats` and `leaderboard` still work in `[keys]`. TOML reserves these names when you use
`[keys.stats]` or `[keys.leaderboard]`, so use `toggle_stats` and `toggle_leaderboard` as shown above.

- A key is a single character such as `x`, `X` or `/`, or one of `enter`, `tab`, `esc`, `space`, `backspace`,
  `delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, `left`, `right`, `up`, `down` and `f1` to `f12`.
- `ctrl+`, `alt+` and `shift+` can be in front of it, for example `ctrl+left`. On macOS, `alt` only works if the
  terminal uses it as `alt`, or `option` as `meta`.
- Your keys replace the usual ones for the same thing. If a key does something else by default, then your choice
  counts, and a key in a section counts more than one in `[keys]`.
- In `[keys]` and `[keys.test]` a key can not be a letter or another character without `ctrl` or `alt`, as those are
  for typing.
- `ctrl+c` always quits.
- Terminals can not tell some keys apart: `ctrl+i` is `tab`, `ctrl+m` is `enter`, `ctrl+[` is `esc`, and in most of
  them `ctrl+h` is `ctrl+backspace`.
- `backspace` in a text, the letters behind the entries of the menu, and the letters that sort the leaderboard can not
  be changed.

termitype says at the start if there is something wrong with a key, and uses the other ones. Open `Keys` in the
menu to see your shortcuts. In narrow windows, long shortcuts can use `C-`, `A-` and `S-` for Ctrl, Alt and Shift,
and `bksp` for Backspace. An ellipsis means there are more bindings. Run `termitype --list keys` for the full list.

The [badge case](badges.md) uses the navigation keys in `[keys.stats]`. Page keys move along a row,
key selection cycles through Skills, Rare feats and Trials, and `close` cancels a pin replacement
or returns to the previous screen.

| Section              | Name            | Usual keys                                         | What it does                  |
| -------------------- | --------------- | -------------------------------------------------- | ----------------------------- |
| `[keys]`             | `quit`          | `ctrl+c` `ctrl+z`                                  | Quit                          |
|                      | `toggle_menu`   | `ctrl+space`                                       | Open or close menu            |
|                      | `toggle_stats`  | `ctrl+s`                                           | Open or close stats           |
|                      | `toggle_leaderboard` | `ctrl+l`                                      | Open or close leaderboard     |
|                      | `random_theme`  | `ctrl+t`                                           | Random theme                  |
| `[keys.test]`        | `next_test`     | `tab`                                              | Next test                     |
|                      | `menu`          | `esc`                                              | Open the menu                 |
|                      | `commands`      | `ctrl+p`                                           | Search for a command          |
|                      | `race`          | `ctrl+r`                                           | Choose who to race            |
|                      | `previous_mode` | `left`                                             | Previous kind of test         |
|                      | `next_mode`     | `right`                                            | Next kind of test             |
|                      | `longer`        | `up`                                               | Longer test                   |
|                      | `shorter`       | `down`                                             | Shorter test                  |
|                      | `delete_word`   | `ctrl+backspace` `alt+backspace` `ctrl+w` `ctrl+h` | Delete the word               |
| `[keys.results]`     | `repeat`        | `r` `R`                                            | Repeat the test               |
|                      | `practice`      | `p`                                                | Practice missed words         |
|                      | `copy`          | `c`                                                | Copy the result               |
|                      | `next_test`     | `N`                                                | Next test                     |
|                      | `previous_view` | `left`                                             | Previous view                 |
|                      | `next_view`     | `right`                                            | Next view                     |
|                      | `graph`         | `g`                                                | Graph                         |
|                      | `neofetch`      | `n`                                                | Neofetch                      |
|                      | `minimal`       | `m`                                                | Minimal                       |
|                      | `banner`        | `b`                                                | Banner                        |
|                      | `flip_banner`   | `f`                                                | Flip banner                   |
|                      | `share_banner`  | `s`                                                | Preview banner                |
|                      | `badges`        | `a`                                                | Go to badges                  |
|                      | `retry_challenge` | `t`                                                | Retry challenge               |
|                      | `next_art`      | `up`                                               | Next ASCII art                |
|                      | `previous_art`  | `down`                                             | Previous ASCII art            |
|                      | `quit`          | `q`                                                | Quit                          |
| `[keys.stats]`       | `close`         | `esc` `q`                                          | Close                         |
|                      | `previous_page` | `left`                                             | Previous page or badge        |
|                      | `next_page`     | `right` `tab`                                      | Next page or badge            |
|                      | `badges`        | `b`                                                | Go to badges                  |
|                      | `badge_group`   | `space`                                            | Next badge group              |
|                      | `challenge`     | `enter`                                            | Try selected badge            |
|                      | `follow`        | `f`                                                | Follow an unfinished goal     |
|                      | `pin`           | `p`                                                | Pin or unpin badge            |
|                      | `pin_first`     | `1`                                                | Swap into first slot          |
|                      | `pin_second`    | `2`                                                | Swap into second slot         |
|                      | `pin_third`     | `3`                                                | Swap into third slot          |
|                      | `previous_key`  | `up`                                               | Previous key or badge row     |
|                      | `next_key`      | `down`                                             | Next key or badge row         |
|                      | `date`          | `r`                                                | Filter by date                |
|                      | `date_back`     | `R`                                                | The same backwards            |
|                      | `length`        | `m`                                                | Filter by test length         |
|                      | `length_back`   | `M`                                                | The same backwards            |
|                      | `language`      | `l`                                                | Filter by language            |
|                      | `language_back` | `L`                                                | The same backwards            |
|                      | `sort`          | `s`                                                | Sort keys and words           |
| `[keys.leaderboard]` | `close`         | `esc` `q`                                          | Close                         |
|                      | `up`            | `up` `k`                                           | Previous result               |
|                      | `down`          | `down` `j`                                         | Next result                   |
|                      | `page_up`       | `pageup`                                           | Page up                       |
|                      | `page_down`     | `pagedown`                                         | Page down                     |
|                      | `first`         | `g` `home`                                         | First result                  |
|                      | `last`          | `G` `end`                                          | Last result                   |
| `[keys.menu]`        | `up`            | `up` `k` `ctrl+p`                                  | Previous item                 |
|                      | `down`          | `down` `j` `ctrl+n`                                | Next item                     |
|                      | `page_up`       | `pageup`                                           | Page up                       |
|                      | `page_down`     | `pagedown`                                         | Page down                     |
|                      | `first`         | `home`                                             | First item                    |
|                      | `last`          | `end`                                              | Last item                     |
|                      | `select`        | `enter` `space` `ctrl+y`                           | Select                        |
|                      | `search`        | `/`                                                | Search                        |
|                      | `back`          | `esc`                                              | Go back                       |
|                      | `close`         | `q`                                                | Close                         |
| `[keys.palette]`     | `up`            | `up` `shift+tab` `ctrl+p` `ctrl+k`                 | Previous item                 |
|                      | `down`          | `down` `tab` `ctrl+n` `ctrl+j`                     | Next item                     |
|                      | `page_up`       | `pageup`                                           | Page up                       |
|                      | `page_down`     | `pagedown`                                         | Page down                     |
|                      | `first`         | `home`                                             | First item                    |
|                      | `last`          | `end`                                              | Last item                     |
|                      | `select`        | `enter` `ctrl+y`                                   | Select                        |
|                      | `back`          | `esc`                                              | Go back                       |
|                      | `delete_word`   | `ctrl+backspace` `alt+backspace` `ctrl+w` `ctrl+h` | Delete the word               |
|                      | `clear`         | `ctrl+u`                                           | Delete the search             |
