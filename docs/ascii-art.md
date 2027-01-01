# ASCII art

The `Neofetch` results show a logo or picture next to your result. You can pick one of the bundled ones in the
menu or with `--ascii`, or add your own. Try `termitype --list ascii` to see the names. Selecting art from
the menu or command line opens Neofetch. An explicit `--results` takes precedence. To start this way
from the config file, set both `results = "neofetch"` and `ascii = "Tiers"`.

## Featured

Choose `termitype --ascii Featured` to show the middle of three pinned [badges](badges.md), or
the first if you wear one or two. Pin one in the badge case to light up the picture. You can also leave
your favorite art in place and show the pins on a separate line with `--show-badges`.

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

The first three choices use the same whole WPM you see on the results screen. The menu shows a sample
before you finish a test. Afterward you can switch pictures with ↑ and ↓ and compare the same run.

- **Launch** starts at a desk. The keys lift at 35 WPM, the terminal takes off at 55 and a planet
  comes into view at 150. Reach 250 to leave rainbow trails.
- **Slipstream** draws the score in slanted numerals with streaks that follow your pace.
- **Tiers** shows a shield and the speed needed for the next grade. In small windows the grade and
  target appear in the results text instead.

Launch and Slipstream use the raw speed of each second for the shape of the art. Neither needs a saved
replay. No words or individual keys are used. Custom art files still take precedence over the built-ins.

### Tiers

The numbers below are the minimum WPM for each letter. Use `termitype --ascii Tiers -t 60` for the
one-minute challenge. The shield grows wings as you climb. Only S earns the crown.

| Duration | F | E | D | C | B | A | S |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 15 s | 0 | 40 | 60 | 90 | 130 | 180 | 230 |
| 30 s | 0 | 35 | 55 | 80 | 120 | 165 | 215 |
| 60 s | 0 | 30 | 50 | 70 | 110 | 150 | 200 |
| 120 s | 0 | 25 | 45 | 60 | 100 | 135 | 185 |

Each grade uses the final correct WPM. Raw WPM, personal bests and account history have no effect.
The same targets apply in every language, including code. Words and quotes use elapsed typing time,
excluding pauses. As with personal bests, timed tests need at least 15 seconds and word tests need
at least 10 words. Shorter tests show the minimum. A grade is local to that run and carries no online rank.

**How the cutoffs were chosen.** On December 31, 2026, the Monkeytype English leaderboard
[15-second histogram](https://api.monkeytype.com/public/speedHistogram?language=english&mode=time&mode2=15)
covered 552,281 personal bests. The
[60-second histogram](https://api.monkeytype.com/public/speedHistogram?language=english&mode=time&mode2=60)
covered 543,799. Their median buckets were 90–99 and 70–79 WPM. Both fall in C.
We totaled the [10-WPM buckets](https://github.com/monkeytypegame/monkeytype/blob/895bc4c88119d2ddfccce25df14ac37986429c74/backend/src/dal/leaderboards.ts#L276-L311)
at or above each cutoff, including the four scores above the last 15-second bucket.

| English personal bests | A or better | S |
| --- | ---: | ---: |
| 15 s | 6,690 (1.21%) | 206 (0.037%) |
| 60 s | 7,444 (1.37%) | 268 (0.049%) |

For scale, [MythicalRocket](https://api.monkeytype.com/users/rocket/profile) recorded 318.99 WPM
[over 15 seconds](https://www.youtube.com/watch?v=lHo4CR_IXXM) and 281.85 WPM
[over 60 seconds](https://www.youtube.com/watch?v=MPNaurJS78M). These are exceptional performances.
A and S are Termitype grades. The percentages describe leaderboard personal bests, a different population
from everyday tests. The live data changes and the app uses fixed offline targets.

Monkeytype returned no comparable distribution for 30 or 120 seconds. Those targets are estimates.
Each doubling of the test length lowers a cutoff by half the difference between its 15- and 60-second values.
For example, A drops by 15 WPM per doubling. Other durations follow the same logarithmic curve rounded to
whole WPM, using the 15-second targets below 15 seconds and the 120-second targets beyond two minutes.

### Existing speed art

`Speed` and the former numbered built-in names select Launch. A custom file like `Speed 200.txt`
overrides Launch from 200 to 299 WPM. A numbered file applies until the next custom step or the next
original boundary (0, 30, 60, 100, 150, 300). You can still choose a custom file by name.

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

The bundled logos are generated from SVG files. See the
[logo guide](https://github.com/emanuel2718/termitype/blob/main/art/README.md).
