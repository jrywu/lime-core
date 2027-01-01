# The sentence 車門的門片是一大片 in 大易

Measured on 1 January 2027 with lime-core `e5be752` and the model of the DIME installer.

## Problem

The user types 車門的門片是一大片 in 大易 and gets 車門的車車是一大車. Three characters are wrong.

## Cause

The cause is the data of the model.

車, 門 and 片 share one short code. In the DIME table, 門 and 片 also have a longer code each. The LIME tables that were tested have only the short code for these three characters. For each typed short code, lime-core must select the character from the model.

The model has these values. A value is a base 10 logarithm. A higher value means a more frequent word or pair.

| Text | Value |
|---|---|
| word 車車 | -6.08 |
| word 門片 | -7.36 |
| pair 的, 車 | -2.66 |
| pair 的, 門 | -3.42 |
| pair 的, 片 | none |
| pair 門, 片 | none |
| word 大車 | -5.68 |
| word 大片 | -7.41 |
| word 一大片 | -6.29 |
| pair 一, 大車 | -3.69 |
| pair 一, 大 | -2.24 |
| pair 大, 片 | -2.49 |

The scores prefer 車車 to 門片. They prefer 一 followed by 大車 to 一, 大 and 片.

These checks on copies of the model support the cause:

| Rows removed | Result |
|---|---|
| word 車車 | no change |
| word 大車 | 車門的車車是一大片 |
| pair 的, 車 | 車門的車門是一大車 |
| 車車, 大車 and the pair 的, 車 | 車門的車門是一大片 |

Position 5 (片) stays wrong in all these checks.

The table handling is correct. The build of `ddc733a`, which DIME pins at this date, gives the same result. Therefore the later changes of lime-core did not cause the fault. Older models were not compared: the two LIME databases that were tried did not open.

## Results

Each test had no learned data.

| Path and table | Short codes | Longest codes |
|---|---|---|
| 智慧選字 (DIME), Windows table | 車門的車車是一大車 | correct |
| 智慧選字, Windows table, 二碼模式 | 車門的車車是一大車 | correct |
| 智慧選字, LIME `dayi`, `dayiuni`, `dayiunip`, also with two-key codes | 車門的車車是一大車 | no longer code for 車, 門, 片 |
| 連打 with 智慧組詞 (LIME), the same three LIME tables and the Windows table | 車門的車車是一大車 | 車門的車車是一大車 |

The 智慧選字 result is the same when the script calculates after each character and when it calculates one time at the end. In 連打, the second candidate is 車門的車門是一大車.

With the Windows table, mixed codes give these results:

| Code of 門 | Code of 片 | Result |
|---|---|---|
| short | short | 車門的車車是一大車 |
| short | long | 車門的片片是一大片 |
| long | short | 車門的門車是一大車 |
| long | long | 車門的門片是一大片 |

## Buffer length

A longer buffer does not help in this case.

DIME keeps 8 characters for 大易 as the default (`SmartBufferLimit` in `src/Config.h` of DIME, setting 智慧選字保留長度). The other values are 16, 32 and 64. DIME has no unlimited value.

| Buffer | Result | Text that leaves early |
|---|---|---|
| 8 | 車門的車車是一大車 | 車門, when the user types character 9 |
| 16 | 車門的車車是一大車 | none |
| 32 | 車門的車車是一大車 | none |
| 64 (maximum) | 車門的車車是一大車 | none |

The script simulated the buffer. It sent the first phrase of the result, as DIME does. It did not run DIME.

## Learning

One use of a phrase in a copy of the model gives these results:

| Learned data | Result |
|---|---|
| 門片 used one time, or added by the user | 門片的門片是一大車 |
| 大片 used one time | 車門的車車是一大車 |
| 門片 and 大片 used one time | 門片的門片是一大車 |
| 片 corrected one time | 車門的車片是一大車 |

車門 and 門片 have the same short codes. After the user learns 門片, it also replaces 車門. The test wrote these rows directly. It did not run the learning functions of DIME.

## Test

`tests/test_dayi_sentence.py` types the sentence with 智慧選字. It reads the table and the model at run time. It skips if one of them is absent. The repository gets no row and no code of the table.

```
cargo build --release
set LIME_DB=<a lime.db with the language model>
python tests/test_dayi_sentence.py -v
```

The result at this date is one pass (longest codes) and one expected failure (short codes). Remove the `expectedFailure` mark when the model or the rules give the correct sentence.

## Proposal

No code change is proposed now.

- A ranking rule that only changes weights cannot be justified by this sentence. The model says that 車車 is more frequent than 門片, and it has no pair 門, 片.
- The general direction is better pair data in the build of the model. It needs a corpus and an accuracy measurement for whole sentences in tables with shared codes. This task did not make either one. A change that filters words or pairs must be listed in [BUILD_FILTERS.md](BUILD_FILTERS.md).
- The replacement of 車門 after the user learns 門片 needs a separate investigation.

The existing bulk check has no "after" numbers, because nothing changed. These are the current numbers for the table `dayi` of LIME, with `--sample 10` (1012 inputs, 5831 searches):

| Rule of `scripts/bulk_ld_check.py` | Inputs with a fault |
|---|---|
| 6 | 5 |
| 10 | 811 |
| 12 | 159 |
| all other rules | 0 |

This check measures the order of the 連打 list. It does not measure the accuracy of a converted sentence.

## Limits

- One sentence does not show how frequent this fault is.
- No test ran in DIME or LIME on a device.
- The tests did not include a custom phrase table or text before the sentence.
