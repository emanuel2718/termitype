# ASCII art

The `Neofetch` results show a logo or picture next to your result. You can pick one of the bundled ones in the
menu or with `--ascii`, or add your own.

## Adding your own

Save it as a `.txt` file in the `ascii` folder:

| System  | Folder                                             |
| ------- | -------------------------------------------------- |
| Linux   | `~/.config/termitype/ascii`                        |
| macOS   | `~/Library/Application Support/termitype/ascii`    |
| Windows | `%APPDATA%\termitype\ascii`                        |

The file name is the name shown in the menu, so `My Art.txt` becomes `My Art`. If a bundled one has the same
name, yours is used instead. Restart termitype to see new files.

## Art that depends on your speed

`Speed` in the menu, or `--ascii Speed`, shows another picture for each result: a sad face below 30 words per
minute, and others from 30, 60, 100, 150 and 300 on.

These pictures are `Speed 0`, `Speed 30` and so on. To replace one, add your own with the same name. A file with
another number adds a step, so `Speed 200.txt` is for results from 200 to 299.

## Colors

List the colors in the first line, then switch between them with `$1` to `$9`:

```text
colors: yellow red
$1  /\_/\
 ( $2o.o$1 )
  > ^ <
```

A color applies until the next marker. To print a dollar sign, write `$$`.

The available colors are `main`, `text`, `dim`, `red`, `orange`, `yellow`, `green`, `cyan`, `blue` and
`magenta`. They are taken from the current theme.

For a gradient from top to bottom, join up to six colors with `>`:

```text
colors: cyan>blue
```

## Sizes

A file can contain the same picture at several sizes. Start with the largest and separate them with a line of
`---`. termitype uses the first one that fits in the terminal.

```text
  /\_/\
 ( o.o )
  > ^ <
---
=^.^=
```

## Logos from fastfetch

The [fastfetch logos](https://github.com/fastfetch-cli/fastfetch/tree/dev/src/logo/ascii) use the same `$1` to
`$9` markers, so they work without changes. Add a `colors:` line to choose the colors.

## Changing a bundled logo

The bundled logos are generated from SVG files. See [art/README.md](../art/README.md).
