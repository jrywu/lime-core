# Table data

DIME and LIME use the rows that [build_cangjie_tables.py](../scripts/build_cangjie_tables.py) makes from these files. The generated tables are not in the repository.

## Sources

The files and the license files are unchanged. Each license file comes from the same commit as the data.

| File | Project | Commit | Date of the commit | SHA-256 |
|---|---|---|---|---|
| [cangjie3-plus/cj3.txt](cangjie3-plus/cj3.txt) | [Cangjie3-Plus](https://github.com/Arthurmcarthur/Cangjie3-Plus) | `41ff4f3dcd44d286052ee2c7fde569af54be0182` | 2025-10-14 | `1cd45efb3e434d625abbaa1f5017e14ebe932e5f93681c90312d265e04cc5147` |
| [cangjie3-plus/LICENSE](cangjie3-plus/LICENSE) | The same | The same | The same | `4a8820e0f68cc6fa95586fd211172cc20d6de23a5e44fb451ed67563444f8461` |
| [cangjie5/Cangjie5_TC.txt](cangjie5/Cangjie5_TC.txt) | [Cangjie5](https://github.com/Jackchows/Cangjie5) | `c9b64e77951cba48bdfa5de8eaedd1a908666b9b` | 2026-10-18 | `ff0d00ebc91a569fdca04e93cd1239778f143a37a9a4d5d63ed523c88f372fbb` |
| [cangjie5/LICENSE](cangjie5/LICENSE) | The same | The same | The same | `cf2746abe0b37ba14fb0e735eb868d418e4d335b9040887f579da958f95ffa77` |
| [mcbopomofo/phrase.occ](mcbopomofo/phrase.occ) | [McBopomofo](https://github.com/openvanilla/McBopomofo), `Source/Data/phrase.occ` | `40785d152caab61977729654fcd8ce254ff3e8c2` | 2026-12-22 | `00984578d38b756fa85a7129c545d88dbe5c7ab4f3ae6b1d86cc6722ae2c83cc` |
| [mcbopomofo/LICENSE.txt](mcbopomofo/LICENSE.txt) | The same | The same | The same | `72ed32193b0c629def66df63791b2fb125946b593a3251380e6b949488f47b72` |

All three projects use the MIT license. A product that contains the tables must include [NOTICE.txt](NOTICE.txt).

[old_cangjie_codes.tsv](old_cangjie_codes.tsv) contains the additional codes. Their source is `data/table.txt` of [libcangjie 1.4.0](https://gitlab.freedesktop.org/cangjie/libcangjie), which is in the public domain. The file came from the [Debian copy](https://deb.debian.org/debian/pool/main/libc/libcangjie/libcangjie_1.4.0.really.1.4.0.orig.tar.bz2). The SHA-256 value of `table.txt` is `a8921c7ece9e1445b4f19aa514b0b0c7545a8d53201d17ad4ab6e1e416f133f7`.

## Rules for `cj` and `cj5`

| Rule | `cj` | `cj5` |
|---|---:|---:|
| Rows in the source | 116,455 | 132,441 |
| Duplicate rows, merged | 0 | 0 |
| Rows with private-use characters, removed | 0 | 0 |
| Rows with a code that starts with z (symbols), removed | 497 | 1,496 |
| Rows with an x code, removed | Kept | 18,716 |
| Additional codes | 27 | 14 |
| **Rows in the table** | **115,985** | **112,243** |
| Characters | 102,150 | 102,151 |

- **x codes of `cj5`:** an x code repeats a plain code for a character that shares it. 已 has `su` and `xsu`. The table omits the x code, because the plain code gives the character too. An x code has five letters at most, so 劇 `yoln` has `xyoln`, but 誤 `yrrvk` can only have `xyrrv`.
- **Only an x code:** this is true for one character, 〇 with `xxxxx`. The table keeps this code.
- **x codes of `cj`:** the table keeps them.
- **Additional codes:** the old LIME tables had codes that the new sources do not have. The table gets such a code only if the character is one of the 10,576 common characters and libcangjie has the code. [find_old_cangjie_codes.py](../scripts/find_old_cangjie_codes.py) makes the list.

## Columns

| Column | Value |
|---|---|
| `code` | One to five lowercase letters |
| `code3r`, `related` | NULL. No Cangjie search uses them. |
| `word` | One character |
| `score` | 0. The learning of the user changes it. |
| `basescore` | The supplied order. See below. |

The rows are in the order of the candidates. Thus `_id` gives the order for equal values.

## Scale of `basescore`

`basescore` is an integer. A higher value is better.

| Value | Meaning |
|---|---|
| 0 | No count. The character is not in Big5. |
| 1 | No count. The character is in Big5. |
| 2 to 615,176 | The count in `phrase.occ` plus 1 |

These keys give the order of the characters with one code:

1. The count, higher first
2. Big5: common characters (A440 to C67E), then less common characters, then all others
3. The Unicode block: basic, A to J, compatibility, symbols
4. The code point

**LIME** sorts by `score`, `basescore`, and `_id`. It also uses `basescore` for phrases that it makes from two codes:

- It ignores a second character with a value below 2. A character without a count is thus in the list, but not in a phrase.
- It limits the value of a character to the range 120 to 200. The counts have nearly the same size as the present LIME values. For example, 我 has 137,358 here and 123,003 in LIME.

**智慧選字** does not read `basescore`. It gets the characters in the order of the list, and the first one wins if the language model gives equal values. Do not give `basescore` to the graph in `scores`. That field contains logarithms.

**Do not use a second scale.** `cj` and `cj5` use the same counts.

## Order without 全字庫

The plane of 全字庫 (CNS11643) is a possible second key, but its license needs its own attribution text. The Big5 order gives nearly the same result. The numbers are for `cj`, with all codes that have two or more characters.

| Comparison with the plane of 全字庫 | Codes |
|---|---:|
| Codes with two or more characters | 17,005 |
| Same first character | 14,970 (88%) |
| Same complete list | 13,973 (82%) |
| Different order of the Big5 characters | **0** |

All differences are between characters outside Big5 without a count. For them, the block order replaces the planes 3 to 15.

## Version

The table `im` gets the rows `version`, `source`, `name`, and `amount`. The version has the form `lime-core-cj-1-41ff4f3dcd`: table, number of the rules, and commit of the source. Increase `RULES` in the script after each change of the rules, the counts, or the additional codes.
