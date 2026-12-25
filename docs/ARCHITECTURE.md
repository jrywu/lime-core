# The architecture of lime-core

> **Fixed rule of the owner: the unified model.** DIME 2 and LIME 7 have four things in common on every platform: (1) one **core** for every input method, without an old search or a repeated function beside it, (2) one **model**, the same data in `ngram`, (3) one **database**, the same schema and one `lime.db` with the tables, the model, and the learning, and (4) one **learned context**, with the same table, the same meaning of each count, and the same rules for learning. So a user can move everything that was learned between all products without a loss. Only the owner can allow a departure, before somebody builds it. [LIME_CORE.md](LIME_CORE.md#the-unified-model-a-fixed-rule-of-the-owner) has the complete rule.
>
> **Departure:** The three files of LIME and the two learning files on the iPhone (section 5.1) describe `v0.7.0`. This departs from the rule. It goes away in `v0.8.0`, see [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md).

lime-core is the shared engine of two Chinese input methods: [DIME](https://github.com/jrywu/DIME) for Windows and [LIME](https://github.com/lime-ime/limeime) for Android and the iPhone. It is a Rust library with a C interface.

This document is for developers who maintain lime-core, DIME, or LIME and who do not know lime-core. It describes what is built and why. The [design documents](#11-all-documents) have the details of each feature.

- **Host** means the program that uses the library: DIME, LIME for Android, or LIME for the iPhone.
- The state of each feature is in [section 10](#10-features-and-their-state). The design documents use the same words.
- If a document and the code disagree, the code is correct. The headers in [include/](../include/) have the exact rules of each function.

## 1. Purpose and scope

DIME and LIME had two or three implementations of the same work: the search, the order of the candidates, and the learning. lime-core has this work one time. So the same keys and the same data give the same result, and one test covers all hosts.

| Part | lime-core | Host |
|---|---|---|
| Key events, the selection keys, the end of the input | | Yes |
| Map from a typed key to a table key | For 連打 and 快拼 | For all other searches |
| Search in the tables of the input methods | DIME: the tables `dayi` and `cj` | LIME: all tables. DIME: the CIN files and the tables of Windows |
| 智慧選字, 連打, 快拼, and the order of their results | Yes | |
| Learning of phrases | Yes | Reports what the user confirmed |
| Learning of single characters and related words | For DIME | LIME does it in `lime.db` |
| 繁簡 conversion, search for emoji | Yes | Calls it at the correct step |
| Backup, restore, merge, upgrade of the data | Yes | Selects the files, shows the progress |
| Candidate window, keyboard, settings, drawing | | Yes |
| Text in the application (TSF, `InputConnection`, `UITextDocumentProxy`) | | Yes |
| "Is this a password field?" | | Yes. The library cannot know it. |

lime-core has no user interface, no network access, and no thread of its own. It never logs a text. The repository has no dictionary and no language model. It has [one small model with invented counts](../txt/artificial_model.sqlite) for tests.

## 2. Modules

An arrow means "uses". The diagram shows the most important arrows. It leaves out the C interface files (`*_ffi.rs`) and the test helpers.

```mermaid
flowchart TB
    subgraph every["Every build"]
        han["han<br/>繁簡 table, words, and conversion"]
        emoji["emoji<br/>search for emoji"]
        ffi["ffi<br/>types of the C interface"]
    end
    subgraph smart["智慧選字 (all systems, C functions only on Windows)"]
        session["session<br/>edits of the composition"]
        selection["selection<br/>graph, score, menu"]
        model["model<br/>store of DIME"]
        dayi["dayi, dayi2<br/>大易, 二碼模式"]
        cj["cj<br/>倉頡"]
    end
    subgraph ld["連打 (features continuous + backup)"]
        typing["typing<br/>keys and picks"]
        ldm["ld<br/>model, learning file, table rows"]
        continuous["continuous<br/>search and list"]
        codes["codes<br/>syllables and tones"]
        keys["keys<br/>key maps"]
        quick["quick<br/>快拼"]
        learn["learn<br/>learning, exchange on iOS"]
    end
    subgraph files["Files (feature backup)"]
        dbserver["dbserver<br/>backup and restore of DIME"]
        limefiles["lime_files<br/>file functions of LIME"]
        merge["merge, converter<br/>data of the other product"]
        renew["renew<br/>new supplied rows"]
        package["package, check<br/>the .limedb file"]
    end
    phrases["phrases<br/>phrases that the user adds"]
    common["common<br/>tables of the common database"]
    entry["entry<br/>one row of the model"]
    sqlite["sqlite<br/>SQLite of each system"]

    han --> ffi
    emoji --> ffi
    session --> selection
    dayi --> model
    cj --> model
    selection --> entry
    typing --> ldm
    ldm --> continuous
    ldm --> keys
    ldm --> quick
    ldm --> sqlite
    continuous --> codes
    continuous --> selection
    learn --> phrases
    model --> phrases
    model --> common
    model --> sqlite
    dbserver --> merge
    dbserver --> package
    limefiles --> merge
    limefiles --> package
    limefiles --> renew
    merge --> phrases
    renew --> common
    common --> sqlite
    phrases --> sqlite
```

Rules behind this structure:

- **The calculation does not know SQLite or a platform.** `selection`, `continuous`, `codes`, and `keys` get their data through traits (`Dictionary`, `Codes`, `Table`). So their tests need no file.
- **`continuous` does not know an input method.** The tones and the syllables of 注音 are only in `codes`.
- **One score function.** 連打 uses `score` of `selection`. A change there changes both features.
- **`typing` has its own lock.** A key never waits for a search.

The [table of contents in the README](../README.md#contents) has each file.

## 3. Builds

### 3.1 Cargo features

| Feature | Adds | Dependencies |
|---|---|---|
| None (default) | 繁簡 and emoji. On Windows also 智慧選字, its store, and its session. Apple systems have these parts too, and Android and Linux have them with `backup`. Only Windows has C functions for them. | None |
| `backup` | Backup, restore, merge, the file functions of LIME, added phrases for LIME, scores for an import | `flate2`, `serde_json`, `sha2`, and `libsqlite3-sys` on Android and Linux |
| `continuous` | The 連打 search. The C functions also need `backup`. | None |
| `continuous-cases`, `model-tests` | Only for tests | |

A default build has no dependencies, because each application of Windows loads `DIME.dll`. The backup code goes into the settings program of DIME, not into the DLL.

### 3.2 Targets

| Host | Targets | SQLite | Checked by |
|---|---|---|---|
| DIME | x64 and x86. arm64 and arm64ec only compile. | `winsqlite3.dll` of Windows, loaded at run time | Tests on x64 and x86, and a C++ client |
| LIME for Android | arm64, armv7, x86_64, x86. API 25 or later, pages of 16 KB | Its own copy inside the library | Compile and link. The tests run in an emulator (x86_64, Android 7.1) and on Linux. |
| LIME for the iPhone | Device and simulator, iOS 16.0 or later | The library of the system | Compile and link. The tests run in the simulator and on macOS. |
| LIME for macOS (planned) | arm64 and x86_64, macOS 13 or later | The library of the system | Tests on arm64 and on Intel, with a newer macOS. A build for macOS 13. |

- lime-core needs SQLite 3.34 or later. An older one gives `LIME_OLD_SQLITE`, and no file changes.
- The library is a `staticlib` and a `cdylib`. All exported names start with `lime_`.
- The [README](../README.md#build) has the build commands. [The workflow](../.github/workflows/test.yml) runs them for each pull request.

## 4. The C interface

The [table in the README](../README.md#c-interface) lists each header with its functions.

| Family | Headers | Language and text | For |
|---|---|---|---|
| Windows | [model.h](../include/model.h), [selection.h](../include/selection.h), [session.h](../include/session.h), [dbserver.h](../include/dbserver.h) | C++, namespace `LimeStore`, UTF-16 | DIME |
| LIME | [lime_files.h](../include/lime_files.h), [lime_phrases.h](../include/lime_phrases.h), [lime_ld.h](../include/lime_ld.h), [lime_learn.h](../include/lime_learn.h), [lime_next.h](../include/lime_next.h), [lime_pairs.h](../include/lime_pairs.h) | C99, UTF-8 | LIME |
| Shared | [lime_text.h](../include/lime_text.h), [lime_emoji.h](../include/lime_emoji.h) | C99, UTF-8. `lime_han_convert_utf16` and `lime_han_convert_words_utf16` have UTF-16. | All |
| Test | [lime_core.h](../include/lime_core.h) | C99, UTF-16 | Tests of the binding |

### 4.1 The header and the library must be equal

A struct can get a new field at its end in a later version. If the host compiles with an older header, the library then reads memory after the end of the struct.

**So the host always compiles with the header of the same commit as the library.** Use a Git submodule or a pinned commit, and take the headers and the library from it together. The build script of LIME 7 puts a hash of the headers into the name of a symbol, so a wrong pair does not link. This is under development and not in a public branch yet.

**A check at the start.** From `v0.8.0`, [lime_version.h](../include/lime_version.h) has the number `LIME_CORE_VERSION`, and `lime_core_version()` gives the number of the library. The host compares them before each other call, and it does not use the library if they are different. Each change of a struct or of a callback gets a new version, also before a release. A test fails if a struct of `lime_ld.h` gets another size.

**New requests of a callback.** The library sends a new number to a callback only if the host chose it in the options, for example with `near_codes`. So an error of a callback is always a real error.

### 4.2 Texts and memory

- A text is a pointer and a length. No text ends with a zero. The length counts bytes (UTF-8) or code units (UTF-16).
- Android: use `toByteArray(Charsets.UTF_8)` and a byte array. The JNI functions `GetStringUTFChars` and `NewStringUTF` use another form for characters above U+FFFF, and lime-core refuses it.
- The host owns each input and each buffer. They stay valid until the function returns.
- A text or a list in a callback is valid until the callback returns. The host copies what it needs.
- An object of the library, for example `LimeLd`, is freed only by its own close or free function. Null is permitted there.

### 4.3 Errors

The C functions for LIME return `LimeResult`: a code, and the SQLite code or 0. [lime_files.h](../include/lime_files.h) has the list. The numbers never get another meaning.

| Code | Usual reaction of the host |
|---|---|
| `LIME_BUSY`, `LIME_DATABASE_BUSY` | Try again later. Nothing changed. |
| `LIME_OUTDATED` | The data changed after the list or the batch. Search again, or drop the batch. |
| `LIME_CANCELLED` | The host stopped the work itself |
| `LIME_READ_ONLY` from `lime_ld_open` | A process stopped during a write. Call `lime_learning_settle`. On Apple systems, a process that can write the file repairs it and does not give this error. The keyboard without full access still gives it. Then only the app can repair the file. |
| `LIME_DAMAGED`, `LIME_NEWER`, `LIME_OTHER_SCHEMA` | Do not use the file. Use the feature without it. |
| `LIME_ARGUMENT` | A fault in the host, or a text that is not permitted |
| `LIME_INTERNAL` | A panic in Rust. Use the feature without this result. |

The functions in `model.h`, `selection.h`, and `session.h` return a number, a pointer, or `PhraseState`. 0, null, or `Failed` is the error. `dbserver.h` has its own `Code` with the same numbers.

- **Panics:** each function catches a Rust panic. No panic goes through the C interface.
- **Exceptions:** a callback must not throw. The C code of LIME clears a waiting Java exception and returns an error.
- **An error never gives a part of a result.** A callback for a list runs only after a complete search.
- **Input always goes on.** An error of lime-core means fewer or other candidates, and never a lost key. The host has its own simple search for this case.

### 4.4 Threads

| Object or function | Rule |
|---|---|
| `Model`, `Graph` (DIME) | One thread at a time. The host makes sure of it. |
| `LimeLd` | Each thread. One search at a time, others wait. Keys and picks never wait for a search. `lime_ld_cancel` and `lime_ld_table_changed` never wait. |
| `LimeEmoji` | All threads at the same time |
| `lime_han_convert`, `lime_han_convert_words` | All threads at the same time, also the thread of the user interface |
| Functions with a path | A worker thread, because they read and write files |
| Close functions | No other call at the same time or later |

## 5. The data

### 5.1 Files

| File | Content | Who writes it |
|---|---|---|
| Language model | Table `ngram`: words, pairs of words, readings, and their scores | Made on a developer's computer. Read-only for LIME. |
| `lime.db` of LIME | The tables of the input methods, scores of characters, related words, use of emoji | **Only LIME**, with its own SQLite |
| `learning.db` of LIME | The phrases of the user, in the same table `ngram` | **Only lime-core** |
| `lime.db` of DIME | The common database: the model, the learning, and the tables | **Only lime-core**, one connection for each `Model` |
| `emoji.bin` | The data for the emoji | [A script](../scripts/build_emoji_data.py). Read-only. |
| Inside the library | The 繁簡 table and words. With `backup`, the lists for a merge. | Scripts: [table](../scripts/build_han_table.py), [words](../scripts/build_han_words.py) |

```mermaid
flowchart LR
    subgraph L["LIME"]
        lime["lime.db"] -->|"rows by callback"| core1["lime-core"]
        app1["LIME"] <-->|"reads and writes"| lime
        core1 <-->|"reads and writes"| learning["learning.db"]
        m1["model file"] -->|"reads"| core1
    end
    subgraph D["DIME"]
        seed["installed lime.db"] -->|"first copy, new supplied rows"| core2["lime-core"]
        core2 <-->|"reads and writes"| personal["personal lime.db"]
        app2["DIME"] <-->|"C interface"| core2
    end
```

**Why LIME has three files.** On Android, the system has its own SQLite, and lime-core has a second copy. Two copies in one process can damage a file that both have open, because the locks of a file belong to the process. So each file has exactly one owner. lime-core never opens the live `lime.db`. The callback `LimeLdRead` gives it the rows. This is the state of `v0.7.0` and departs from the rule at the top. In `v0.8.0`, LIME and lime-core use the same copy of SQLite and one `lime.db`.

**Why DIME has one file.** There lime-core has the only connection, so the problem does not exist. A process in an app container reads the installed file and learns nothing.

**The iPhone has two learning files**, one for the keyboard and one for the app. [Learning in 連打](DESIGN_LD_QP.md#53-the-two-files-on-the-iphone) describes the exchange.

### 5.2 The table `ngram`

[Section 2 of the 智慧選字 design](DESIGN_SMART_IM.md#2-the-data) has the columns and the contexts. The most important rule for each program that touches this table:

- `basescore` belongs to the supplier of the model.
- `userscore` and `customorder` belong to the user. **An update never changes them.**

### 5.3 Versions

| Value | Place | Meaning |
|---|---|---|
| `user_version` 105 | SQLite header | The tables of LIME version 105 |
| `ngram_schema` 3 | Table `metadata` | The form of `ngram`. It shows that the database has a model. [It always stays 3](DESIGN_ONE_DATABASE.md#11-the-version-numbers-a-fixed-limit). |
| `ngram_data` | `metadata` | The version of the supplied rows. A larger number replaces them. |
| `generation` | `metadata` | Another number after a restore, a reset, or an import of a 大易 table. Learning from before it has no effect. |
| Manifest format 2 | `.limedb` package | A restore also reads format 1 |

The README describes the [generation](../README.md#generation), the [common database](../README.md#common-database), the [maintenance lock](../README.md#maintenance-lock), and [backup and restore](../README.md#backup-and-restore).

## 6. One key press

The diagram shows 連打 in LIME, from the key to the output and to the learning. 智慧選字 in DIME has [its own diagram](DESIGN_SMART_IM.md#3-one-key-press-in-dime).

```mermaid
sequenceDiagram
    actor User
    participant Host as LIME (keyboard thread)
    participant Worker as LIME (search thread)
    participant Core as lime-core
    participant DB as lime.db (LIME)
    participant Learn as learning.db

    User->>Host: types a key
    Host->>Core: lime_ld_key
    Core-->>Host: new revision
    Host->>Worker: start a search
    Worker->>Core: lime_ld_results
    Note over Core: key map, then the syllables
    Core->>DB: callback for new codes
    DB-->>Core: lime_ld_rows
    Core->>Learn: read the learned phrases
    Core-->>Worker: complete list and revision
    Worker-->>Host: show the list
    User->>Host: picks a candidate
    Host->>Core: lime_ld_pick (revision, place)
    Core-->>Host: action, keys, rest
    Note over Host: 繁簡 conversion of the output only
    Host->>Host: commit the text to the application
    Host->>Core: lime_ld_confirm (applied 1)
    Note over Core: the keys leave the input.<br/>The original text joins the open phrase.
    Host->>Core: lime_ld_finish, after the input
    Core-->>Host: batch
    Host->>Worker: write the batch
    Worker->>Core: lime_learn_apply
    Core->>Learn: one transaction
```

Three rules are visible here, and they are true for all features:

1. **The search and the learning see the original text.** Only the output is converted. [The filter design](DESIGN_FILTERS.md#2-the-fixed-steps) explains the order of the steps.
2. **Nothing is learned before the text is in the application.** The host reports the success.
3. **The thread of the keyboard never waits** for a search or for a write.

## 7. Safety of the data

- Each change of the learning is one transaction. A stop of the process at any time leaves a usable file.
- A long change, for example a new model, has many short transactions. Other processes can work between them. A second call continues after a stop.
- A restore in DIME writes a safety backup first. It never replaces a `lime.db` file that SQLite can read.
- Deleted text is overwritten (`secure_delete`). The README describes [the one exception](../README.md#common-database).
- A restore checks the names, the sizes, the hashes, and the database of a package before it changes something.

## 8. Tests

| Kind | Where | What |
|---|---|---|
| Unit tests | `src/**/tests.rs` | Each module, with small databases made by the test |
| Comparison | `src/continuous/tests.rs`, `src/emoji/tests/sqlite.rs`, `src/cases.rs` | The step-by-step search against a new search, the emoji search against SQLite, 連打 against the reference cases of LIME |
| Random | `src/learn/tests/random.rs` | The exchange of two learning files with stops and restores |
| Several processes | `src/dbserver/tests/safety.rs` | A restore while others read and write |
| Python | [tests/](../tests/) | The scripts that make data. They read public sources from the network. |
| Headers | The workflow | Compile the headers for LIME as C99 and as C++, and each header for DIME alone as C++ |
| C++ client | [tests/binding.cpp](../tests/binding.cpp) | Load, use, and unload the DLL |

```sh
cargo test                  # the default build
cargo test --all-features   # with the features backup and continuous
```

No test runs on a phone. The hosts test the features in their own applications.

## 9. How to make a change

1. Read the design document of the feature. Change it together with the code.
2. Add a field only at the end of a struct. Add a new number only at the end of a list. Never change the meaning of an old number.
3. Keep the header as the exact rule. A host developer reads only the header.
4. Make generated files with their script, never by hand: `src/han/table.rs`, `src/han/words.bin`, `src/emoji/emoji.bin`, `txt/artificial_model.sqlite`.
5. Data from another project needs its license text in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).
6. A new version gets a tag. The hosts pin the tag, or a commit.

## 10. Features and their state

State on 2026-12-24. The words are:

- **Released:** in the tag in brackets, for example `v0.4.0`, and in all later tags. It does not say that a released app uses the feature.
- **Designed:** designed, not built.
- **Open:** open decision of the owner of DIME and LIME.

| Feature | State | Design |
|---|---|---|
| 智慧選字 for DIME: graph, menu, learning, added phrases | Released (`v0.4.0`) | [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md) |
| 二碼模式 of 大易 | Released (`v0.4.0`) | [Rules](LIME_CORE_DAYI2.md), [place in the graph](DESIGN_SMART_IM.md#7-二碼模式) |
| 連打 for LIME, with 智慧組詞, session, and learning | Released (`v0.4.0`) | [DESIGN_LD_QP.md](DESIGN_LD_QP.md) |
| Exchange of the two learning files on the iPhone | Released (`v0.4.0`) | [DESIGN_LD_QP.md](DESIGN_LD_QP.md#53-the-two-files-on-the-iphone) |
| Backup, restore, merge, new model rows | Released (`v0.4.0`) | [README](../README.md#backup-and-restore) |
| Blocked phrases in 智慧選字 and in a merge | Released (`v0.6.0`) | [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#6-forced-learning-and-blocked-phrases) |
| 快拼 for the table `phonetic` | Released (`v0.5.0`). LIME keeps it off until there are measurements on a phone. | [DESIGN_LD_QP.md](DESIGN_LD_QP.md#6-快拼) |
| 繁簡 conversion, scores for an import | Released (`v0.6.0`). The conversion with words is new in `v0.7.0`. | [DESIGN_HAN.md](DESIGN_HAN.md) |
| Emoji search | Released (`v0.6.0`) | [DESIGN_EMOJI.md](DESIGN_EMOJI.md) |
| Next words after a committed text | Released (`v0.7.0`). No host uses it yet. | [DESIGN_NEXT_WORD.md](DESIGN_NEXT_WORD.md) |
| Use of emoji in the store of DIME | Designed | [DESIGN_EMOJI.md](DESIGN_EMOJI.md#7-emoji-in-dime) |
| Key filter for all searches, with 許氏 and 倚天 26 | Designed | [DESIGN_FILTERS.md](DESIGN_FILTERS.md) |
| 連打 for 許氏 and 倚天 26 | Open | [DESIGN_FILTERS.md](DESIGN_FILTERS.md#8-open-decisions) |
| 連打 in DIME | Designed | [Old plan](LIME_CORE_LD_QP.md#81-dime) |
| LIME for macOS | Designed | [DESIGN_MACOS_DESKTOP.md](DESIGN_MACOS_DESKTOP.md) |

**The hosts**

| Host | State |
|---|---|
| LIME 7 | Under development. It is written for v0.4.0, but the switches for the new search are off, and nothing with v0.4.0 has been built there yet. The released LIME does not use lime-core. |
| DIME 2.0 | Under development. The published branch `master` of DIME does not contain lime-core. |

## 11. All documents

**Current: these describe the code.**

| Document | Content |
|---|---|
| [README.md](../README.md) | Files, functions, build commands, data maintenance |
| This document | The structure |
| [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md) | 智慧選字, 智慧組詞, forced learning, blocked phrases |
| [DESIGN_LD_QP.md](DESIGN_LD_QP.md) | 連打 and 快拼 |
| [DESIGN_HAN.md](DESIGN_HAN.md) | 繁簡 |
| [DESIGN_EMOJI.md](DESIGN_EMOJI.md) | Emoji |
| [DESIGN_NEXT_WORD.md](DESIGN_NEXT_WORD.md) | Next words after a committed text |
| [DESIGN_FILTERS.md](DESIGN_FILTERS.md) | Key, candidate, and text filters |
| [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md) | One `lime.db` for LIME 7, planned for `v0.8.0` |
| [DESIGN_MACOS_DESKTOP.md](DESIGN_MACOS_DESKTOP.md) | The plan for LIME on macOS, with the versions |
| [DESIGN_ONE_ENGINE.md](DESIGN_ONE_ENGINE.md) | The plan for one search and one learning part for DIME and LIME, with the state of each step |

**Rules and results: still valid for the named part.**

| Document | Use it for |
|---|---|
| [LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md) | The rules of 二碼模式 for the user |
| [LIME_LD_RESULTS.md](LIME_LD_RESULTS.md) | Differences between LIME and the 連打 search, time, and memory |
| [LIME_CORE_EMOJI_FILTERS.md](LIME_CORE_EMOJI_FILTERS.md) | The details of the emoji data, the design of the key filter, and the list of decisions |

**Old plans: read them for the history and the measurements, not for the present code.**

| Document | Content |
|---|---|
| [LIME_CORE_LD_QP.md](LIME_CORE_LD_QP.md) | The plan for 連打 and 快拼. Section 7 is replaced by section 15. |
| [LIME_CORE.md](LIME_CORE.md) | The plan to replace the C++ code of DIME |
| [LIME_CORE_DBSERVER.md](LIME_CORE_DBSERVER.md) | The plan for backup and restore, with a safety test |
| [LIME_MACOS_PORT.md](LIME_MACOS_PORT.md) | The plan for four platforms |
| [LD_QP.md](LD_QP.md) | 連打 and 快拼 in LIME before lime-core |
