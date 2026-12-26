# Table data

DIME and LIME use the rows that these scripts make. The generated tables are not in the repository.

| Script | Result | Source of the rows | License |
|---|---|---|---|
| [build_cangjie_tables.py](../scripts/build_cangjie_tables.py) | `cj`, `cj5` | The files in this folder | MIT, public domain |
| [build_phonetic_tables.py](../scripts/build_phonetic_tables.py) | `phonetic`, `phoneticcomplete` | The files in this folder | MIT, public domain |
| [build_related_table.py](../scripts/build_related_table.py) | `related` | The language model of DIME, an input of the script | The license of the model. The proposal for the model of 2026-12-23 is CC BY 4.0. |
| [pack_lime_tables.py](../scripts/pack_lime_tables.py) | The download files of LIME for `cj`, `cj5`, `phonetic`, and `phoneticcomplete`, and `cj.tsv` for DIME | The files in this folder, the present LIME files, and the table 注音 of DIME. The values come from the language model of DIME. | See each table. The values have the license of the model. |
| [pack_related_table.py](../scripts/pack_related_table.py) | The file of LIME for `related` | The language model of DIME, an input of the script | The license of the model |

## Sources

The files and the license files are unchanged. Each license file comes from the same commit as the data.

| File | Project | Commit | Date of the commit | SHA-256 |
|---|---|---|---|---|
| [cangjie3-plus/cj3.txt](cangjie3-plus/cj3.txt) | [Cangjie3-Plus](https://github.com/Arthurmcarthur/Cangjie3-Plus) | `41ff4f3dcd44d286052ee2c7fde569af54be0182` | 2025-10-14 | `1cd45efb3e434d625abbaa1f5017e14ebe932e5f93681c90312d265e04cc5147` |
| [cangjie3-plus/LICENSE](cangjie3-plus/LICENSE) | The same | The same | The same | `4a8820e0f68cc6fa95586fd211172cc20d6de23a5e44fb451ed67563444f8461` |
| [cangjie5/Cangjie5_TC.txt](cangjie5/Cangjie5_TC.txt) | [Cangjie5](https://github.com/Jackchows/Cangjie5) | `c9b64e77951cba48bdfa5de8eaedd1a908666b9b` | 2026-10-18 | `ff0d00ebc91a569fdca04e93cd1239778f143a37a9a4d5d63ed523c88f372fbb` |
| [cangjie5/LICENSE](cangjie5/LICENSE) | The same | The same | The same | `cf2746abe0b37ba14fb0e735eb868d418e4d335b9040887f579da958f95ffa77` |
| [mcbopomofo/phrase.occ](mcbopomofo/phrase.occ) | [McBopomofo](https://github.com/openvanilla/McBopomofo), `Source/Data/phrase.occ` | `40785d152caab61977729654fcd8ce254ff3e8c2` | 2026-12-22 | `00984578d38b756fa85a7129c545d88dbe5c7ab4f3ae6b1d86cc6722ae2c83cc` |
| [mcbopomofo/BPMFBase.txt](mcbopomofo/BPMFBase.txt) | McBopomofo, `Source/Data/BPMFBase.txt` | The same | The same | `0acea11158afb2d4bf6e81729b427c3807c377c9656f6438221ac510ccae29bd` |
| [mcbopomofo/BPMFMappings.txt](mcbopomofo/BPMFMappings.txt) | McBopomofo, `Source/Data/BPMFMappings.txt` | The same | The same | `3343217d7ee9a679d59455d67408fd6a7eb60dbdb70e115f07591c7979fe43d4` |
| [mcbopomofo/LICENSE.txt](mcbopomofo/LICENSE.txt) | The same | The same | The same | `72ed32193b0c629def66df63791b2fb125946b593a3251380e6b949488f47b72` |
| [openvanilla/bpmf-ext.cin](openvanilla/bpmf-ext.cin) | [OpenVanilla](https://github.com/openvanilla/openvanilla), `DataTables/bpmf-ext.cin` | `4a5ccb74df46db6872353456acd6dae8de73651b` | 2026-11-26 | `5242c6e813cf42710c82378376aa59df14047db2f13fd446ffe2e64f636dae1f` |
| [babelstone/IDS.TXT](babelstone/IDS.TXT) | [BabelStone IDS](https://www.babelstone.co.uk/CJK/IDS.TXT) by Andrew West, for Unicode 16.0 | None. Downloaded on 2026-12-23. | 2025-06-27 | `cc2a0a97e6a51ed6ebe59870ef2af66e83f3c3c27387d79b4441bb2d791d78b1` |

`IDS.TXT` lists the components of each character. Its header has no condition for the use. It says: "Therefore, anyone is free to make use of the IDS data provided in this file for personal or commercial purposes without asking permission or providing attribution. I furthermore waive any copyright claims to the presentation format of the IDS data used in this file, so anyone is free to fork the file, or use it as the basis for a new IDS data set."

Cangjie3-Plus, Cangjie5, and McBopomofo use the MIT license. The header of `bpmf-ext.cin` says "License：Public Domain". A product that contains the tables must include [NOTICE.txt](NOTICE.txt).

[old_cangjie_codes.tsv](old_cangjie_codes.tsv) contains the additional codes. Their source is `data/table.txt` of [libcangjie](https://gitlab.freedesktop.org/cangjie/libcangjie), version 1.4.0, commit `98241ed512cc10e33b4b023b3022780efc49182c`. Its file `data/README.table.md` says: "The data in the ``table.txt`` file is hereby placed under the Public Domain, in the hope that is is useful." The program code of libcangjie has the LGPL, but the tables here contain no program code. The [Debian copy](https://deb.debian.org/debian/pool/main/libc/libcangjie/libcangjie_1.4.0.really.1.4.0.orig.tar.bz2) has the same `table.txt`. The SHA-256 value of `table.txt` is `a8921c7ece9e1445b4f19aa514b0b0c7545a8d53201d17ad4ab6e1e416f133f7`.

## Rules for `cj` and `cj5`

| Rule | `cj` | `cj5` |
|---|---:|---:|
| Rows in the source | 116,455 | 132,441 |
| Duplicate rows, merged | 0 | 0 |
| Rows with an x code that repeats a plain code | In the usual place | 18,716 at the end |
| Additional codes | 166 | 14 |
| Other forms of codes | 1,822 | 0 |
| **Rows in the table** | **118,443** | **132,455** |
| Characters | 102,544 | 103,602 |

- **x codes of `cj5`:** an x code repeats a plain code for a character that shares it. 已 has `su` and `xsu`. The repeated x codes are the last rows of the table, with the `basescore` -1. So they do not change the order of the other rows. LIME sorts such a row after the rows with other values, until the user selects it. Earlier versions of the table did not have these codes. An x code has five letters at most, so 劇 `yoln` has `xyoln`, but 誤 `yrrvk` can only have `xyrrv`.
- **Only an x code:** this is true for one character, 〇 with `xxxxx`. This code has its usual place.
- **x codes of `cj`:** the table keeps them.
- **Codes that start with z:** the table keeps all of them, 497 in `cj` and 1,496 in `cj5`. In `cj`, all of them are symbols, for example ※ `za`. In `cj5`, they are symbols and compatibility characters.
- **z inside a code:** the table keeps these codes, 27 in `cj` and 28 in `cj5`, for example 𠄏 `nnz` and 𢨋 `imirz`. The sources do not explain this z. It probably replaces a part that has no letter. 𢇖 `viyuz` and, in `cj`, 𣥒 `yzylm` are second codes. In `cj5`, ↑ `yyyaz` is part of the series of symbols from `yyyaa`.
- **Additional codes:** the old LIME tables had codes that the new sources do not have. The table gets such a code only if libcangjie has it in the same version and the character has one of these properties. It is one of the 10,576 common characters (27 codes in `cj`, 14 in `cj5`), or it has a frequency in the present LIME table (139 more codes in `cj`). An example is 钱 `cij`. [find_old_cangjie_codes.py](../scripts/find_old_cangjie_codes.py) makes the list.

### Other forms of codes

Some characters have two printed forms, and the versions of 倉頡 have different codes for some parts. We derived these codes from the MIT table with rules that Wikibooks 倉頡輸入法 describes. The script uses `cj3.txt` and the component list of BabelStone. It does not use the present LIME table.

| Components | Code in the source | Other form | Reason | Page |
|---|---|---|---|---|
| 今 令 倉 食 | OI 人戈 | OM 人一 | Another printed form | [特別注意](https://zh.wikibooks.org/wiki/倉頡輸入法/特別注意), section 字形問題; [倉頡之友](http://www.chinesecj.com/forum/forum.php?mod=viewthread&tid=366) |
| 虫 | LMI 中一戈 | LI 中戈 | Version 6 | [版本差異](https://zh.wikibooks.org/wiki/倉頡輸入法/版本差異) |
| 瓜 | HVIO, HVO 竹女戈人 | HIO 竹戈人 | Version 6 | The same |
| 禺 | WLBI, WLB 田中月戈 | WIB 田戈月 | Version 6 | The same |
| 廴 | NNK, NK 弓弓大 | NE 弓水 | Version 6 | The same; [倉頡之友](http://www.chinesecj.com/forum/forum.php?mod=viewthread&tid=15410) |
| 鸟 乌 | PYSM, PYM 心卜尸一; PVSM, PVM 心女尸一 | HSM 竹尸一 | Version 2 | The same |

- **Order:** these rows are in the last part of the table. Thus, the standard codes of a character come first, and a character with the standard code comes first for equal values.
- **飠 at the start of a code** keeps OI.
- **A clear difference is necessary for the first place:** a character with a derived code comes before the characters that have this standard code only if its value is 100 or more, and 10 times the highest value of these characters or more. If not, its row gets the lowest value of these characters. So 今 comes before 仃 for `omn`, but 给 stays before 牄 for `vmomr`, and 瑜 (480) stays before 琴 (1,424) for `mgomn`. A character can thus have two values.
- **New first candidates in the small set (7):** 今 `omn`, 槍 `domr`, 玲 `mgomi`, 唸 `romp`, 艙 `hyomr`, 苓 `tomi`, 伶 `oomi`.
- **New first candidates only in the full set (9):** 建 `nelq`, 萬 `twib`, 念 `omnp`, 領 `ommbc`, 令 `omni`, 蛋 `noli`, 誕 `yrnem`, 嶺 `uomc`, 狐 `khhio`. They replace rare characters outside the small set.
- **LIME packages:** the files of `cj` have the order that this rule gives. The files of `cj5` do not use the rule, because they keep their present first candidates.
- **No rule, no code:** we found no public rule for some other old codes, for example 育 `pib`, 華 `tmtq`, and 沒 `epe`. The table does not have them. 幾 `vio` is an error by the published rule.

### Small set

`--set small` keeps the first Unicode plane and the characters of HKSCS. It gives 35,832 rows for `cj` and 33,244 rows for `cj5`. It loses no character of the present LIME tables that the full table has.

The list of HKSCS is the codec `big5hkscs` of Python. This codec contains HKSCS-2004. The repository and the tables contain no copy of the list, so the Python license adds no text to a product. The characters that HKSCS got after 2004 and that are outside the first plane are only in the full set.

### Common characters

The 10,576 common characters come from the file `CNS_source.txt` in `Properties.zip` of [全字庫 (CNS11643)](https://data.gov.tw/dataset/5961). They are 4,808 common characters and 5,768 less common characters. The script uses them only as a filter. The repository does not contain this list. The additional codes come from libcangjie. The filter selected 41 of them, so this file gives the attribution of 全字庫 as a precaution:

> 數位發展部 2026 CNS11643中文標準交換碼全字庫
> 此開放資料依政府資料開放授權條款 (Open Government Data License) 進行公眾釋出，使用者於遵守本條款各項規定之前提下，得利用之。
> 政府資料開放授權條款：https://data.gov.tw/license

## Codes that the present LIME tables have and the new tables lack

The first number counts all pairs of code and character after the additions. A frequency is a present `basescore` above 0.

| Lost codes | `cj` | `cj5` |
|---|---:|---:|
| **All characters** | **893** | **855** |
| Characters with a frequency | 235 | 102 |
| The 10,576 common characters only | 88 | 160 |
| Characters that have only new codes | 519 | 29 |
| Of these, with a frequency | 137 | 0 |

In `cj5`, 309 of the 855 lost codes start with x. The source does not have them.

**Characters with only new codes.** Before the 139 additions and the other forms, 336 characters with a frequency had only new codes in `cj`. All are outside Big5. 21 of them are in the 1,000 characters with the highest present `basescore`, and all 21 are simplified forms:

| Character | Present LIME `cj` | New `cj` and `cj5` | libcangjie, version 3 |
|---|---|---|---|
| 资 | `mobo` | `iobo` | `iobo` |
| 们 | `ols` | `olis` | `ols` |
| 车 | `jq`, `pq` | `kq` | `kq` |
| 错 | `cta` | `opta` | `cta` |
| 较 | `pqyck` | `kqyck` | `kqyck` |
| 连 | `ypq` | `ykq` | `ykq` |
| 转 | `pqqvi` | `kqqni` | `kqqni` |
| 陈 | `nlpd` | `nlkd` | `nlkd` |
| 传 | `oqvi` | `oqni` | `oqni` |
| 独 | `khli` | `khlmi` | `khlmi` |
| 门 | `ls`, `ils` | `lis` | `ls` |
| 钱 | `cij` | `opij` | `cij` |
| 专 | `qvni` | `qni` | `qni` |
| 虽 | `rli` | `rlmi` | `rlmi` |
| 军 | `bpq` | `bkq` | `bkq` |
| 软 | `pqno` | `kqno` | `kqno` |
| 输 | `pqomn`, `jqomn` | `kqomn` | `kqomn` |
| 轻 | `pqnom` | `kqnom` | `kqnom` |
| 练 | `vmpnf` | `vmkvc`, `vmkvd` | `vmkvc` |
| 鸟 | `hvsm`, `hsim` | `pysm` | `pysm` |
| 呜 | `rhsm` | `rpvm` | `rpvm` |

- **Use the new form as the standard form.** Cangjie3-Plus, Cangjie5, and version 5 of libcangjie agree on it for all 21 characters. For the 336 characters, Cangjie5 agrees for 335, and version 5 of libcangjie agrees for 335. The present LIME table `cj5` also has the new form for 335.
- **Version 3 has a second form for some characters.** Version 3 of libcangjie has the old form for 137 of the 336 characters. The four in the table are 们, 错, 门, and 钱. `cj` contains both forms for these 137 characters.
- **The other forms of codes** give the old forms of 独, 虽, and 呜.
- **No source here confirms the other old forms,** for example 资 `mobo` and 车 `pq`.
- **Limit:** the sources mark no code of these 21 characters as official. The statement above uses the agreement of the sources.

## Columns

| Column | Value |
|---|---|
| `code` | One to five lowercase letters |
| `code3r`, `related` | NULL. No Cangjie search uses them. |
| `word` | One character |
| `score` | 0. The learning of the user changes it. |
| `basescore` | The supplied order. See below. |

The rows with one code are in the order of the candidates for equal values. Thus `_id` gives the order for equal values. Sort by `basescore` first, because the other forms of codes are in the last part of the table.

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
3. The source: codes of the source table, then additional codes
4. The Unicode block: basic, A to J, compatibility, symbols
5. The code point

**LIME and DIME have the same tables in the same order.** The order above is the order of `cj` in DIME and in LIME. The download files have another `basescore`, which comes from the language model of DIME and never contradicts this order. [Values of the download files](#values-of-the-download-files) has the rules. `cj5` in LIME is an exception: the present first candidate of each code stays the first.

The counts come from text in Traditional Chinese, so simplified forms have a low count or no count. The first candidate of `cj` can thus be different from the last LIME order:

| Code | First here | Count | Last LIME first | Count |
|---|---|---:|---|---:|
| `ol` | 仲 | 675 | 个 | 75 |
| `yrf` | 京 | 3,028 | 点 | 1 |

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

## Possible rule for simplified forms in the DIME seed

This rule is a suggestion. The script does not use it. `kTraditionalVariant` in [Unihan](https://www.unicode.org/reports/tr38/) (Unicode License V3) gives the traditional form of a character. The count of that form can put the characters in order after the count and the Big5 level, and before the block.

The numbers are for `cj`. They use the 3,734 codes that have two or more characters and a present LIME value above 0.

| Rule | Codes with another first character than LIME | Codes where a Big5 character loses the first position |
|---|---:|---:|
| Present rule | 161 | 0 |
| **Traditional form after the Big5 level** | **131** | **0** |
| Traditional form before the Big5 level | 105 | 29 |
| The higher count of the two forms as the first key | 50 | 82 |

The second rule changes 99 codes. It helps with rare characters and does not change `ol` and `yrf`. For users who write Traditional Chinese, 京 before 点 is a useful order. The last rule fits users who write simplified forms, but it puts 观 before 沉.

## Rules for `phonetic` and `phoneticcomplete`

`phonetic` has 99,028 rows and 81,454 characters. `phoneticcomplete` has the same rows and then 91,230 rows with phrases.

- **Characters:** all pairs of `bpmf-ext.cin` and `BPMFBase.txt`, also the private-use characters. DIME 2.0 uses the same pairs of `bpmf-ext.cin`.
- **Phrases:** the readings of `BPMFMappings.txt`. A phrase has two to four characters and a count of 10 or more in `phrase.occ`. A lower limit makes the table larger than each present LIME table.
- **Two codes for each reading of a phrase:** all keys without tones (你好 `sucl`), and the first key of each character (`sc`). LIME removes the tones before it looks for a phrase.
- **`code`:** the keys of the standard keyboard with the tone. **`code3r`:** the same keys without the tone. For a phrase, both columns have the same value.
- **`basescore`:** the same scale as `cj` and `cj5`. No row comes from the language model.

## Rules for `related`

The rows come from the word probabilities of the model file. Give the model to the script. The script prints the SHA-256 value of the model.

- **Pairs:** the first character of a phrase and the rest, a word at the start of a phrase and the rest, two characters that follow each other, and two words that follow each other. After a single character, the last group has the weight 0.1, because suggestions such as 我 → 覺得 otherwise replace the parts of common phrases.
- **Amount:** 54,000 rows after a single character, and 25,000 rows after a word of two or more characters. The first five suggestions of each single character are always in the table. No word has more than 100 suggestions. [File of related](#file-of-related) has the measurements.
- **Common phrases:** LIME knows a phrase as a whole only from the row "first character + rest", for example 公 + 開賽. Each phrase of the model with two to four characters and a count of 10 or more in `phrase.occ` has this row. These rows are not part of the limits above. The value comes from the model. Two common phrases, 后座 and 征收, have no row, because the model does not have these forms.
- **Words after a word:** two words that follow each other have the weight 0.3 after a word of two or more characters, and the value is multiplied by the square root of the length of the suggestion. Thus 今天 gives 上午 before 在.
- **Texts that are no phrases:** LIME also compares `basescore` between texts with the same reading, for example 個國 and 各國. A text of a single character and a suggestion that is no phrase gets a quarter of its value. The first 15 suggestions of each character keep their order, so such a text there stays above the next suggestion.
- **`basescore`:** the value of the pair multiplied by 100,000,000, as an integer of 1 or more. The value is the probability with the weights above. `score` is 0.
- **License:** the rows are adapted from the model, so they have its license. Older models with UD Chinese-GSD have the license CC BY-SA 4.0. Keep the rows in their own file. Do not add them to a file with the other tables. Do not commit them here.

## Download files of LIME

[pack_lime_tables.py](../scripts/pack_lime_tables.py) makes files that released LIME can import. Each `.limedb` file is a ZIP file with one SQLite file. LIME decides the names and the publication.

| File | Contents |
|---|---|
| `cj3plus`, `cj5plus` | The small set |
| `cj3plus-full`, `cj5plus-full` | The full set |
| `cj3plus-big5`, `cj5plus-big5` | Characters of Big5 |
| `cj3plus-hkscs`, `cj5plus-hkscs` | Characters of Big5 and HKSCS. `cj3plus-hkscs` also has all other characters of the present `cjhk.zip`. |
| `phonetic` | The table 注音 of DIME: 97,925 pairs, with the private-use characters |

`cj.tsv` is not a file for LIME. It has the rows of `cj` with the same new values, for the DIME seed. DIME shows each code in the same order as before.

These files are **not for the present release**. The option `--phrase-files` makes them, and they have their own list and notice:

| File | Contents |
|---|---|
| `phoneticcomplete-mcb`, `-full`, `-big5` | The small set, the full set, and the characters of Big5 of `phoneticcomplete`. The phrases have the value 0, as in the present file. |
| The same names with `-frequency` | The phrases have a value |

Run the script again after a change of the model or of a table:

```sh
python scripts/pack_lime_tables.py <output folder> --present <LIME file>... --phonetic <bpmf-ext.cin of DIME> --cangjie <Tables/cangjie-common-table.tsv of DIME> --model <model lime.db> --model-license <Phrase-LICENSE.txt of the model> <TATOEBA_CONTRIBUTORS.txt of the model>
```

These files are for LIME 7.

### Values of the download files

[lime_values.py](../scripts/lime_values.py) calculates `basescore` for `cj`, `cj5`, and `phonetic`:

1. **Amount of a character:** the sum of the probabilities of all words in the model that contain the character. A word that contains it two times counts two times. The probability of the character as a word by itself is not enough, because 什, 企, or 們 is seldom a word.
2. **Whole number:** 20 + 310,645 × amount / amount of 的, rounded. The result is 20 to 310,665. The highest value is the highest value of the last LIME files.
3. **A character without an amount:** the value is 0. The common table `cj` is an exception: if LIME has the value v above 0 for the character, the value is 2 + log2(v), rounded down. This gives 2 to 17.
4. **Values and the order of the rows:** `cj` and `phonetic` have a given order. If a later row of a code has a higher value than a row before it, these rows get a common value, the mean of log(value + 1). A private-use character gets the value of the next normal character of its code, or 0.
5. **`cj`:** each pair that is in the common table `cj` of DIME has the `basescore` of that table, also the -1 of an added row. The script stops if the common table has values of another model. The characters of the shared table come first, in the order of DIME. The pairs that only LIME has come after them. Such a pair has the value of its character from the model, or 0, but not more than the row before it. The lists of the codes that start with z keep the present order of LIME, because DIME has another order in some of them.
6. **`cj5`:** the values decide the order. For characters without an amount, the present LIME values decide it, and then their value is 0. An additional code stays below the highest normal character of the code. The present first candidate then gets the highest value of the code + 1 if it is not the first. Only this row changes. The x codes that are not in the present package keep -1.
7. **`phonetic`:** the values are those of the common table `phonetic` of DIME. The amount belongs to a pair of reading and character. A phrase gives its amount to the readings in the phrase. The model and McBopomofo have several readings for some phrases. The phrases with one reading then give the shares. The amount of a character as a word by itself has the same shares, but for 23 common characters it belongs to one reading. The list is `WORD_READINGS`. Each reading gets at least 1/1000 of the amount of the character.

The model has an amount for 6,679 characters of these tables. The repository does not contain the present LIME values, the model, or the calculated values.

**Table of DIME:** `phonetic` is `installer/bpmf-ext.cin` of [DIME](https://github.com/jrywu/DIME), SHA-256 `b3bee066c5e7d4f946ef33eb91812f4bf24df2873ea689628574c68f0602e780`. It has the pairs of `openvanilla/bpmf-ext.cin` above, but the order is different in the codes `ao6`, `c/6`, and `u6`. The script stops if the file is another one. 314 pairs of the present `phonetic.zip` are not in it. Of these, 追 `2jo`, 鏞 `m/6`, 啐 `fu7`, and 顢 `a0` have a present value.

### Rows of the download files

**The packages have some different rows from the tables above:**

- `cj` also has the short codes of punctuation marks, for example `,` for 、 and ，. They come from column 14 of `table.txt` in libcangjie: [cj_punctuation.tsv](cj_punctuation.tsv).
- `phoneticcomplete`: a phrase that LIME has stays, whatever its count. Each word that LIME has keeps its present `basescore`. A new word with a count gets the count multiplied by 0.467, and at least 2. This number is the median of present value / count.

**Present codes of 倉頡:** each file that replaces a present download keeps every pair of that download, also for characters outside its set. `cj3plus` and `cj3plus-full` keep `cj.zip`, `cj3plus-big5` keeps `cjbig5.zip`, `cj3plus-hkscs` keeps `cjhk.zip`, and `cj5plus` and `cj5plus-full` keep `cj5.zip`. `cj5plus-big5` and `cj5plus-hkscs` are new choices. They keep only the present pairs of the characters of their set. In 22 damaged rows of `cjhk.zip`, a private-use mark (U+F87D to U+F87F) follows the symbol. The file has the clean symbol under the same code. Each character of a `cj` file has all its codes of the shared table, also a character outside the set that only the present package has. The script stops if one of these codes is missing. The x codes of the present `cj5.zip` are part of the present codes, so they keep their place and their value. The other x codes of the shared table `cj5` come after all rows, with the `basescore` -1. The script reads the codes when it makes the files. The repository does not contain them. The script stops if a present code is missing, or if a first candidate of `cj5` changes. The first candidates of `cj` follow DIME, so some of them change. `files.tsv` has both counts for each file. The version ends with `-lime`, after the first characters of the SHA-256 value of the model.

**Present readings of `phoneticcomplete`:** the files of `phoneticcomplete` keep all present pairs of code and character, with the present values. Their rows come first, in the present order. Then come the new rows.

- **New readings of characters:** the value is 0, so a new reading comes after the present readings of the same code, with and without tones. Only 框 for ㄎㄨㄤ keeps its value, because this reading is clearly right. The list is `RIGHT_READINGS`. The script stops if another first candidate changes.
- **Present phrases:** 571 phrases have no reading in `BPMFMappings.txt`. They keep all present codes. For the other phrases, 11,087 present pairs are not in McBopomofo. The present file has a code for each combination of the readings of the characters, so most of these pairs are wrong, for example 學童 with ㄒㄧㄠ. 900 of them are correct: 869 have a reading (多音, 又音, 語音, 讀音, or 或讀) in two dictionaries of the Ministry of Education, and 31 have a common reading in the list `SPOKEN`, for example 說服 with ㄕㄨㄛ. The other 10,187 pairs have a wrong reading. The files keep them too, so no user loses a code. They have the value 0 and are the last rows, so they come after all other candidates of the same code. Only the LIME files have them, and the shared tables do not.
- **Order of phrases:** a present phrase comes before each new phrase of the same code if both have the value 0. In the three files `phoneticcomplete-mcb`, `-full`, and `-big5`, one order sorts the present phrases and also the new phrases. One half of the value of a phrase comes from our own texts, and one half comes from the counts of McBopomofo. Phrases with the same value keep the order without this rule. That is the present order, or for new phrases the counts of McBopomofo. The characters keep their places. The files do not contain the values. The version of these files contains the first characters of the SHA-256 value of the model, for example `-model-36a4ebf5-lime`. The `-frequency` files do not use this order.
- **Counts of our texts:** [phrase_counts.tsv](phrase_counts.tsv) has the count of each phrase in three kinds of text: news and answers of government agencies, MozTW, and Tatoeba. The texts are not in the repository, and the script does not need them. A hit counts only if the phrase starts and ends at a border of a word. The word list of 國家教育研究院 gives these borders. The counts do not include the texts that have 12 characters in a row in common with our test texts. The file has only phrases of McBopomofo. It has no names of persons and no phrases that only the present LIME packages have. [phrase_counts_NOTICE.txt](phrase_counts_NOTICE.txt) has the sources and the licenses.
- **Value of a phrase:** each kind of text has the share 1/3 of our half, so the many news texts do not decide the order alone. The value of a kind is the count divided by the number of words in that kind. Our half also has 0.1 of the probability of the best path in the language model of DIME. This path is the phrase as one word, or its parts with the pair scores. The other half is the count of McBopomofo divided by the sum of all its counts.
- **Corrections by hand:** [phrase_corrections.tsv](phrase_corrections.tsv) corrects this order for single phrases. Each line has a phrase, a tab, and `before` or `after` with another phrase, for example `關係`, tab, `before 國小`. The phrase then gets the place directly before or after the other phrase, for all its codes. A present phrase still comes before each new phrase. The file changes only the order of the rows. It does not change the counts or the model. The file has a short list of 25 corrections, which the owner of the project approved. Increase the number of `phoneticcomplete` in `PHONETIC_RULES` after a change of the corrections.

[read_moe_dictionaries.py](../scripts/read_moe_dictionaries.py) reads the dictionaries: 國語辭典簡編本 (`dict_concised_2014_20260929.zip`) and 重編國語辭典修訂本 (`dict_revised_2015_20260929.zip`) from [language.moe.gov.tw](https://language.moe.gov.tw). Their license is CC BY-ND 3.0 TW. The script only compares readings. The files and the repository contain no text from the dictionaries.

**SHA-256 values:** `files.tsv` has two values for each file. [lime_package_files.tsv](../scripts/lime_package_files.tsv) is a copy of the present `files.tsv`, the list of the files to release. [lime_phrase_files.tsv](../scripts/lime_phrase_files.tsv) is a copy of `phrase_files.tsv`, the list of the files of `phoneticcomplete`. The value of the database depends on the version of SQLite, which is in the last column. The value of the rows does not depend on it. It is the SHA-256 of UTF-8 text without a BOM: one line with the names of the columns, then one line for each row in the order of `_id`. A tab separates the fields, LF ends each line, and NULL is an empty field. The columns are `code`, `code3r`, `word`, `related`, `score`, `basescore`, or for `related`: `pword`, `cword`, `score`, `basescore`.

`NOTICE.txt` in the folder of the files goes with each file to release. It starts with the statement that the values come from the language model of DIME, 「DIME 智慧選字詞庫」, with the license CC BY 4.0 and the changes. Then it names the parts that come from the present LIME packages. The probable origin of the present 倉頡 tables is CNS11643, because 95% of their pairs are in a table with that name in its header. No document states this origin. Then comes [NOTICE.txt](NOTICE.txt) with other text for four statements that are true only for the common tables. The last part is the license and the source list of the model. There, the name "DIME 的語言模型" replaces the file name `lime.db`, because `lime.db` is the database of the app in LIME. The table `im` of each file also names the model and its license.

`NOTICE-phoneticcomplete-mcb.txt` belongs to the three files of `phoneticcomplete` with the new order of the phrases. It says where the order of the phrases comes from, and it contains the license and the sources of the model and of our counts.

## File of related

[pack_related_table.py](../scripts/pack_related_table.py) makes `related.limedb` from the model. All rows come from the model. The script only reads the model. Run it again after a change of the model:

```sh
python scripts/pack_related_table.py <output folder> --model <model lime.db> --model-license <Phrase-LICENSE.txt of the model> <TATOEBA_CONTRIBUTORS.txt of the model>
```

- **Order:** the best suggestion of the model has the highest `basescore`, so LIME shows it first. `score` is 0.
- **License:** `related-LICENSE.txt` contains the license of the model, the list of the changes, and the authors of the Tatoeba sentences. The license of these sentences (CC BY 2.0 FR) requires the names.
- **Values:** [lime_related_files.tsv](../scripts/lime_related_files.tsv) has the present numbers and SHA-256 values. The hash of the rows is explained above.
- `related-comparison.md` shows the first five suggestions of 30 common characters. Do not commit it, because it contains rows of the model.

**Hit rate:** the table shows how often the next text is in the first 1, 5, or 15 suggestions, in percent. It is the mean of five texts: news of 中央研究院, 外交部, 行政院, and 大陸委員會 with 60,000 characters each, and the test part of Tatoeba with 30,000 characters. The model does not contain the test part. The rules and the sizes were chosen with other texts: news of 國際貿易署, 國家通訊傳播委員會, and 國史館, and the development part of Tatoeba.

| Table | Rows | After a character: 1 / 5 / 15 | After a word of two or more characters: 1 / 5 / 15 | Bytes of the file |
|---|---:|---:|---:|---:|
| Present LIME | 64,326 | 15.1 / 29.7 / 36.3 | 0.2 / 0.8 / 1.7 | |
| Rules 2, model 1005ec3e | 93,456 | 16.7 / 34.4 / 45.5 | 3.2 / 8.9 / 15.3 | 1,375,884 |
| Rules 3, model 36a4ebf5 | 93,301 | 16.7 / 34.5 / 45.7 | 3.4 / 9.4 / 15.8 | 1,369,688 |
| Rules 4, model 5737f4a0 | 93,393 | not measured | not measured | 1,371,280 |
| **Rules 4, model a91f1251** | 93,396 | not measured | not measured | 1,372,506 |

Rules 4 have no filter for names. Compared with rules 3, 104 rows are new, 12 rows are gone, and 10 rows have another value. The model a91f1251 also has the new words of the news with places, offices, and contact data, for example 聯絡電話.

**Users of released LIME:** these are the results of the code of LIME at 1ec43469.

| Action | Old supplied rows | Learned rows | New rows |
|---|---|---|---|
| Update of the app | Stay | Stay | Do not arrive |
| Import of `related` | Deleted | Deleted | Arrive |
| Restore of an old backup | Return | Return from the backup | Deleted |

Thus LIME must not use its import for an update of the supplied rows. It can start with the new table and then merge the old rows with `score` > 0 and the old rows with `_id` > 64326. The merge of lime-core on the branch `jrywu/common-db` uses this rule. The new table has another number of rows, so LIME must write this number as `related_rows` into its table `lime_core`.

**Columns of `related`:** the order is `_id`, `pword`, `cword`, `score`, `basescore`. Android 6.1.38 copies the rows by position, so a file with another order exchanges the two values.

[compare_lime_packages.py](../scripts/compare_lime_packages.py) compares the new files with the present ones. It uses the search query of LIME 6.1.38.

## Version

The table `im` gets the rows `version`, `source`, `name`, and `amount`. The version has the form `lime-core-cj-6-41ff4f3dcd`: table, number of the rules, and commit of the source. Increase `RULES` in the script after each change of the rules, the counts, or the additional codes.
