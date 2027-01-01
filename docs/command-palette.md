# The command palette

`ctrl+p` opens a list of everything that termitype can do. Type a few letters of what you want and press `enter`.

- **`theme…`** and others with three dots lead to a list of their own, which starts at what is in use. `esc`, or
  `backspace` if nothing is typed, leads back.
- **A search looks everywhere**, so `dracula` finds the theme, no matter where you are.
- **Settings that are on or off** can be switched at once: `punct` and `enter` turns punctuation on, and the next
  time off again.
- **Numbers just work**: `time 45` or `words 75` is a test of that length.
- **Themes and cursors** show what they look like while you move through them. Nothing changes until you press
  `enter`.
- **It learns**: what you chose last is at the top, and the same search leads to the same choice the next time. This
  is only stored on your computer, and `Reset everything` deletes it.

Search for **badges** to open the [case](badges.md), **challenge 1k** to start a fresh minute,
**challenge prompt** to try a 300-character terminal exercise,
**banner name** to choose a name, or **show pinned badges** to change the Neofetch line.
On results, **share banner** previews the text before you decide whether to copy it.

## Searching

Only some of the letters are needed, in any case: `grdh` finds `Gruvbox Dark Hard`. The best matches come first, which
are those at the start of words and with letters next to each other. Words can have any order, as in `mocha cat`. If
nothing really matches, then small typos are fine too, such as `langauge` or `gruvobx`.

There is more to say if that finds too much:

| Search   | Finds what                          |
| -------- | ----------------------------------- |
| `drk`    | has these letters in this order     |
| `'dark`  | has exactly `dark` in it            |
| `^dark`  | starts with it                      |
| `light$` | ends with it                        |
| `!light` | does not have it                    |
| `>dark`  | is not one of the lists themselves  |

For example, `theme 'dark !blue` finds all themes with `dark` in their name, but not those with `blue`. Only `>` shows
everything there is.

## Keys

| Key                                      | What it does          |
| ---------------------------------------- | --------------------- |
| `↑` `↓`, `shift+tab` `tab`               | Previous or next item |
| `ctrl+p` `ctrl+n`, `ctrl+k` `ctrl+j`     | The same              |
| `pageup` `pagedown`, `home` `end`        | Move further          |
| `enter` or `ctrl+y`                      | Select                |
| `esc`                                    | Go back or close      |
| `ctrl+w`, `ctrl+u`                       | Delete a word or all  |

You can [change them](config.md#keys) in `[keys.palette]`.
