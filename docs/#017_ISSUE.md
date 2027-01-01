# Issue 17: a rare known phrase comes before a frequent one in 連打

- Issue: https://github.com/jrywu/lime-core/issues/17
- Target branch: `jrywu/lime-core-common`

## Problem

In 注音, the keys `5j/cj` gave 中胡 and 忠和 before 中華, with the supplied `lime.db` and nothing learned.

## Cause

`src/ld/known.rs` put each known phrase with complete codes before each known phrase with a started last code. The score did not count between the two groups. `cj` is a complete syllable (ㄏㄨ), so 中胡 (score -7.21) was before 中華 (-4.18, ㄏㄨㄚˊ).

## Change

- If the list has both groups, the score alone gives the order of the two groups. The text before the input changes this score, as in the search.
- The rows of the table keep their order. A row counts with the best score of itself and of the rows after it.
- A phrase that fits only with another reading still comes later.
- If the list has both groups, two parts that are only a known pair come after them. Otherwise they keep their place among the predictions.
- The change is also in the tables without tones.
- The C interface does not change.

## Result with the supplied lime.db

| Keys | First ten before | First ten after |
|---|---|---|
| `5j/c` | 中華 中和 重獲 中火 種花 中橫 中環 忠厚 重話 重畫 | 中華 中和 重獲 中火 種花 中橫 中環 忠厚 重話 重畫 |
| `5j/cj` | 中胡 忠和 中華 重獲 中火 種花 中環 重話 重畫 中化 | 中華 重獲 中火 種花 中環 重話 重畫 中化 種活 種回 |
| `5j4b` | 注入 駐日 住入 住日 助人 植物人 祝融 助燃 著人 著讓 | 注入 助人 植物人 祝融 駐日 助燃 助弱 住人 住入 住日 |
| `vu0b` | 陷入 先入 顯然 現任 先人 鮮肉 仙人 鮮乳 賢人 先讓 | 顯然 陷入 現任 先人 鮮肉 仙人 鮮乳 賢人 先讓 閒人 |
| `vu;5` | 象徵 相知 香織 相紙 鄉誌 香紙 鄉鎮 鄉長 相助 想找 | 象徵 鄉鎮 鄉長 相助 相中 相撞 相知 襄助 向著 香調 |
| `is32` (大易) | 植物 植生 木 植 桿 植物人 植物性 植物園 植物油 植物學家 | 植物 植生 木 植 桿 植物人 植物性 植物園 植物油 植物學家 |
| `gru01` (快拼 on) | 時間表 事件簿 時間不 事件不 時間被 時間並 事件 實踐 時間 是 | 時間表 事件簿 時間不 事件不 時間被 時間並 事件 實踐 時間 是 |

## Bulk check

`scripts/bulk_ld_check.py` has a new rule 12: a known phrase is before another one that has a score at least 1.0 higher (ten times as frequent). Both have a typed key for each character and take all keys. The numbers are inputs with the fault.

| Rule | Before | After |
|---|---|---|
| 3 no result takes all keys, the first takes fewer | 1669 | 1669 |
| 4 known complete phrase missing or after place 3 | 490 | 542 |
| 5 other reading before own reading | 18 | 10 |
| 6 target lost or falls after a correct key | 5500 | 5390 |
| 10 result that leaves keys before a longer word | 110680 | 110680 |
| 11 rule 5 for longer words | 3491 | 3491 |
| 12 clearly rarer phrase first | 69300 | 29725 |

Rules 1, 2 and 9 stay 0.

Rule 12 by layout, 注音 (before, after):

| Layout | With tones | Without tones |
|---|---|---|
| Standard | 3574, 452 | 4846, 704 |
| 倚天 | 3574, 452 | 4846, 704 |
| 倚天26 | 5409, 510 | 6402, 1128 |
| 許氏 | 5791, 588 | 6254, 989 |

Target places (before against after):

| Tables | Better | Worse |
|---|---|---|
| 注音 | 27845 | 3031 |
| Without tones | 8936 | 644 |

## What is worse

- Rule 4 rose from 490 to 542. The rise is in 注音. All 79 inputs with codes of all characters that are newly after place 3 were checked. In 77 of them, each lower score before the target belongs to a table row. In 2 (標誌), the keys use a reading that is not the own one of the phrase. A value of 490 or lower needs a move of table rows, or an order that is not by score.
- Places get worse where a more frequent phrase now comes first. Most changes in the list below are one to three places.
- In `wb`, 318 targets with complete codes get a later place, and in `scj` 63.
- No joined text of two words falls.
- Rule 12 stays high in the tables without tones, for example `wb` 6570 and `scj` 3152. The causes there are not classified.

### The 30 most frequent phrases that get better

| Phrase | Score | Table | Keys | Place before | Place after |
|---|---|---|---|---|---|
| 我們 | -2.20 | phonetic/hsu/toneless | `xhm` | 8 | 1 |
| 沒有 | -2.62 | phonetic/hsu/toned | `mhje` | 24 | 1 |
| 因為 | -2.63 | wb | `/n.` | 64 | 55 |
| 自己 | -2.65 | phonetic/eten26/toneless | `qg` | 58 | 1 |
| 他們 | -2.65 | ez | `o'o` | 6 | 4 |
| 什麼 | -2.75 | phonetic/hsu/toneless | `cgm` | 12 | 1 |
| 時候 | -2.76 | wb | `/,/` | 42 | 3 |
| 這樣 | -2.80 | phonetic/hsu/toned | `jgje` | 11 | 1 |
| 然後 | -2.81 | phonetic/hsu/toneless | `rmh` | 7 | 1 |
| 台灣 | -2.86 | phonetic/eten26/toneless | `ex` | 74 | 2 |
| 覺得 | -2.87 | phonetic/eten26/toneless | `guwd` | 13 | 1 |
| 現在 | -2.88 | phonetic/eten26/toneless | `cemq` | 6 | 1 |
| 可能 | -2.91 | phonetic/eten26/toned | `krjn` | 4 | 1 |
| 知道 | -2.93 | phonetic/hsu/toned | `jjd` | 5 | 1 |
| 表示 | -2.94 | wb | `mm/m,m` | 15 | 4 |
| 如果 | -2.95 | wb | `n/nm` | 17 | 5 |
| 比較 | -2.97 | wb | `mnm` | - | 73 |
| 這些 | -2.97 | wb | `.mmm//` | 60 | 4 |
| 問題 | -2.97 | wb | `/nmm//` | 54 | 4 |
| 開始 | -2.98 | wb | `/nn` | 90 | 38 |
| 大家 | -3.00 | phonetic/hsu/toned | `drjg` | 15 | 1 |
| 很多 | -3.02 | phonetic/eten/toned | `h93dx` | 3 | 1 |
| 一些 | -3.02 | phonetic/eten26/toneless | `es` | 42 | 1 |
| 非常 | -3.02 | phonetic/eten/toneless | `fq.` | 4 | 1 |
| 已經 | -3.03 | phonetic/eten26/toneless | `eg` | - | 1 |
| 時間 | -3.05 | phonetic/eten26/toneless | `cg` | - | 1 |
| 工作 | -3.06 | phonetic/eten26/toneless | `vxlq` | 15 | 1 |
| 地方 | -3.08 | phonetic/hsu/toned | `dejf` | 3 | 1 |
| 真的 | -3.09 | phonetic/eten26/toneless | `gnd` | 3 | 1 |
| 裡面 | -3.09 | phonetic/eten26/toneless | `leme` | 13 | 1 |

### The 30 most frequent phrases that get worse

A phrase can be in both tables with different keys.

| Phrase | Score | Table | Keys | Place before | Place after |
|---|---|---|---|---|---|
| 一直 | -3.26 | phonetic/eten26/toneless | `eg` | 5 | 6 |
| 以及 | -3.35 | phonetic/eten/toned | `e3ge` | 1 | 2 |
| 學習 | -3.42 | phonetic/eten/toned | `cuw2ce` | 2 | 3 |
| 市場 | -3.47 | phonetic/hsu/toneless | `cv` | 8 | 9 |
| 國際 | -3.47 | phonetic/eten/toned | `vxo2ge` | 1 | 2 |
| 第二 | -3.48 | phonetic/eten26/toned | `dekh` | 1 | 2 |
| 處理 | -3.56 | phonetic/eten26/toneless | `yxle` | 1 | 3 |
| 支持 | -3.58 | phonetic/hsu/toned | `j v` | 1 | 2 |
| 藝術 | -3.60 | phonetic/eten26/toneless | `ec` | 3 | 6 |
| 幾乎 | -3.62 | phonetic/eten/toneless | `gehx` | 1 | 3 |
| 醫師 | -3.63 | phonetic/eten26/toned | `e c` | 1 | 4 |
| 時代 | -3.65 | wb | `/,/` | 3 | 4 |
| 以上 | -3.68 | phonetic/eten26/toneless | `ec` | 2 | 5 |
| 認識 | -3.69 | phonetic/eten/toneless | `j9/` | 1 | 2 |
| 女兒 | -3.69 | phonetic/eten26/toneless | `jxh` | 1 | 2 |
| 願意 | -3.72 | phonetic/eten/toneless | `u8e` | 1 | 2 |
| 當中 | -3.72 | wb | `/./` | 3 | 4 |
| 一個 | -3.73 | hs | `onet` | 2 | 3 |
| 市長 | -3.73 | phonetic/eten26/toneless | `cg` | 3 | 5 |
| 意義 | -3.73 | phonetic/eten/toned | `e4e` | 1 | 2 |
| 意思 | -3.74 | phonetic/eten26/toned | `eks` | 1 | 3 |
| 本身 | -3.75 | wb | `m/,/` | 3 | 5 |
| 注意 | -3.75 | phonetic/eten/toneless | `,xe` | 3 | 4 |
| 實際 | -3.75 | phonetic/eten26/toneless | `cge` | 1 | 4 |
| 加入 | -3.77 | phonetic/eten/toned | `gea j` | 1 | 2 |
| 即使 | -3.78 | phonetic/eten26/toneless | `gec` | 5 | 7 |
| 態度 | -3.79 | phonetic/hsu/toneless | `tidx` | 1 | 3 |
| 以為 | -3.79 | phonetic/eten26/toneless | `ex` | 9 | 11 |
| 有的 | -3.79 | phonetic/eten/toned | `ey3de` | 1 | 2 |
| 感到 | -3.81 | wb | `m,m` | 73 | 78 |

## Tests

- `ld_ffi::tests::known::a_known_phrase_for_all_keys_is_first` now has 中胡. It fails without the change and passes with it.
- `ld_ffi::tests::known::the_text_before_the_input_counts_in_the_order_by_score` is new. It fails if the order uses only the score of the word.
- `ld_ffi::tests::unfinished::the_uses_decide_between_predictions` failed with the first version of the change and passes now.
- By the owner rule, no other test was run on this PC.

## Check in the apps

Use a build of DIME or LIME with this lime-core and the supplied `lime.db`, with nothing learned. Run DIME in a virtual machine.

1. 注音, 連打: type `5j/cj`. 中華 is first.
2. Type `5j/c`. 中華 is first.
3. 大易: type `is32`. 植物 is first.
4. 注音 with 快拼: type `gru01`. 時間表 is before 時間.
5. 許氏 or 倚天26: type 故事 without tones. Make sure that the first page has it.
