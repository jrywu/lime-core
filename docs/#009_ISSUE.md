# Issue 9: the English words in the common lime.db

- Issue: https://github.com/jrywu/lime-core/issues/9
- Target branch: `jrywu/lime-core-common`

## Need

LIME 7 suggests English words from a list of 100,000 words. All products use one `lime.db`, so the words belong in its table `dictionary`.

## Change

- `scripts/build_common_seed.py` needs `--words`. It accepts only the word file with the SHA-256 in the script, puts the words into `dictionary` with the score 0, and writes `words_data` into `metadata`. Another list needs a larger `WORDS_DATA`.
- `lime_model_renew` and the upgrade of a database bring the words into a database in use, if `words_data` of the supplied file is larger or the table is empty. The counts and the own words of the user stay, and no word is doubled. After a stop, the next call finishes the work.
- A supplied file without words changes nothing.
- An old search index with the name `dictionary` from LIME up to 6.1.15 is replaced. It has no counts.

## Still open

- No supplied `lime.db` has the words yet.
- Before such a file is published, the public list of build filters gets the three rules of the word list, and the license files name the source.

## Tests

- `renew::words::tests` covers a stop and a second call, counts and own words of the user, a newer list, the old search index and the upgrade of a complete database.
- `tests/test_common_seed.py` covers the words in the seed and refused word files.
- LIME 7 used both changes on top of `36b0f45`: the complete iPhone suite passed (1,505 tests), and the first start, backup, search and database tests on Android passed.
