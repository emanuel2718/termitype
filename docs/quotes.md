# Quotes

The quotes are in `assets/quotes`, one file for each language. The name of the file is the name of the language,
without a size: `english.txt` is for `english` and `english_5k`. A quote is a line with the text and a line with
its source, and between two quotes there is an empty line:

```
Call me Ishmael. Some years ago - never mind how long precisely - having little or no money in my purse ...
-- Moby Dick, Herman Melville
```

## Which ones can be added

- **It has to be in the public domain**, as termitype comes with an open source license. That is the case if the
  author died more than 70 years ago and the book is older than 95 years. Translations have an author of their
  own. Quotes from songs, films and newer books can not be added.
- **Copy it word for word from the book**, for example from [Project Gutenberg](https://www.gutenberg.org), and not
  from a list of quotes. Those are often wrong about what was said, or by whom.
- It has at least 10 words and at most 640 characters.
- Use characters that are on a keyboard: `"` and `'` instead of `“` and `’`, ` - ` instead of `—`, `oe` instead of
  `œ`.
- There should be at least two short ones (up to 100 characters), two medium ones (up to 300) and two long ones in
  each language.

The build fails if the format is wrong, and `cargo test quotes` checks the rest.
