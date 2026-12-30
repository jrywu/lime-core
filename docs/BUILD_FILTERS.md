# Filters in the build of the language model database

This document describes only how we build the language model database of lime-core at development time. It does not describe the runtime code of lime-core.

The database is made from public sources: a word frequency list, the reading table and word counts of McBopomofo, government news and answers to questions, and the example sentences of MozTW and Tatoeba. In this document, "news" means the news and the answers. The build does not use all of this text. This document lists every filter: what it leaves out, how much, and why.

## Rules

1. The build uses only the filters in this list.
2. Each filter has a clear need.
3. A filter that is not in this list does not go into a release.

## Summary

The database has no list of blocked words, and no filter for politics, parties, or offensive words. Three filters concern names. The other filters concern the quality of the text and the size of the data.

A word that is left out can still be typed, selected, and learned.

| Filter | Leaves out | Need |
|---|---|---|
| [M-02](#m-02-names-of-persons-in-news) | Names of persons in news | Protects private persons |
| [M-03](#m-03-pairs-that-start-with-a-surname) | News pairs that start with a surname | Keeps parts of names out |
| [M-05](#m-05-tom-and-mary) | Tom and Mary in the Tatoeba sentences | Two names are repeated too often |
| [M-07](#m-07-limit-for-each-news-source) | News above a limit for each source | No agency decides the language |
| [M-08](#m-08-short-and-repeated-articles) | Short and repeated articles | A repeated text counts once |
| [M-09](#m-09-example-sentences) | Tatoeba sentences that are not clearly traditional, and test sentences | Correct characters, honest tests |
| [M-10](#m-10-very-long-and-very-rare-words) | Very long and very rare words | Removes errors |
| [M-11](#m-11-word-pairs-with-few-sources) | Word pairs with few sources | Keeps only general language |
| [M-12](#m-12-character-pairs-with-few-sources) | Character pairs with few sources | Keeps only general language |
| [M-13](#m-13-conditions-for-new-words) | Groups of words that are not a new word | Keeps parts of sentences out |
| [M-14](#m-14-wrong-character-forms) | Words in a wrong character form | Correct spelling |
| [M-15](#m-15-rare-words-only-for-注音) | Rare words, except for 注音 | Short lists |
| [R-02](#r-02-limits-for-the-number-of-suggestions) | Suggestions with a low score | Size of the file |
| [R-03](#r-03-lower-scores-for-texts-that-are-not-a-phrase) | Nothing. It lowers a score | Correct order |

The scripts mark each filter with the same ID: [build_phrase_db.py](https://github.com/jrywu/DIME/blob/0baf567eb81d52d71785afbd513e6b96419a9952/scripts/build_phrase_db.py) and [model_sources.py](https://github.com/jrywu/DIME/blob/0baf567eb81d52d71785afbd513e6b96419a9952/scripts/model_sources.py) for M, and [build_related_table.py](https://github.com/jrywu/lime-core/blob/92e966ffa39cdff0743217e5f322c18dd78e2505/scripts/build_related_table.py) for R.

## The language model

The model gives a score to words and to pairs of words or characters that follow each other.

| Content | Rows |
|---|---:|
| Words | 188,812 |
| Word pairs | 156,525 |
| Character pairs | 111,274 |
| Readings | 147,270 |
| Total | 603,881 |

### Filters for names

#### M-02 Names of persons in news

- **What:** The build cuts the text at a name. From "name + 局長表示" it uses only 局長表示. It finds a name beside a title and then cuts at each place of that name. It also cuts at a surname with two single characters. A name that is in the frequency list stays.
- **How much:** 3,996 places in news with 1.26 million words.
- **Why:** The news names staff, citizens, and people in interviews. They can be private persons. The build found 607 names, and we do not publish them.
- **Effect:** Small. Without this filter, the model would have 47 more word pairs. Nine of them show part of a name with a title.

#### M-03 Pairs that start with a surname

- **What:** Word pairs and character pairs from news that start with a surname of one character, for example 林→俊秀. A pair stays if the MozTW sentences have it, or if it occurs often enough in the Tatoeba sentences.
- **How much:** 57 word pairs and 3,130 character pairs.
- **Why:** The text after a surname is often a given name.
- **Side effect:** 高, 白, and 石 are surnames and also ordinary characters. Some ordinary pairs are left out too.

#### M-05 Tom and Mary

- **What:** The names 湯姆 and 瑪麗 (also 瑪莉, 瑪麗亞, and 瑪莉亞) in the Tatoeba example sentences. The build cuts the sentence at the name.
- **How much:** 2,532 places in 2,252 of 31,572 sentences.
- **Why:** These sentences use the two names again and again. Without this filter, 湯姆 would follow many words.
- **Effect:** Both names are still words of the model.

### Filters for the quality of the text

#### M-07 Limit for each news source

- **What:** Articles of one source after its first 250,000 Chinese characters. A hash of the text gives the order of the articles.
- **How much:** The build uses 5,907 of 11,224 articles.
- **Why:** Some agencies have very many articles. Without a limit, their language would decide the pairs. We did not measure the effect on accuracy.

#### M-08 Short and repeated articles

- **What:** Repeated articles, and articles with fewer than 10 Chinese characters. In one article, each pair counts once.
- **How much:** 482 repeated and 26 short articles of 11,732. In the articles that the build uses, 141,402 repeated word pairs and 520,760 repeated character pairs do not count.
- **Why:** A notice that is published many times does not make its words more common.

#### M-09 Example sentences

- **What:** Tatoeba sentences that are not clearly in traditional characters, and sentences that we keep for tests and settings.
- **How much:** The build uses 31,572 of 89,484 sentences. 8,062 are kept for tests and settings, and 48 are the same as a sentence for tests or settings.
- **Why:** The model is for traditional characters. A test with sentences from the model would give a result that is too good.

#### M-10 Very long and very rare words

- **What:** Words with more than 8 characters, or with a character outside the two basic Unicode blocks of Chinese characters. Also words that occur only once or twice in all texts, if the frequency list and the MozTW sentences do not have them.
- **How much:** 2 words of the frequency list, 9 readings, 117 rare words, and 865 McBopomofo entries of one character. Of these, 823 are rare Chinese characters and 42 are signs.
- **Why:** A word that occurs once or twice is often an error in the division of the text into words.

#### M-11 Word pairs with few sources

- **What:** Word pairs that occur only in news, and in fewer than 3 sources. A pair stays if it occurs in the example sentences.
- **How much:** 368,643 of 525,231 word pairs.
- **Why:** These pairs come from single events, cases, and names. They are not general language. Without this filter, the model would have more than three times as many word pairs.

#### M-12 Character pairs with few sources

- **What:** Character pairs that occur in only one source. A pair stays if it occurs at least two times in the MozTW or the Tatoeba sentences.
- **How much:** 189,976 of 319,164 character pairs.
- **Why:** Characters can stand beside each other by chance.

#### M-13 Conditions for new words

The build looks for new words: two or three words in the news or the example sentences that together make one word.

- **What:** Every group that does not meet all conditions:
  - It has 2 to 6 characters and is not a word yet.
  - It does not start or end with certain common words. For a group of 2 characters, this applies only if it also starts with 之, 句, 層, 字, 圖, 項, 件, 時, or ends with 第, 許, or 止.
  - It occurs at least 12 times, in at least 3 sources.
  - Its parts belong together: an association value of at least 2, or 1.5 if it occurs at least 50 times in at least 6 sources.
  - Different words occur before and after it: a variety of at least 0.5 on each side.
  - It does not contain a name of three characters that M-02 found.
- **How much:** 1,420 of 1,273,138 different groups become new words. The table shows the first condition that a group fails.

  | Condition | Groups of two words | Groups of three words |
  |---|---:|---:|
  | Length | 684 | 45,432 |
  | Is a word already | 1,211 | 4 |
  | First or last word | 172,007 | 351,875 |
  | Fewer than 12 times | 344,196 | 349,594 |
  | Fewer than 3 sources | 2,571 | 750 |
  | Parts do not belong together | 2,892 | 50 |
  | Too little variety | 375 | 77 |
  | Contains a name | 0 | 0 |
  | **New word** | **1,295** | **125** |

- **Why:** Most words that follow each other are part of a sentence and not one word.

#### M-14 Wrong character forms

- **What:** Words with a simplified character in place of the correct one, for example 關系 for 關係. The correct form must be at least 10 times more common.
- **How much:** 26 words: 之后, 余杭, 余生, 制作, 制劑, 制成, 制法, 制造, 午后, 后宮, 后座, 客制化, 對于, 強征, 征收, 御制, 燒制, 由于, 系數, 聯系, 肢体, 訂制, 長于, 關系, 餅干, 魚干. The build also leaves out 6 word pairs and 4 readings with these words.
- **Why:** The database must not suggest a wrong form.
- **Side effect:** Two correct words are left out too: 后座 (the seat of a queen) and the place 余杭.
- **Also:** Before it counts, the build changes 57 simplified, Japanese, and old print forms into the usual forms of Taiwan, for example 够 into 夠. This changes 784 characters in the news.

#### M-15 Rare words only for 注音

- **What:** Words with the lowest score in the reading table, for example 掃碼. The database has them for 注音 (Bopomofo) and not for 倉頡 (Cangjie), 行列 (Array), and 大易 (Dayi).
- **How much:** 45,958 words.
- **Why:** The other three input methods find words by the first character. Rare words would make these lists too long.

## Suggestions for the next word

The table `related` has the suggestions for the next word (聯想字). The build calculates its 93,396 rows from the language model and the McBopomofo word counts.

#### R-02 Limits for the number of suggestions

- **What:** Suggestions with a low score.
- **How much:** The model could give 482,122 rows. There are three limits:

  | Limit | Rows that stay at most | Rows left out |
  |---|---:|---:|
  | After one character or word | 100 | 172,901 |
  | After all single characters | 54,000 | 105,758 |
  | After all words | 25,000 | 124,463 |

  The first 5 suggestions of each character always stay. The build then adds 14,396 common phrases.
- **Why:** A phone needs a small file and a fast search. Without these limits, the table would be five times as large, with rows that are seldom used.

#### R-03 Lower scores for texts that are not a phrase

- **What:** If a character and its suggestion do not make a phrase, the score is multiplied by 0.25. An example is 個 + 國. The first 15 suggestions of each character keep their order. No row is left out.
- **How much:** 6,953 of the 68,396 rows after a single character.
- **Why:** The score also ranks texts with the same reading. 個國 must not come before 各國.

## Other build steps

These steps check the data or set scores. They do not look at the meaning of a word.

Rows that the build cannot use:

- Words with a count of 0 in the frequency list: none.
- Readings with an unknown symbol, or with more or fewer syllables than characters: none.
- McBopomofo characters without a reading that no other source adds: 14,844. Of these, 12,922 have a count of 0 there. 110 of them are also among the 117 rare words of M-10.
- Text that is not in the two blocks of M-10: the build cuts the text there. No pair crosses a cut.
- Character pairs that `related` cannot score, because McBopomofo has no count for the first character: 137.
- Word pairs that `related` cannot score, because the first word has no score: 19.
- `related` divides a word after its first character, or after a beginning that is also a word. It does not use the other 33,839 of 283,932 places.

Scores that the build sets lower:

- Words that get their score from the McBopomofo counts: 0.5 points less.
- Words that get their score from the news and example sentences: 1 point less.
- Character pairs that only add to the word pairs: 1 point less.
- Pairs from news count half as much as pairs from the example sentences.
- All word pairs and character pairs get the usual correction for small counts: the build takes 0.75 from the count of each pair, and adds 20 to the total count of the first word or character.
- In `related`, a suggestion from a word pair has a weight of 0.1 after a word of one character, and 0.3 after a longer word. A suggestion from the parts of one word has no such weight.
