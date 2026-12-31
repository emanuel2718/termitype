# The rules of the typing test

termitype follows [Monkeytype](https://github.com/monkeytypegame/monkeytype) with its default settings,
so that you can compare your results. This page lists the rules, and at the end where termitype differs.
It describes Monkeytype as of December 2026.

## Results

- **WPM** counts the characters of correct words with their spaces, and the word you are in if it is
  right so far. Five characters are a word. A Korean character counts as the letters that it is made of, so
  `한` is three. A Chinese one is one, which means that the numbers are lower than in other languages.
- **Raw WPM** counts everything that you typed, right or wrong.
- **Accuracy** is the share of key presses that were right. Correcting a mistake does not undo it.
- **Consistency** says how steady you were. It compares the raw speed of each second, with the same
  curve as Monkeytype (`kogasa`).
- **Characters** are `correct/incorrect/extra/missed`. The space that leaves a wrong word is one of the
  incorrect ones.
- Speed is measured at each full second. If a test ends between two, the last part counts from half a
  second on.
- The live WPM changes once a second and starts at 0.

A result is shown but not saved if

- the test is shorter than 15 seconds or 10 words,
- you typed nothing in the last 5 seconds, or
- you repeated a test with the same words. Your own words are the same every time, so they count once
  each time you start termitype.

## Typing

- The clock starts with your first key. Keys after the end of the test do not count.
- `Space` goes to the start of the next word, wherever in the current word you are. At the start of a
  word it does nothing and does not count.
- The last word ends by itself once it is right. With a mistake in it, it ends with `Space`, so there is
  a chance to fix the last letter.
- `Backspace` goes back to the previous word if there is a mistake in it, but not if it is right.
- `Ctrl+Backspace`, `Ctrl+W` and `Alt+Backspace` delete the word. `Ctrl+H` does too, as that is what many
  terminals send for the first one.
- Pasting does nothing during a test. On Windows and in terminals that do not tell what is pasted
  (bracketed paste) it still looks like typing.
- A word takes up to 20 extra letters, 21 if a space follows it. An extra letter that would push the word
  to the next line is ignored.
- A word that you leave with a mistake is underlined, also if the only mistake is extra letters.
- An accented letter such as `é` counts once whether the keyboard sends it in one piece or as `e`
  followed by an accent. After composing letters, termitype omits any remaining zero-width marks
  and formatting characters from the test and the score.
- Characters that look the same are the same, such as `'` and `’` or `-` and `–`. Any kind of space is a
  space. The wide marks of Chinese and Japanese are the same as the narrow ones, so `，` and `,` are both
  right. So is the character that their input methods and the Korean one type with the key of a symbol, such
  as `【` for `[`. In Chinese there is no `^` and no `_`, as each of them would be two characters.

## Words

- A word does not come again until there were two others.
- A timed test never runs out of words.
- Punctuation makes sentences: capital letters at the start, `.` `?` `!` at the end, and commas, quotes,
  brackets, dashes, colons and contractions, as often as in Monkeytype. Spanish gets its `¿` and `¡`, Chinese and Japanese get
  marks such as `。`, and in French some marks are words of their own.
- Numbers replace one out of ten words and have one to four digits.
- Without these settings there is no punctuation and there are no numbers in the text. Only code keeps
  its punctuation.

## Looks

- While you type there is only the text, your progress and your speed. The rest comes back after the
  test.
- Text that you have not typed yet is dim, what you typed is bright, and mistakes are red.
- The caret glides from letter to letter, if the terminal can show images.
- The graph in the results shows your speed, raw speed and mistakes over time. If you beat your best
  result with the same settings, there is confetti.

## Where termitype differs

- **Limits.** Monkeytype rejects results above 350 WPM or below 75% accuracy to keep its public
  leaderboard clean. Yours is only for you, so they are saved.
- **Pausing.** Opening a menu pauses the test and stops the clock.
- **Going back.** You can go back to lines that scrolled out of view.
- **Restarting.** `Tab` restarts at once, which is a setting in Monkeytype. `Tab` and then `Enter` works
  too.
- **After the test.** Keys are ignored until you stop typing, so that none of them does anything with the
  result.
- **Racing.** There is nobody to race against until you ask for it, like the pace caret in Monkeytype.
  That one moves at a steady speed. Your ghost is a recorded run with all its breaks and mistakes.
- **Practicing missed words.** Each of them comes four times, up to 50 words in total. The result is not
  saved.
- **Your own words.** `--words` takes any text, and the result says `Custom`. Whitespace between the words
  does not matter, as there is no way to type it. Each text has a best result and ghosts of its own.
- **Symbols.** `--symbols` does not exist in Monkeytype.
- **Spanish.** With punctuation, sentences can also end with a full stop.
- **The caret.** It is faster: most of the way takes 40 ms. In Monkeytype it takes 85 to 100 ms.
- **Quotes.** They are passages from books in the public domain, see [quotes.md](quotes.md). Short ones have up
  to 100 letters, medium ones up to 300, and longer ones are long. In Monkeytype there is a fourth length for
  more than 600.

There are no difficulties, funboxes or zen mode, and no settings such as `strict space`,
`stop on error`, `confidence mode` or `freedom mode`.

## For developers

The tests for these rules are in `src/tracker.rs`, `src/builders/lexicon_builder.rs` and
`tests/screen.rs`.
