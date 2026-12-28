# The rules of the typing test

termitype follows [Monkeytype](https://github.com/monkeytypegame/monkeytype) with its default
settings. This page lists what that means, what used to be different, and what still is. It was
checked against Monkeytype's source in December 2026.

Each rule has a test, most of them at the end of `src/tracker.rs` and
`src/builders/lexicon_builder.rs`.

## Typing

| Rule | Before |
| :--- | :--- |
| Space goes to the start of the next word, wherever in the current word you are. | After extra letters, or after any letter outside of ASCII, it landed in the wrong place. |
| Space at the start of a word does nothing and does not count. | Same |
| The last word ends by itself once it is right. With a mistake in it, it ends with space, so there is a chance to fix the last letter. | It ended with its last letter, right or wrong. |
| Keys after the end of the text are ignored. | termitype crashed with `Invalid character position` and the result was lost. |
| Keys after the time is up are ignored, and a 30 second test takes 30 seconds. | Up to one frame more. |
| A word takes up to 20 extra letters, 21 if a space follows it. | 19 |
| An extra letter that would push the word to the next line is ignored. | The text jumped. |
| Backspace goes back to the previous word if there is a mistake in it, but not if it is right. | Same |
| `Ctrl+Backspace`, `Ctrl+W` and `Alt+Backspace` delete the word. `Ctrl+H` does too, as that is what many terminals send for the first one. | Missing |
| A word that is left with a mistake is underlined, also if the only mistake is extra letters. | Extra letters alone did not count. |
| Characters that look the same are the same, such as `'` and `’` or `-` and `–`. Any kind of space is a space. | The words with them could not be typed on most keyboards. |

## Results

| Rule | Before |
| :--- | :--- |
| **WPM** counts the characters of correct words with their spaces, and the word you are in if it is right so far. Five characters are a word. | Counted correct letters of wrong words as well. |
| **Raw WPM** counts everything that was typed. | Similar |
| **Accuracy** is the share of key presses that were right. A correction does not undo the mistake. | Corrected mistakes did not count. |
| **Consistency** is Monkeytype's `kogasa` curve of the variation of the raw speed in each second. | A straight line that ends at zero, over the average speed since the start instead of the speed in each second. |
| **Characters** are `correct/incorrect/extra/missed`. The space that leaves a wrong word is one of the incorrect ones. | It was not counted. |
| Speed is measured at each full second. If a test ends between two, the last part counts from half a second on. | Whenever a frame happened to be drawn. |
| The live WPM changes once a second and starts at 0. | It showed 120 after one letter. |
| A test does not count if it has less than 15 seconds or 10 words, if nothing was typed in the last 5 seconds, or if it is a repetition of the same words. | Such results went to the leaderboard. They are still there, but those that are too short are not your best any more. |

## Looks

| Rule | Before |
| :--- | :--- |
| While you type there is only the text, its progress and your speed. The rest comes back after the test. | Everything stayed on the screen. |
| Text that you have not typed yet is dim, what you typed is bright, and mistakes are red. | Untyped text was the brightest thing on the screen, and typed text was green. |
| The caret glides from letter to letter, if the terminal can show images. It takes 100 ms in Monkeytype and 85 at its fastest. Here nine tenths of the way take 40 ms. | It jumped. |
| The results show speed, raw speed and mistakes over time, and the characters as `correct/incorrect/extra/missed`. | Speed only |
| They tell you if you beat your best result with the same settings, with confetti. | Missing |

## Words

| Rule | Before |
| :--- | :--- |
| None of the last two words comes again. | Only the last one |
| Punctuation makes sentences: capital letters at the start, `.` `?` `!` at the end, and commas, quotes, brackets, dashes, colons and contractions at Monkeytype's rates. Spanish gets its `¿` and `¡`. | One random character at the end of some words |
| Numbers replace one out of ten words and have one to four digits. | One digit at the end of some words |
| Without punctuation and numbers there are none in the text, except for code. | Some lists had them. |
| A timed test never runs out of words. | It ended early for anybody faster than 360 WPM. |

## Where termitype differs on purpose

- `--symbols` does not exist in Monkeytype.
- `--words` takes any text. Whitespace between the words does not matter, as there is no way to type
  it, and the result says `Custom`.
- You can pause by opening a menu, and the clock stops.
- Monkeytype rejects results above 350 WPM or below 75% accuracy to keep its public leaderboard
  clean. Yours is local, so they are saved.
- Monkeytype does not let you go back to a line that scrolled off the page. termitype scrolls back.
- `Tab` restarts at once, which is a setting in Monkeytype. `Tab` and then `Enter` still works.
- Keys are ignored after the end of a test until you stop typing, so that none of them does anything
  with the result.
- There is nobody to race against until you ask for it, like the pace caret in Monkeytype. Your ghost
  is a recorded run with all its breaks and mistakes. The pace caret moves at a steady speed.
- Practicing missed words uses each of them four times, up to 50 words, and the result does not
  count.
- There are no difficulties, funboxes, quotes or zen mode, and no settings such as `strict space`,
  `stop on error`, `confidence mode` or `freedom mode`.
