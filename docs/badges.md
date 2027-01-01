# Badges

Open **Badges** from the menu, press `b` in Stats or `a` on results, or start with `termitype --badges`.
A [tier](ascii-art.md#tiers) grades the test you just finished. A badge keeps the first run that
met its target, so you can wear it on a slower day.

## The case

Use the arrows to inspect all three groups. Skills stay on top. The lower row switches between
Rare feats and Trials. Press `↓` twice from Skills to see the trials, or `↑` once to wrap around.
An unearned badge shows its target and how close you came. An earned one keeps the first
qualifying run. On narrow screens, the names stay in place and the selected badge gets the artwork.

The top row holds four skills. Earn them in any order. When you have all four, the rim turns gold.

| Skill | Test | Minimum counted strokes | Extra rule |
| --- | --- | ---: | --- |
| Bolt | 120 WPM for 15 seconds | 150 | |
| Iris | 70 WPM for 60 seconds | 350 | No wrong keys, even if corrected |
| Shift | 80 WPM for 60 seconds | 400 | Punctuation on and at least 99% accuracy |
| Anchor | 90 WPM for 120 seconds | 900 | |

The lower row starts with five **rare feats**. These are independent of the four skills. You can earn one
on your very first test, and leaving one unearned has no effect on case completion.

| Feat | Test | Minimum counted strokes | Extra rule |
| --- | --- | ---: | --- |
| 1K | 1,000 strokes in 60 seconds | 1,000 | |
| Zero | 150 WPM for 60 seconds | 750 | No wrong keys, even if corrected |
| Rocket | 250 WPM for 15 seconds | 313 | |
| 120×120 | 120 WPM for 120 seconds | 1,200 | |
| Eclipse | 300 WPM for 15 seconds | 375 | |

## Trials

These four badges are also optional. A complete case stays complete.

| Trial | Test | Requirement |
| --- | --- | --- |
| Pulse | 30 seconds, plain English | Gain at least 100 net strokes in **each** 10-second split |
| Seal | 50 words, plain English | At least 100 WPM, no wrong keys and no deletions |
| Quill | A built-in long quote | At least 90 WPM with every word and mark correct at the end |
| Prompt | A fresh 300-character terminal exercise | Finish with exact text in 45 seconds or less |

**Pulse** compares the counted strokes at 10, 20 and 30 seconds. A key right on a boundary goes
into the next split. A mistake in a partial word can take away credit from a previous split.
A run of 102, 99 and 101 misses by one stroke in the middle, even at 120.8 WPM. A run of
102, 100 and 100 earns Pulse. Follow Pulse or try its challenge to see the current split as you type.

**Seal** counts a deletion even if you only removed a correct key. Deleting a word counts too.
A key that does nothing is fine. The exact time allowed depends on the length of the draw.
A 261-stroke test qualifies at 31.32 seconds. A slower test can still display 100 WPM and miss.

**Quill** accepts corrections. A long passage has over 300 characters. A long draw under
`quote any` counts too. A challenge uses the available quotes for your language and falls back
to English when needed. The badge remembers the language you actually typed.

**Prompt** starts from the badge case, the `challenge prompt` palette command or
`termitype --challenge prompt`. Each group of five has a name, a flag, a path, a number and
an assignment in a different order. Ten groups give you 50 tokens, including 30 digits and
50 punctuation marks. The text is only for typing. Nothing is executed. You can fix mistakes
and finish after 45 seconds to see how close you came. Prompt has its own best and race history.

## What counts

Finish a fresh test of the stated kind. Skills, rare feats, Pulse and Seal use the default
**English** list with numbers and symbols off. Turn on punctuation only for Shift. Racing is fine.
Pauses, repeated text, practice, custom words, idle tests and unsaved results do not qualify.
Ordinary matching tests count automatically. Prompt requires its own exercise.
You can earn several badges at once.

The count uses the same correct words, spaces and clean partial word as your WPM. A fast minute with
999 counted strokes is 199.8 WPM. The result rounds to 200, but 1K is still one stroke away.
Likewise, 312 strokes in 15 seconds is 249.6 WPM. Rocket takes 313. Accuracy uses all correct and
incorrect inputs before rounding. Backspacing a mistake keeps it in the error count.

For each unfinished badge, the case keeps its closest **single** attempt. On accuracy challenges,
fewer errors over the limit come first, then fewer missing strokes. Equal attempts keep the earlier one.
Pulse favors the smallest total shortfall, then the smallest shortfall in the weakest split.
The other trials favor clean text first, then the smallest time over the limit. A time gap rounds
up to the next hundredth of a second.

On ordinary tests, a quiet hint for a skill or rare feat appears only for a new closest attempt within 2% of the stroke
target with the accuracy requirement met, or one error over with enough strokes. Turn off
**Notifications** to skip these hints. New awards always take priority in the results header.
Trial misses stay in the case unless you follow the badge or start its challenge.

## Try a challenge

| In Badges | What happens |
| --- | --- |
| `←` `→` | Move along a row, wrapping at either end |
| `↑` `↓` | Cycle through Skills, Rare feats and Trials. Each group remembers its selection |
| `space` | Advance to the next group |
| `enter` | Start a fresh test with the required settings |
| `f` | Follow an unfinished goal or stop following it |
| `p` | Pin or unpin an earned badge |
| `1` `2` `3` | Move a pin or replace the badge in that position |
| `esc` | Cancel a replacement or go back to the previous screen, keeping any Stats filters |

When all three banner slots are full, `p` previews a replacement. Choose a slot with `←` or `→`,
then press `enter` to confirm or `esc` to cancel. The number keys act directly. Moving a pin
onto another pin swaps the two.

You can also type `challenge 1k` in the command palette or use `termitype --challenge 1k`. Press `t` on its results for a fresh attempt.
`r` repeats the same text for practice. Press `tab` to return to your usual setup.
Following a goal shows its target before matching tests and how close you came on results.
Following ends when you earn the badge. Your usual test settings and pins stay the same.
You can still press `enter` on an earned badge to challenge it again. This leaves the first
qualifying run intact. Use `termitype --list badges` for the IDs used by the command line
and [config file](config.md).

## Wear and share

Press `b` on results or use `--results banner`. The banner shows up to three earned pins in order
above today's score. With three pins, the middle badge is featured. With one or two, the first is.
Press `f` to flip the banner and inspect the first qualifying runs and their pace charts.
With no pins, badges earned on this test appear on the banner for this result only. You can
flip or share them immediately. Press `a` to open the case and choose which to keep on display.
New awards leave existing pins alone.

Neofetch can show a line of pins with any art. Turn off **Show badges** in Options to hide that line.
Choose **Featured** as the art to display the featured badge itself.

Press `s` on results to preview a text banner. Press `c` to copy exactly that text or `esc` to cancel.
Outside the preview, `c` copies the ordinary result. The banner uses the **Banner name** you choose
in Options, or `typist` if you leave it blank. It includes today's speed and accuracy and the first
speeds and test settings for the badges on the banner. `en` means English and `en+p` means English with
punctuation. Pulse includes the three split counts, Quill the passage language and Prompt the
finish time. The preview omits system details, typed text, dates and other history.

## Local records

Badges live with your results on this computer. Old results lack the exact counts and pause history
needed to qualify. Only new tests count. The case stores counters, the rule version and a short trace of
cumulative correct speed. Trials can also keep split counts, elapsed time, text length, language
and correction counts. No badge needs a replay. Turning replays off or deleting them leaves badges intact.
Turning result saving off stops new awards and progress. **Reset everything** deletes results and badges.
