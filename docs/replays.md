# Replays

termitype saves a replay of each test, so that it can work out which keys and words slow you down, and so that
you can race your earlier runs. Replays stay on your computer.

## What's in a replay

A replay has the text of the test, your timing and your mistakes.

- Correct letters are not saved, since they are the same as the text.
- For a mistake, the letter you typed is saved. After more than three mistakes in a row the letters are left
  out, in case you were typing in the wrong window.
- With `--words`, neither the text nor any letters are saved, only the positions of the mistakes.
- Tests that are not saved, such as unfinished ones, have no replay.

They are stored in the `replays` and `mistakes` tables of a SQLite database next to the settings.

## Turning them off

Turn off `Save replays` in the options of the menu, or use `--no-replays` for a single session.
Turning off replay or result saving during a test discards the recording in progress.
If you turn saving back on, recording starts with the next test so every replay is complete.

To delete the replays you already have, choose `Delete all replays` in the options, or run:

```sh
termitype --delete-replays
```

This keeps your results. Without replays there are no stats on keys and words, and when you race an earlier
run, it moves at a steady speed instead of the way you typed it.
