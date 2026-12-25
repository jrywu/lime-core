# Filters in the build of the databases

[中文](BUILD_FILTERS.md)

Scripts make the word data and the input tables of DIME and LIME. This document lists each kind of data that they leave out or give a lower score. It gives the number, the reason, and the need.

## The rule

1. **While the user types, the program has no filter for words.** It changes text in only two ways: it maps the keys before the search, and it converts between traditional and simplified characters after the search. The user decides with the setting [字集查詢範圍](#字集查詢範圍-the-character-set-of-the-search) which characters the candidate list has.
2. **The build of a database can use only the filters in this list.** Each entry says what the filter leaves out, how many, why, and why it is necessary.
3. **A filter without a clear need is removed.**
4. **A filter that is not in this list does not go into a release.**

## Main points

- A build filter only decides what the supplied data contains. It does not run on your PC or phone.
- The databases have no list of blocked words. No row of `ngram` in DIME 2.0 has a mark for a blocked word.
- You can still type, select, and learn a word that the supplied data does not have. [Results in use](#results-in-use) has the tests.
- The model of DIME 2.0 has five filters by name, news, or content (M-02 to M-06). The earlier filter for names of three characters is removed, see [Removed filters](#removed-filters). It has no filter by party, political position, or attack words.
- The fourth model, for the next version, has filters for politics and attack words. See [The fourth model](#the-fourth-model).
- In our judgement, M-04, M-06, C-01, C-02, N-04, N-05, and N-08 are not necessary. N-03 is not necessary for public persons. Each entry has the reason. By rule 3, M-04, M-06, C-01, and C-02 go away in the next version of the data.

### The three judgements

- **Necessary:** without the filter, the data is wrong, cannot be used, or has personal data of private persons.
- **Useful:** without the filter, the data works, but its quality is lower or the file is larger.
- **Not necessary:** there is no clear need.

### Terms

| Term | Meaning |
|---|---|
| Model | The scores of words and word pairs. 智慧選字 of DIME and 連打 of LIME use it. |
| Word pair | Two words that follow each other, for example 今天→天氣 |
| Character pair | Two characters that follow each other |
| `related` | The data for the next words (聯想字) in LIME. It is calculated from the model. |
| `basescore` | The score for the supplied order of the candidates |
| 國教院 list | The [word frequency list](https://coct.naer.edu.tw/page.jsp?ID=41) of the National Academy for Educational Research (國家教育研究院). It is the main source of words for the model. |
| McBopomofo | The words, readings, and counts of [McBopomofo](https://github.com/openvanilla/McBopomofo) (小麥注音) |

[model_sources.json](https://github.com/jrywu/DIME/blob/jrywu/dime-2.0/scripts/model_sources.json) lists each source of the model with its original address.

## Removed filters

DIME 2.0 does not have these filters.

| Filter | What it left out | Why it is removed |
|---|---|---|
| M-01 Names of three characters | 508 words of three characters that start with a surname. A word of the 國教院 list stayed. The model had only the readings of these words. | The result was uneven for public persons. The texts of the 國教院 list are older, so 蔡英文 and 馬英九 stayed, but 蔣萬安 and 蕭美琴 were left out. The filter also left out ordinary words, for example 謝謝你 and 黃皮膚. McBopomofo is a public word list. |
| R-01 Missing names in `related` | 98 common phrases. Almost all were names. `related` takes its content from the model, so it had the gaps of M-01. A list in the script brought 7 ordinary phrases back. | The cause M-01 is removed, so the list has no use. |
| C-07 Private-use characters | 11,577 pairs of 注音 with characters that have no fixed meaning. It had an effect only on two files that are not published. | The 注音 table of DIME 2.0 and `phonetic.limedb` of LIME keep these characters. The same characters must not have two results. |

Without M-01, the model has 387 more words, and 391 readings have a higher score. No row is gone, and no score is lower. `related` has 104 new rows, and 12 rows are gone because of the limits.

**The `related` table that LIME 6 supplies still comes from an earlier model.** That model used M-01. So in LIME 6, the supplied data does not suggest 萬安 after 蔣. The name can still be typed and selected. The new `related` table is for LIME 7.

### Public persons in the present data

| Name | Model | `related` | Reason |
|---|---|---|---|
| 蔡英文, 馬英九, 陳水扁, 李登輝, 賴清德, 柯文哲, 韓國瑜, 習近平, 蔣萬安, 蕭美琴, 盧秀燕, 鄭文燦 | Yes | Yes | |
| 侯友宜 | Yes | No | The count in McBopomofo is 2, and a common phrase of `related` needs 10. |
| 沈伯洋, 徐巧芯 | Only a reading | No | The source has no count, so the score is the lowest one (M-15). |
| 鄭麗文 | No | No | The sources do not have this name. |

---

## The model of DIME 2.0

LIME uses the same model.

| Content | Rows |
|---|---:|
| Words | 188,782 |
| Word pairs | 156,480 |
| Character pairs | 111,226 |
| Readings | 147,270 |
| All | 603,758 |

Script: [build_phrase_db.py](https://github.com/jrywu/DIME/blob/71f203d/scripts/build_phrase_db.py). It also contains all lists that these filters use. The line numbers are for this version.

<!-- RELEASE: change the links to the DIME commit 71f203d and to the lime-core commit c2829a4 into links to the tags of the release. These commits are not public yet. Check the line numbers. -->
### Filters by name, news, or content

#### M-02 Names of persons in news

<!-- SCRIPT DIME model -->
- **Leaves out:** names in the news of agencies. A name beside a title, and a surname with two single characters, become the end of a sentence. For example, a text "name + 局長表示" gives only 局長表示.
- **Number:** 3,916 places in news with 1.25 million words: 2,141 by the list and 1,775 by the form. The script finds the list in the news. It has 595 names. They can belong to private persons, so this document gives only the number.
- **Reason:** the news has names of staff, citizens, and persons in interviews.
- **Without it:** only 46 more word pairs come in. 485 character pairs come and 22 go. 16 words come, and 10 of them are single characters. 9 of the word pairs show a part of a name with a title. M-11 and M-12 leave out the other names, because they need several sources.
- **Judgement: necessary, but with a small effect.** It protects the names of private persons.
- **Place:** line 106, `find_names`, and line 118, `hide_names`. Lists: `SURNAMES`, `TITLES`, `COMMON`.
- **For the user:** a name can be typed, selected, and learned. The supplied data does not suggest it.

#### M-03 News pairs that start with a surname

<!-- SCRIPT DIME model -->
- **Leaves out:** word pairs and character pairs that are only in news and start with a surname of one character, for example 林→俊秀.
- **Number:** 57 word pairs and 3,124 character pairs.
- **Reason:** the word after a surname is often a given name.
- **Without it:** 57 word pairs and 3,053 character pairs come in, and some are parts of names. The other 71 of the 3,124 character pairs are also word pairs, so they get no row of their own.
- **Judgement: useful.** 高, 白, and 石 are surnames and also ordinary characters, so the filter also leaves out ordinary pairs.
- **Place:** lines 418 and 437, option `surnames`. Lists: `SURNAMES`, `COMMON`.
- **For the user:** the parts can still be typed and selected one after the other.

#### M-04 Contact data in news

<!-- SCRIPT DIME model -->
- **Leaves out:** lines with fewer than 80 Chinese characters and with a telephone number or words such as 聯絡, 電話, 分機, 信箱, 撰稿, or 攝影. Example: 聯絡電話：02-1234-5678.
- **Number:** 440 of 23,989 lines, about 0.5% of the characters.
- **Reason:** these lines are no usual text, and they often have the name and the number of a person.
- **Without it:** 15 words come and 5 go. 65 word pairs come and 20 go. 170 character pairs come and 122 go. The new word pairs have no names. A telephone number has no Chinese character, so it never goes into the model.
- **Judgement: not necessary.** Other rules already leave out the numbers and the names. Because of this filter, 15 words do not reach the limits for a new word, for example 統一編號, 聯絡電話, and 客服專線. It goes away in the next version.
- **Place:** line 141, `contact_line`. The list is in the same line.
- **For the user:** the parts can be typed and selected. The 15 words have no row.

#### M-05 湯姆 and 瑪麗

<!-- SCRIPT DIME model -->
- **Leaves out:** the names Tom (湯姆) and Mary (瑪麗, 瑪莉, 瑪麗亞, 瑪莉亞) in the sentences of Tatoeba. They become the end of a sentence.
- **Number:** 2,532 places in 2,252 of 31,572 sentences.
- **Reason:** the examples of [Tatoeba](https://tatoeba.org) repeat these two names.
- **Without it:** 湯姆 becomes a usual next word after many words.
- **Judgement: useful.**
- **Place:** line 158.
- **For the user:** no effect. 湯姆 and 瑪麗 are still words of the model. Only the word pairs from these sentences are missing.

#### M-06 New words for events, places, and offices

<!-- SCRIPT DIME model -->
- **Leaves out:** new words from the news with a typhoon, an office of a county or city, a township or district, or a surname with an office.
- **Number:** 28 of 1,410 new words: 丹娜絲颱風, 卓院長, 南投縣政府, 唐部長, 嘉義市政府, 宜蘭縣政府, 屏東縣政府, 彰化縣警察局, 新北市政府, 林部長, 桃園市政府, 業務專區, 溪湖鎮, 澎湖縣政府, 總統賴清德, 臺中市政府, 臺南市政府, 苗栗縣三義鄉, 蔡總統, 蔡英文總統, 賴清德總統, 賴總統, 跨縣市, 鄭副院長, 青年返鄉, 高雄市政府, 高雄市美濃區, 麟洛鄉.
- **Reason:** words of the news become old.
- **Without it:** the model has 20 more words. Nothing becomes wrong. The other 8 of the 28 already come from McBopomofo: 7 are words of the model, and 桃園市政府 has a reading.
- **Judgement: not necessary.** The number is small, and names of offices and places are useful words. 業務專區, 跨縣市, and 青年返鄉 are errors of the filter.
- **Place:** line 81, `EVENT`, used in line 222. Lists: `OFFICES`, `SURNAMES`.
- **For the user:** type the text in shorter words, for example 新北市 and 政府. [Results in use](#results-in-use) has the conditions for learning.

### Technical filters

These filters do not look at the meaning of a word.

#### M-07 Limit for each news source

<!-- SCRIPT DIME model -->
- **Leaves out:** the articles of a news source after the first 250,000 Chinese characters. A hash gives the order of the articles, so the content has no influence.
- **Number:** 5,916 of 11,224 articles are used.
- **Reason:** some large agencies have very many articles.
- **Without it:** the language of a few agencies decides the pairs. We did not measure the difference in accuracy.
- **Judgement: useful.**
- **Place:** lines 25 and 152, option `limit`.
- **For the user:** no direct effect.

#### M-08 Short and repeated articles

<!-- SCRIPT DIME model -->
- **Leaves out:** articles with fewer than 10 Chinese characters, equal articles, and a repeated pair in one article.
- **Number:** not counted.
- **Reason:** a repeated notice does not make a word more common.
- **Without it:** a notice that is published many times raises its own pairs.
- **Judgement: useful.**
- **Place:** line 177, option `once`; `parse` in [model_sources.py](https://github.com/jrywu/DIME/blob/71f203d/scripts/model_sources.py).
- **For the user:** no direct effect.

#### M-09 Sentences of Tatoeba

<!-- SCRIPT DIME model -->
- **Leaves out:** sentences without a traditional form, and sentences that are reserved for tests.
- **Number:** 31,572 of 89,484 different sentences are used. 8,062 are for tests and for the choice of the settings. 48 more sentences are equal to a test sentence. The others have a character that Big5 (cp950) does not have, or no character that shows that the sentence is traditional.
- **Reason:** the model is for traditional characters. A test sentence must not be in the model, because the test result would be too good.
- **Without it:** pairs with simplified characters come in.
- **Judgement: necessary.**
- **Place:** `tatoeba` in `model_sources.py`. The list is `TCSC.cin` of DIME.
- **For the user:** no direct effect.

#### M-10 Length and smallest count of a word

<!-- SCRIPT DIME model -->
- **Leaves out:** words with more than 8 characters or with other than Chinese characters, and words that only news or Tatoeba has, one or two times.
- **Number:** 2 of 163,700 words of the 國教院 list and 9 of 147,284 readings of McBopomofo. 17,494 of 47,741 words in the texts have a count that is too small. 17,378 of them stay, because the 國教院 list has them. 116 are left out.
- **Reason:** a word with one or two places is often an error of the division into words.
- **Without it:** the model has 116 more rare characters.
- **Judgement: useful.** The number is very small.
- **Place:** line 19, `HAN`, and line 397.
- **For the user:** the characters are in the input tables and can be typed.

#### M-11 Smallest number of sources for a word pair

<!-- SCRIPT DIME model -->
- **Leaves out:** a word pair that is only in news and has fewer than 3 sources. A pair of [MozTW](https://github.com/moztw/cc0-sentences) or Tatoeba stays if it occurs one time.
- **Number:** 368,680 of 525,223 word pairs.
- **Reason:** the articles of one agency must not decide the usual language.
- **Without it:** the model has more than three times the word pairs. The additional ones come from single events, cases, and names.
- **Judgement: necessary.**
- **Place:** lines 420 to 437, options `sources`, `moztw`, `tatoeba`.
- **For the user:** the parts can still be typed and selected one after the other.

#### M-12 Smallest number of sources for a character pair

<!-- SCRIPT DIME model -->
- **Leaves out:** a character pair with only one source. In MozTW or Tatoeba, it must occur two times.
- **Number:** 190,017 of 319,152 character pairs.
- **Reason:** the same as for M-11.
- **Without it:** characters that are beside each other by chance change the selection.
- **Judgement: necessary.**
- **Place:** lines 420 to 440, options `characters`, `single`, `tatoeba_single`.
- **For the user:** the parts can still be typed and selected one after the other.

#### M-13 Conditions for a new word

<!-- SCRIPT DIME model -->
- **Leaves out:** texts of neighbour words that are not enough like a word, for example 進行檢查. A new word needs 12 places, 3 sources, 2 to 6 characters, a strong connection, and different texts before and after it. A text that starts or ends with a word such as 的, 是, 在, or 進行 is left out too.
- **Number:** 1,410 texts pass, and 1,382 of them also pass M-06. 7 of these have the lowest score in McBopomofo, so by M-15 they get no word row, for example 短網址. We did not count the others, because each group of neighbour words is a possible word.
- **Reason:** most neighbour words do not make one word.
- **Without it:** parts of sentences become words.
- **Judgement: necessary.**
- **Place:** line 190, `new_words`. Lists: `STOP`, `UNITS`.
- **For the user:** type the parts one after the other.

#### M-14 Words in simplified or old forms

<!-- SCRIPT DIME model -->
- **Leaves out:** a word with a simplified character that Big5 also has, for example 關系. The correct form must be at least 10 times more common. The script also changes 57 old forms into the usual forms of Taiwan before it counts, for example 够 into 夠.
- **Number:** 26 words, and 6 word pairs with them: 之后, 余杭, 余生, 制作, 制劑, 制成, 制法, 制造, 午后, 后宮, 后座, 客制化, 對于, 強征, 征收, 御制, 燒制, 由于, 系數, 聯系, 肢体, 訂制, 長于, 關系, 餅干, 魚干. In the news, 784 characters get the usual form.
- **Reason:** to give no suggestion with a wrong form.
- **Without it:** the model has 25 more words, 6 more word pairs, and 4 more readings, for example 由于, 制造, and 余生.
- **Judgement: useful.** It makes errors: 后座 (the seat of a queen) and the place 余杭 are missing too.
- **Place:** line 53, `FORMS`; line 60, `WORD_FORMS`; line 340, `wrong_words`.
- **For the user:** the characters can be typed and selected one by one. 注音 does not find 后座, 征收, 聯系, and 肢体 as whole words, because their readings are left out too. The input tables lose no character.

#### M-15 Rare words only for 注音

<!-- SCRIPT DIME model -->
- **Leaves out:** the row for the other input methods of a McBopomofo word with the lowest score. The row for 注音 stays. Example: 掃碼.
- **Number:** 45,958 words have only a row for 注音.
- **Reason:** 倉頡, 行列, and 大易 look for words by the first character. Too many rare words would fill the list.
- **Without it:** these rare words come into all input methods.
- **Judgement: useful.**
- **Place:** line 415, option `rare`.
- **For the user:** 注音 finds the whole word. With another input method, type the characters first. [Results in use](#results-in-use) has the conditions for learning.

---

## `related`

`related` has 93,393 rows. It uses only the model, and no row of the old next words of LIME.

Script: [build_related_table.py](https://github.com/jrywu/lime-core/blob/c2829a4/scripts/build_related_table.py).

#### R-02 Limits for the number of suggestions

<!-- SCRIPT lime-core, tables -->
- **Leaves out:** suggestions with a low score.
- **Number:** the model can give 481,993 rows. These are the limits:

  | Limit | Value | Left out |
  |---|---:|---:|
  | Suggestions after one character or word | 100 | 172,827 rows. This affects only 897 characters or words, for example common characters. |
  | Rows after a character | 54,000 | 105,731 of 159,731 rows |
  | Rows after a word | 25,000 | 124,435 of 149,435 rows |

  The first 5 suggestions of each character always stay. Then 14,393 common phrases come in without a limit. A common phrase has two to four characters and a count of 10 or more in McBopomofo.
- **Reason:** the size of the file and the time of a search on a phone.
- **Without it:** the file has five times the rows. Most of the additional ones are seldom used.
- **Judgement: useful.** The values come from a comparison of the file size and the number of correct suggestions.
- **Place:** lines 23, 26, and 28, `CHARACTER_ROWS`, `WORD_ROWS`, `COMMON`, `LONGEST`, `FIRST`, `MOST`.
- **For the user:** the parts can still be typed and selected one after the other. The supplied next words do not show the suggestions that are left out.

#### R-03 Lower scores for texts that are no phrase

<!-- SCRIPT lime-core, tables -->
- **Lowers:** if a character and its suggestion make no phrase, the score is multiplied by 0.25. Example: 個 + 國. The first 15 suggestions of each character keep their order.
- **Number:** 6,961 of the 68,393 rows after a character are no phrase.
- **Reason:** LIME compares texts with the same reading by this score. 個國 must not come before 各國.
- **Without it:** a text that is no phrase comes before a phrase with the same reading.
- **Judgement: necessary.** It removes no row.
- **Place:** line 35, `OTHER_WEIGHT`, `FIXED`; line 69, `lower_other_texts`.
- **For the user:** only the order changes.

---

## `basescore` and the scores of characters

Scripts: [lime_values.py](../scripts/lime_values.py), [build_hanconvert_text.py](../scripts/build_hanconvert_text.py).

#### B-01 Characters that the model does not have

<!-- SCRIPT lime-core -->
- **Lowers:** characters that no word of the model contains. Their score is 0 or a small value below 20. Example: the rare character 𠀀.
- **Number:** `cj` of DIME 2.0 has 119,087 rows. 106,425 have the score 0, 3,581 have 1 to 19, and 1,143 have -1. The value -1 is the sign of a code that was added later. Such a row is always last in its code.
- **Reason:** without a count, there is no good score.
- **Without it:** the scores would have no basis.
- **Judgement: necessary.** It removes no character. The score is the sum of the probabilities of all words with the character.
- **Place:** `whole_number` in `lime_values.py`; `character_scores` in `build_hanconvert_text.py`.
- **For the user:** common characters come first. Rare characters are still in the list.

---

## Input tables

The tables of 行列 and 注音 in DIME 2.0 have each row of their `.cin` source files. There is no filter. The table of 大易 is not supplied. DIME uses the file of Windows.

Script for 倉頡: [build_cangjie_tables.py](https://github.com/jrywu/lime-core/blob/c2829a4/scripts/build_cangjie_tables.py). The source for version 3 (`cj`) has 116,455 rows, and the source for version 5 (`cj5`) has 132,441 rows.

#### C-01 Codes that start with z

<!-- SCRIPT lime-core, tables -->
- **Leaves out:** the codes of the source that start with z. Most of them are symbols, for example ‘ with `za`.
- **Number:** 497 rows of `cj` and 1,496 rows of `cj5`.
- **Reason:** these are codes for symbols that the source made. They are not 倉頡 codes of characters.
- **Without it:** symbols appear after the key z.
- **Judgement: not necessary.** DIME 2.0 already adds 556 rows with codes that start with z. The download files of LIME keep the symbols too.
- **Place:** line 215.
- **For the user:** a table without these codes cannot give these symbols with z. DIME 2.0 can.

#### C-02 Second codes with a z inside

<!-- SCRIPT lime-core, tables -->
- **Leaves out:** a code with a z inside, if the character has another code without z.
- **Number:** 2 rows of `cj` and 1 row of `cj5`, for example `viyuz` of 𢇖.
- **Reason:** the source does not explain this z.
- **Without it:** there are 2 rare codes or 1 rare code more.
- **Judgement: not necessary.** The number is very small, and the codes do no harm.
- **Place:** line 218.
- **For the user:** the other code gives the character.

#### C-03 Repeated x codes of version 5

<!-- SCRIPT lime-core, tables -->
- **Leaves out:** an x code of `cj5` that repeats a plain code. 已 has `su` and `xsu`, and `xsu` is left out.
- **Number:** 18,716 rows. 〇 is the only character that has only an x code, and it keeps this code.
- **Reason:** the plain code already gives the character.
- **Without it:** the table is 17% larger and has no additional character.
- **Judgement: useful.**
- **Place:** line 226.
- **For the user:** each character still has a code. A person who uses x codes must use the plain code.

#### C-04 Old codes without a license

<!-- SCRIPT DIME -->
- **Leaves out:** codes that are only in the old edition 94.2 of CNS11643, for example `apku` of 晓.
- **Number:** 269 of 1,412 old codes. The other 1,143 are in the table. The [complete list](https://github.com/jrywu/DIME/blob/71f203d/txt/cangjie-codes-not-selected.tsv) is public.
- **Reason:** we found no license for the old edition. The present edition of the agency does not have these codes.
- **Without it:** we distribute data without a license.
- **Judgement: necessary.**
- **Place:** line 127, `select`, in [select_cangjie_codes.py](https://github.com/jrywu/DIME/blob/71f203d/scripts/select_cangjie_codes.py).
- **For the user:** each of the 269 characters has another code. The old code does not find it.

#### C-05 Character sets of 倉頡 (only for the download files of LIME)

<!-- SCRIPT lime-core, tables -->
- **Leaves out:** some rare characters, for example 𠀀, in the smaller files. The user selects the file.
- **Rule and number:** the table has the numbers of the lime-core tables. DIME uses the full set. The download files of LIME also keep all earlier codes of LIME, so LIME publishes the number for each file.

  | Set | Characters that stay | `cj`: out | `cj`: stay | `cj5`: out | `cj5`: stay |
  |---|---|---:|---:|---:|---:|
  | Full | All | 0 | 117,944 | 0 | 112,242 |
  | Small | The basic plane of Unicode, and the characters of HKSCS-2004 (the additional characters of Hong Kong) | 82,112 | 35,832 | 78,998 | 33,244 |
  | HKSCS | Big5 and HKSCS-2004 | 96,439 | 21,505 | 92,180 | 20,062 |
  | Big5 | Big5 | 101,916 | 16,028 | 97,275 | 14,967 |

- **Reason:** many phones have no font for these characters and show an empty box. A smaller file is also faster.
- **Without it:** each person must download the full file.
- **Judgement: useful, if the full file is also available.**
- **Place:** line 97, `SETS`, used by `build`.
- **For the user:** with a smaller file, 倉頡 cannot give the characters that are left out. The full file can.

#### C-06 Phrases in the 注音 table of LIME

<!-- SCRIPT lime-core, tables -->
- **Leaves out:** phrases with more than 4 characters or with a count below 10 in the table `phoneticcomplete`.
- **Number:** of 142,645 phrases, 3,619 are longer than 4 characters, and 93,502 have a small count. 45,524 stay. The limit does not apply to a phrase that LIME already has.
- **Reason:** the size of the file.
- **Without it:** there are three times the phrases.
- **Judgement: useful.** No published file uses it at present.
- **Place:** lines 29, 30, and 73 of [build_phonetic_tables.py](https://github.com/jrywu/lime-core/blob/c2829a4/scripts/build_phonetic_tables.py).
- **For the user:** the characters can be typed one by one.

**Steps for the files of LIME that do not look at the meaning** ([pack_lime_tables.py](https://github.com/jrywu/lime-core/blob/c2829a4/scripts/pack_lime_tables.py)): 314 pairs of the earlier `phonetic.zip` of LIME are not in the new `phonetic.limedb`. The earlier `cjhk.zip` has 22 damaged rows. The script removes the private-use mark from them and keeps the clean symbol. In `phoneticcomplete`, 10,187 pairs have a wrong reading. They and most new readings have the score 0, so they come last. [phrase_corrections.tsv](https://github.com/jrywu/lime-core/blob/c2829a4/data/phrase_corrections.tsv) changes the order of a few phrases by hand.

---

## Emoji

Script: [build_emoji_data.py](../scripts/build_emoji_data.py). The source is `emoji-test.txt` of Unicode 17.0, with 5,225 rows. 1,914 emoji are supplied.

#### E-01 Skin tones

<!-- SCRIPT lime-core -->
- **Leaves out:** the emoji with a skin tone, for example 👍🏽. The emoji without a tone, 👍, stays.
- **Number:** 2,030 complete emoji, and 875 incomplete forms of them.
- **Reason:** a search for 讚 would show the same hand six times.
- **Without it:** the list is two times as long.
- **Judgement: useful, but with a disadvantage.** The user cannot select a skin tone in DIME or LIME.
- **Place:** line 90.
- **For the user:** the emoji search cannot give a skin tone. The emoji panel of the system can.

#### E-02 Repeated forms and parts

<!-- SCRIPT lime-core -->
- **Leaves out:** incomplete forms of the same emoji, and the parts for skin and hair.
- **Number:** 397 forms and 9 parts.
- **Reason:** Unicode recommends the complete form.
- **Without it:** the same emoji appears two times.
- **Judgement: necessary.** No emoji is missing.
- **Place:** line 90.
- **For the user:** no effect.

---

## Conversion between traditional and simplified characters

The source is [OpenCC](https://github.com/BYVoid/OpenCC) 1.4.2. The conversion changes only the text for the application. It removes no candidate. The table of characters has 3,078 pairs from 繁 to 簡 and 3,873 pairs from 簡 to 繁.

#### H-01 Characters without a font

<!-- SCRIPT lime-core -->
- **Leaves out:** a conversion with a result outside the basic plane of Unicode, for example 㗲→𠵾. The table of words leaves out such words too.
- **Number:** 190 characters from 繁 to 簡, and 28 from 簡 to 繁.
- **Reason:** many systems have no font for these characters.
- **Without it:** a rare character becomes an empty box.
- **Judgement: useful.**
- **Place:** line 93 of [build_han_table.py](../scripts/build_han_table.py); line 196 of [build_han_words.py](../scripts/build_han_words.py).
- **For the user:** these characters keep their form.

#### H-02 One result for each character

<!-- SCRIPT lime-core -->
- **Leaves out:** the second result and all later results of a character. For example, 发 can be 發 or 髮.
- **Number:** 996 characters from 繁 to 簡 and 276 from 簡 to 繁 have several results. There are also 87 corrections, all in [corrections.txt](../src/han/corrections.txt).
- **Reason:** a conversion of single characters cannot ask the user.
- **Without it:** there is no clear result.
- **Judgement: necessary.** The conversion with words uses the text around a character, for example 头发→頭髮.
- **Place:** `rows` and `corrections` in `build_han_table.py`.
- **For the user:** the conversion of single characters can give a wrong character.

#### H-03 Words that do not change the result

<!-- SCRIPT lime-core -->
- **Leaves out:** a word rule, if the result without it is the same.
- **Number:** 1,950 of 89,003 rules stay from 繁 to 簡, and 28,713 of 96,094 rules from 簡 to 繁.
- **Reason:** the size of the file.
- **Without it:** the file is larger, and the results are the same.
- **Judgement: useful.**
- **Place:** line 126, `necessary`, in `build_han_words.py`.
- **For the user:** no effect.

The file `hanconvert.txt` for LIME 6 also leaves out characters outside the basic plane, because LIME 6 reads one UTF-16 unit at a time. The place is line 94 of `build_hanconvert_text.py`.

---

## Index of 快拼 (only for LIME)

#### Q-01 Length of a word and number of codes

<!-- SCRIPT lime-core -->
- **Leaves out:** single characters and words with more than 8 characters. A word has at most 64 short codes.
- **Number:** no word has more than 8 characters. Of 182,756 words, only 凹凹凸凸 has more than 64 codes. It keeps the first 64.
- **Reason:** characters with several readings give very many codes.
- **Without it:** the present data is almost the same.
- **Judgement: useful.**
- **Place:** lines 20 and 22 of [build_quick_index.py](../scripts/build_quick_index.py).
- **For the user:** no effect that a person can see.

---

## The fourth model

The fourth model is for a version after DIME 2.0. It is not published. It has 754,093 rows. It uses the filters M-02 to M-14 above, and it adds word pairs from [speeches in the 立法院](https://data.ly.gov.tw) and from [news of 新北市](https://data.ntpc.gov.tw), and the start and end of sentences.

The script is a new version of `build_phrase_db.py` with the option `FAIR`. The lists are in `neutral_words.py`. Both files become public before a release with this model. The numbers below are from the model before M-01 was removed. The model is made again before a release, so the numbers will change.

**Scope:** N-02 to N-06 leave out only new data from the 立法院 and 新北市. DIME 2.0 has 156,480 word pairs. 539 of them are not in this model, and 519 of these go because of the limit of 300,000. None of the 539 is a political pair.

**Other steps, which do not look at the meaning:**

- A character pair stays only if its second character is in `CODE_CHARACTERS`. Because of this, 109,077 of the 111,226 character pairs of DIME 2.0 go.
- The list of wrong forms, `MORE_WORD_FORMS`, is longer than in M-14. It is the main reason why 44 words of DIME 2.0 are not in this model, for example 推荐, 精致, and 庄稼.
- M-15 is almost not used: only 722 words have only a reading, and 712 of them because of the rule for names (N-08).
- The counts of topics that are too common in Tatoeba and in the two new sources are lower.

The two sources have 1,077,720 different word pairs. These are the steps:

| Step | Left out | Remaining |
|---|---:|---:|
| 5 or more places and 3 or more texts (N-01) | 449,453 | 628,267 |
| Two single characters (N-01) | 53,099 | 575,168 |
| First step for names and parties (N-02, N-05) | 12,887 | 562,281 |
| Only in speeches of the 立法院 (N-01) | 146,377 | 415,904 |
| Second step for names (N-03) | 1,005 | – |
| Politics and attack words (N-04 to N-07) | 615, and 4 of them are also in the line above | 414,288 |

Then the script joins them with the earlier word pairs, and it keeps the 300,000 pairs with the largest effect on the selection. This limit leaves out 216,466 pairs.

#### N-01 Counts, single characters, and the limit

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** rare word pairs, pairs of two single characters, pairs that only speeches have, and pairs above the limit.
- **Number:** see the table.
- **Reason:** speeches have spoken language and the habits of single members. The file must also stay small.
- **Without it:** the model has several times the word pairs.
- **Judgement: useful.**
- **Place:** `official_pairs`, `limit_pairs`; options `official_places`, `official_texts`, `support`, `pairs`.
- **For the user:** the parts can still be typed and selected one after the other.

#### N-02 Names of speakers and persons in the texts

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** names of members, officials, and persons in the news, and word pairs that can be a part of a name, for example 市長→林.
- **Number:** 12,174 word pairs in the first step. The rules of M-02 also apply to the two sources.
- **Reason:** each part of a record starts with the name of the speaker. The news has names of private persons.
- **Without it:** parts of names become common word pairs.
- **Judgement: necessary.** It protects the names of private persons, and it repairs errors of the division into words.
- **Place:** `official_part`, `hidden_names`, `shows_name`, `official_pairs`.
- **For the user:** the parts can still be typed and selected one after the other.

#### N-03 Lists of names

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** new word pairs, starts, and ends with a name of the lists. The names, the parties, and a surname with a title also get no higher score.
- **Number:** 1,005 word pairs, and 1,239 of 58,739 words at the start or end of a sentence. 1,080 of the 1,239 are names, parties, or a surname with a title.
- **Lists:** `PEOPLE` has 218 public persons. `GIVEN_NAMES` has 199 given names. The 2,894 surnames are from the statistics of the 內政部. The list of candidates in the elections of 2022 has 18,397 names, and this document gives only their number.
- **Reason:** to connect no criticism from a speech with a person.
- **Without it:** new word pairs have names of public persons.
- **Judgement: not necessary for public persons, useful for private persons.** N-02 already handles the speakers. A person must choose the list of public persons, so it misses new persons and is uneven like the earlier M-01.
- **Place:** `Neutral.person`, `Fair.person`, `Fair.shows_name`, `keeps_score`.
- **For the user:** the parts can still be typed and selected one after the other.

#### N-04 Attack words and disputed topics

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** new word pairs with an attack word, a disputed topic, or an accusation. The rule is the same for each party. Example: a position such as 支持→核電.
- **Number:** N-04 to N-07 together have 615 word pairs. About 560 of them belong to N-04.
- **Lists:** `ATTACKS` 74, `DISPUTED` 54, `MORE_DISPUTED` 119, `STANCES` 12, `TOPICS` 15, `ACCUSATIONS` 124, `MORE_ACCUSATIONS` 93, `BLAMED` 66, `POLITICAL` 162, `COMPANIES` 34, `DISPUTED_PAIRS` 44.
- **Reason:** a debate in the 立法院 is no usual writing. The next words appear without a request, so we did not want to suggest an attack.
- **Without it:** about 560 more pairs at this step. In the finished model, 298 word pairs come, and 293 others go because of the limit. 85 starts and 98 ends come too.
- **Judgement: not necessary.** The selection does not need it. A person must choose the lists, so they cannot be fully neutral. The number is also very small.
- **Place:** `Neutral.attack`, `Fair.attack`, `hides`.
- **For the user:** the parts can still be typed and selected one after the other.

#### N-05 Parties

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** new word pairs with the name of a party or a usual slogan of a party. The name of a party gets no higher score. Example: a party name→主席.
- **Number:** 713 in the first step and 4 later.
- **Lists:** `PARTIES` has 22 parts, `PARTY_NAMES` 62, `PARTY_PAIRS` 17.
- **Reason:** no party gets higher scores because its members speak more.
- **Without it:** in the finished model, only 20 word pairs come, and 20 others go. Later steps remove the rest.
- **Judgement: not necessary.** Party names are usual words of the news. A limit for each source, as in M-07, can handle a different number of speeches.
- **Place:** `PARTIES`, `official_pairs`, `Fair.attack`, `keeps_score`.
- **For the user:** the parts can still be typed and selected one after the other. The word pairs of DIME 2.0 stay.

#### N-06 Groups of people beside insults

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** new word pairs of an insult and a group by origin, sex, nationality, or disability.
- **Number:** 40.
- **Lists:** `GROUPS` 185, `INSULTS` 181.
- **Reason:** the next words must not put a group of people beside an insult without a request.
- **Without it:** an insult can appear after the name of a group.
- **Judgement: useful.**
- **Place:** `Fair.attack`.
- **For the user:** the parts can still be typed and selected one after the other.

#### N-07 Old terms for people

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** new word pairs, starts, and ends with an old or insulting term for people.
- **Number:** 8 word pairs.
- **List:** `OLD_TERMS` 98.
- **Reason:** the same as for N-06.
- **Without it:** in the finished model, 7 word pairs come, and 5 others go. 15 starts and 15 ends come too.
- **Judgement: useful.** The number is very small.
- **Place:** `Fair.attack`, `Fair.hides`.
- **For the user:** the parts can still be typed and selected one after the other.

#### N-08 Given names

<!-- SCRIPT DIME, fourth model -->
- **Leaves out:** a word of three characters that looks like a name gets no higher score when it is common in the texts. It starts with a surname, and it has the form of the earlier M-01, or its last two characters are a common given name. Ordinary words are an exception, for example 謝謝你. The present file also has no word row for these words, because it was made before M-01 was removed.
- **Number:** in the present file, 712 of these words have only a reading, for example 蔣萬安. The script finds 11 common given names in McBopomofo. There is no list by hand.
- **Reason:** the news and the speeches raise the scores of single persons.
- **Without it:** names that are common in the texts get a higher score. We did not count them.
- **Judgement: not necessary.** The reason is the same as for the removal of M-01: the result is uneven for public persons. N-02 already handles the names of speakers and private persons.
- **Place:** `like_name`, `given_names`, `person_name`.
- **For the user:** 注音 finds the whole word. With another input method, type the characters first.

---

## Results in use

The program has no filter for words. A word that the supplied data does not have can be typed, selected, learned, and added.

We tested 注音, 倉頡, and 行列 30 with the engine of DIME 2.0, copies of `lime.db`, and the codes that DIME uses. This test did not open a DIME window. The numbers in the table are for 注音, 倉頡, and 行列, in this order.

| Tested words | Number in the test | First result of 智慧選字 after one selection | Then 聯想字 has the rest of the word after its first character |
|---|---:|---:|---:|
| The 508 words that the earlier M-01 left out | 503, 508, 508 | All | 502, 507, 507 |
| Public persons: 蔣萬安, 蕭美琴, 盧秀燕, 侯友宜, 鄭麗文, 沈伯洋, 徐巧芯 | 7, 7, 7 | All | All |
| The 47 words that M-06 and M-14 leave out and that the model does not have | 47, 47, 47 | All | All |
| 1,000 random words that M-15 leaves out | 996, 1,000, 1,000 | All | All |
| The 1,176 words in the lists of the fourth model. 165 of them are not words of the model | 1,174, 1,176, 1,176 | All | All |

- The test of 注音 has 11 fewer words, because a character is not in the default character set, or the table does not have the reading.
- 聯想字 shows at most 50 suggestions. After one use, 葛天氏 is not in the first 50 yet.
- For the first two lines, we also tested an added phrase and an own list of 聯想詞. After that, each word is in the list of 智慧選字.
- After the user types one of these words after 今天 one time, 聯想字 shows it after 今天. Before the test, none of them was there. So DIME also learns a word pair that the data does not have.

Other results:

- **Learning does not change the order of the candidates.** The characters of the table and the supplied words keep their places. A word that 智慧選字 learned comes at the end of the list. Between learned words, the longer one comes first.
- **All 1,143 rows that 倉頡 got later are in the candidate list.** For 6 of them, the user must select the character one time before 智慧選字 uses it automatically: `grp` 憙, `iyyj` 䢏, `kdd` 痲, `mogf` 㷳, `xi` 丶, and `xi` 广.
- **The emoji include the flags of countries.** The setting for the character set has no effect on emoji. Windows draws a flag as two letters. An emoji that the font of the system does not have is not in the list.
- **After the restore of a LIME backup, words of at most 8 characters keep their learning.** Longer words are not added, and DIME shows their number.
- 智慧選字 learns Chinese words of 2 to 8 characters. DIME does not learn in password fields, in private windows, and in Microsoft Store apps.

Not tested: these words in 大易 and 自建, and the password field of a real application.

### 字集查詢範圍 (the character set of the search)

This is a setting of the user. It decides by character set and reading which characters the candidate list has. It does not look at words, and it has no relation to the build filters.

| Input method | Choice | Rows in the lists | Characters in the lists |
|---|---|---:|---:|
| 注音 | Big5 繁體中文 (default), 手動選字 and 聯想預選 | 14,149 | 13,103 |
| 注音 | Big5 繁體中文 (default), 智慧選字 | 17,077 | 13,101 |
| 注音 | Unicode ExtA | 35,564 | 27,256 |
| 注音 | Unicode ExtAB | 97,925 (all) | 81,259 (all) |
| 倉頡 | 完整字集 (default) | 119,087 (all) | 102,592 (all) |
| 倉頡 | Big5 繁體中文 | 16,547 | 13,485 |
| 大易, table of Windows | 完整字集 (default) | 23,254 (all) | 20,894 (all) |
| 大易, table of Windows | Big5 繁體中文 | 14,973 | 13,060 |
| Main table of 行列 30 | Unicode Ext-A (default) | 32,851 (all) | 28,567 (all) |
| Main table of 行列 30 | Big5 (繁體中文) | 16,299 | 14,079 |

- **In 手動選字 and 聯想預選, the default of 注音 gives exactly the candidate lists of DIME 1.3.** Each code has the same characters in the same order. So it does not show 2,931 readings that 1.3 did not have, for example ㄅㄚˋ for 把. It keeps 彞, 酶, and 鴴, which 1.3 had. 智慧選字 and the other choices use all readings.
- 堃 and 喆 are not in Big5. To type them with 注音, select Unicode ExtA or Unicode ExtAB.
- 自建 has 完整字集 (default) and Big5 繁體中文. The table of the user decides the number of characters.
- 行列 also has choices with larger extensions, and 行列 40. If 打滿四碼自動上字 is on with a Big5 choice, some candidates do not appear.

## Source of the numbers

The numbers come from the scripts, fixed copies of the sources, and `lime.db` of DIME 2.0. The date is 2026-12-26. The model of DIME 2.0, `related`, and the fourth model from a new calculation are equal to the files in each row. For the entries M, the numbers in "Without it" are the differences of a new calculation without the filter.
