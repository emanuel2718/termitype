# The config file

All settings are in `config.toml`:

| System  | Path                                                  |
| ------- | ----------------------------------------------------- |
| Linux   | `~/.config/termitype/config.toml`                     |
| macOS   | `~/Library/Application Support/termitype/config.toml` |
| Windows | `%APPDATA%\termitype\config.toml`                     |

If `$XDG_CONFIG_HOME` is set, it is `$XDG_CONFIG_HOME/termitype/config.toml` everywhere. `About` in the menu
shows where it is on your computer.

termitype writes the file with all settings the first time that it starts. If you had an older version, your
settings are taken over. The file is read once, at the start.

- What you change in the menu is saved here when you quit. Only the values that you changed are replaced: your
  comments, the order and everything else stay as they are.
- Options on the command line only count for one session and are never saved.
- Settings that are missing have their default value.
- If a value is wrong, termitype says so and uses the default. The others still count.
- If the file is no valid TOML, termitype starts with the defaults and does not touch the file.
- The file can be a link, for example to a folder with your dotfiles.

## Settings

| Setting         | Values                                                                                          | Default                       |
| --------------- | ----------------------------------------------------------------------------------------------- | ----------------------------- |
| `mode`          | `"time"` or `"words"`                                                                           | `"time"`                      |
| `time`          | Seconds of a timed test, 1 to 300                                                               | `30`                          |
| `words`         | Words of a test with a number of words, 1 to 5000                                               | `50`                          |
| `language`      | One of the languages in the menu                                                                | `"english"`                   |
| `punctuation`   | `true` or `false`                                                                               | `false`                       |
| `numbers`       | `true` or `false`                                                                               | `false`                       |
| `symbols`       | `true` or `false`                                                                               | `false`                       |
| `race`          | `"nobody"`, `"best"`, `"last"`, `"rival"`, `"colony"`, or a bot from the menu                   | `"nobody"`                    |
| `theme`         | One of the themes in the menu                                                                   | `"tokyonight"`                |
| `cursor`        | `"beam"`, `"block"`, `"underline"`, `"blinking-beam"`, `"blinking-block"`, `"blinking-underline"` | `"beam"`                      |
| `lines`         | Visible lines of text, 1 to 10                                                                  | `3`                           |
| `results`       | `"graph"`, `"neofetch"` or `"minimal"`                                                          | `"graph"`                     |
| `ascii`         | One of the ASCII arts in the menu, or [your own](ascii-art.md)                                  | The logo of your system       |
| `live_wpm`      | `true` or `false`                                                                               | `true`                        |
| `notifications` | `true` or `false`                                                                               | `true`                        |
| `animations`    | `true` or `false`                                                                               | `true`                        |
| `hostname`      | Whether the name of your computer is in the neofetch results                                    | `false`                       |
| `save_results`  | `true` or `false`                                                                               | `true`                        |
| `save_replays`  | `true` or `false`, see [Replays](replays.md)                                                    | `true`                        |

`termitype --reset` deletes your results and starts with a new file. The old one is kept as
`config.toml.bak`.
