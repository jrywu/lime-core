# The architecture of lime-core

lime-core is the shared engine of two Chinese input methods: [DIME](https://github.com/jrywu/DIME) for Windows and [LIME](https://github.com/lime-ime/limeime) for Android and the iPhone. It is a Rust library with a C interface.

This document is for developers who maintain lime-core, DIME, or LIME and who do not know lime-core. It describes the structure and the reasons for it. [Section 11](#11-all-documents) lists the documents for each feature.

- **Host** means the program that uses the library: DIME, or LIME on one of its systems.
- **Desktop** means DIME on Windows and LIME for macOS. **Phone** means LIME on Android and on the iPhone.
- If a document and the code disagree, the code is correct. The headers in [include/](../include/) have the exact rules of each function.

## 1. The rules of the owner

These rules are true for each feature and each product. Only the owner can change them. The other documents link to this section and do not repeat it.

### 1.1 One core, one model, one database, one learned context

DIME 2 and LIME 7 share four things on every platform:

1. **Core.** lime-core has one engine for every input method. No old search and no second function for the same work stays beside it.
2. **Model.** All products use the same data of the language model, in the table `ngram`.
3. **Database.** All products use the same format. One `lime.db` has the tables, the model, and the learning.
4. **Learned context.** All products use the same table, the same meaning of each count, and the same rules for learning.

So a user can move everything that was learned between DIME and LIME on every platform.

### 1.2 The user decides which words exist

No word is screened or filtered while the user types. The input tables, the model, and the choices of the user decide what a list has. The lists of LIME and DIME can thus have each character and each word, also a rare one or a rude one.

Two things change the text of the user, and the user controls both: the map from a typed key to a table key, and the 繁簡 conversion of the output. A phrase or a pair that the user removed stays away, because this is a decision of the user.

### 1.3 The order of the candidates

| | Desktop | Phone |
|---|---|---|
| List of an input table | The order of the table. A selection moves no row. | The order of LIME 6. With the setting 選字排序, the uses count. |
| 智慧選字 of DIME: the text | The learning can select another word for the text | Not on a phone |
| 智慧選字 of DIME: the menu | The order stays fixed (`phonetic` + 4 in [selection.h](../include/selection.h)) | Not on a phone |
| Next words (聯想字) | Sorted, the learned ones first | Sorted, the learned ones first |
| 連打 and 快拼 | LIME for macOS can call them with a fixed order of the table rows (`sort` 0). DIME has neither. | The learning sorts the phrases |

A phone keeps the behavior of LIME 6 for two reasons: the users know it, and the screen shows few candidates.

## 2. Purpose and scope

lime-core does the work that DIME and LIME have in common: the search, the order of the candidates, and the learning. The same keys and the same data give the same result, and one test covers all hosts.

| Part | lime-core | Host |
|---|---|---|
| Key events, the selection keys, the end of the input | | Yes |
| Map from a typed key to a table key | For 連打 and 快拼 | For its other searches |
| Search in the tables of the input methods | The tables of `lime.db` for DIME, for 連打, and for 快拼 | LIME for normal typing. DIME for the CIN files and the tables of Windows |
| 智慧選字, 連打, 快拼, next words, and the order of their results | Yes | |
| Learning | Decides what counts, and writes it | Reports what the user selected |
| 繁簡 conversion, search for emoji | Yes | Calls it at the correct step |
| Backup, restore, merge, upgrade of the data | Yes | Selects the files, shows the progress |
| Candidate window, keyboard, settings, drawing | | Yes |
| Text in the application (TSF, `InputConnection`, `UITextDocumentProxy`) | | Yes |
| "Is this a private field?" | | Yes. The library cannot know it. |

DIME 2.0 contains an earlier state of lime-core. [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md#13-the-state-in-dime-20) has the differences.

lime-core has no user interface, no network access, and no thread of its own. It never logs a text. The repository has no dictionary and no language model. It has [one small model with invented counts](../txt/artificial_model.sqlite) for tests.

## 3. Modules

An arrow means "uses". The diagram shows the most important arrows. It leaves out the C interface files (`*_ffi.rs`) and the test helpers.

```mermaid
flowchart TB
    subgraph every["Every build"]
        han["han<br/>繁簡 table, words, conversion"]
        emoji["emoji<br/>search for emoji"]
    end
    subgraph rank["One search and one ranking"]
        search["search<br/>pieces, ways, joined words"]
        rankm["rank<br/>score of a word and of a pair"]
        spoken["spoken<br/>spoken tones of 一 and 不"]
    end
    subgraph smart["智慧選字"]
        session["session<br/>edits of the composition"]
        selection["selection<br/>input, rules, text, and menu"]
        dayi["dayi, dayi2, cj<br/>大易, 二碼模式, 倉頡"]
    end
    subgraph ld["連打 (features continuous + backup)"]
        typing["typing<br/>keys and picks"]
        ldm["ld<br/>model, table rows, shares"]
        continuous["continuous<br/>input, rules, and list"]
        codes["codes, keys<br/>syllables, tones, key maps"]
        quick["quick<br/>快拼"]
    end
    subgraph data["The database"]
        model["model<br/>the open lime.db"]
        ngram["ngram<br/>the statements for words"]
        reader["reader<br/>the rows of the input tables"]
        uses["uses, phrases, pairs<br/>what counts, and the decisions"]
        common["common<br/>the tables and their form"]
        sqlite["sqlite<br/>SQLite of each system"]
    end
    subgraph files["Files and learning of LIME (feature backup)"]
        learn["learn, forget<br/>batches, exchange on the iPhone"]
        limefiles["lime_files<br/>file functions of LIME"]
        dbserver["dbserver<br/>backup and restore of DIME"]
        merge["merge, converter<br/>data of the other product"]
        renew["renew, first_model<br/>new supplied rows"]
        package["package, check<br/>the .limedb file"]
    end
    next["next<br/>next words"]

    session --> selection
    selection --> search
    continuous --> search
    search --> rankm
    search --> spoken
    continuous --> codes
    typing --> ldm
    ldm --> continuous
    ldm --> quick
    ldm --> model
    selection --> model
    dayi --> reader
    next --> ngram
    model --> next
    model --> ngram
    ngram --> sqlite
    reader --> sqlite
    model --> common
    learn --> uses
    uses --> ngram
    limefiles --> learn
    limefiles --> merge
    limefiles --> renew
    limefiles --> package
    dbserver --> merge
    dbserver --> renew
    dbserver --> package
    merge --> uses
    renew --> common
    common --> sqlite
```

Rules behind this structure:

- **The calculation does not know SQLite or a platform.** `search`, `rank`, `selection`, `continuous`, `codes`, and `keys` get their data through traits. So their tests need no file.
- **`search` does not know an input method.** The tones and the syllables of 注音 are only in `codes` and `spoken`.
- **Each kind of work has one place.** `ngram` has the statements for words, `reader` reads the input tables, `rank` has the scores, and `uses` decides what counts.
- **`typing` has its own lock.** A key never waits for a search.

[DESIGN_ONE_ENGINE.md](DESIGN_ONE_ENGINE.md) describes the search and the ranking. The [table of contents in the README](../README.md#contents) has each file.

## 4. Builds

### 4.1 Cargo features

| Feature | Adds | Dependencies |
|---|---|---|
| None (default) | 繁簡 and emoji. On Windows also 智慧選字, its store, and its session. Apple systems compile these parts too. | None |
| `backup` | Backup, restore, merge, the file functions of LIME, added phrases for LIME, scores for an import. On Android and Linux it also adds SQLite and the parts of 智慧選字. | `flate2`, `serde_json`, `sha2`, and `libsqlite3-sys` on Android and Linux |
| `continuous` | 連打 and 快拼. With `backup` also their C functions, the learning of LIME, and the next words for LIME | None |
| `continuous-cases`, `model-tests` | Only for tests | |

A default build has no dependencies, because each application of Windows loads `DIME.dll`. The backup code goes into the settings program of DIME. LIME uses `backup` and `continuous`.

### 4.2 Targets

| Host | Targets | SQLite | Checked on GitHub |
|---|---|---|---|
| DIME | x64, x86, arm64, arm64ec | `winsqlite3.dll` of Windows, loaded at run time | The tests run on x64 and x86, with a C++ client |
| LIME for Android | arm64, armv7, x86_64, x86. API 25 or later, pages of 16 KB | Its own copy inside the library | Compile and link. The tests run in an emulator (x86_64, Android 7.1) and on Linux. |
| LIME for the iPhone | Device and simulator, iOS 16.0 or later | The library of the system | Compile and link. The tests run in the simulator (arm64). |
| LIME for macOS | arm64 and x86_64, macOS 13 or later | The library of the system | The tests run on arm64 and on Intel, with a newer macOS. A build for macOS 13 has no test. |

- `scripts/test_binding.ps1` can compile the two ARM targets of Windows. No test of lime-core runs on ARM hardware with Windows. The tests on macOS and in the iOS simulator run on ARM processors.
- lime-core needs SQLite 3.34 or later. An older one gives `LIME_OLD_SQLITE`, and no file changes.
- The library is a `staticlib` and a `cdylib`. All exported names start with `lime_`.
- The [README](../README.md#build) has the build commands. [The workflow](../.github/workflows/test.yml) runs them.

## 5. The C interface

The [table in the README](../README.md#c-interface) lists each header with its functions.

| Family | Headers | Language and text | For |
|---|---|---|---|
| Windows | [model.h](../include/model.h), [selection.h](../include/selection.h), [session.h](../include/session.h), [dbserver.h](../include/dbserver.h) | C++, namespace `LimeStore`, UTF-16 | DIME |
| LIME | [lime_files.h](../include/lime_files.h), [lime_phrases.h](../include/lime_phrases.h), [lime_ld.h](../include/lime_ld.h), [lime_learn.h](../include/lime_learn.h), [lime_next.h](../include/lime_next.h), [lime_pairs.h](../include/lime_pairs.h) | C99, UTF-8 | LIME |
| Shared | [lime_version.h](../include/lime_version.h), [lime_text.h](../include/lime_text.h), [lime_emoji.h](../include/lime_emoji.h) | C99, UTF-8. `lime_han_convert_utf16` and `lime_han_convert_words_utf16` have UTF-16. | All |
| Test | [lime_core.h](../include/lime_core.h) | C99, UTF-16 | Tests of the binding |

Both families call the same modules. Only Windows exports the first family, because it uses `wchar_t` with 16 bits.

### 5.1 The header and the library must be equal

A struct can get a new field at its end in another version. If the host compiles with an older header, the library then reads memory after the end of the struct.

- **The host compiles with the header of the same commit as the library.** Use a Git submodule or a pinned commit, and take the headers and the library from it together.
- **A check at the start.** `LIME_CORE_VERSION` in [lime_version.h](../include/lime_version.h) is the number of the headers, and `lime_core_version()` gives the number of the library. The host compares them before each other call. It does not use the library if they are different.
- Each change of a struct or of a callback gets a new version, also before a release. A test fails if a struct of `lime_ld.h` gets another size.
- **New requests of a callback.** The library sends a new number to a callback only if the host selected it in the options, for example with `near_codes`. So an error of a callback is always a real error.

### 5.2 Texts and memory

- A text is a pointer and a length. No text ends with a zero. The length counts bytes (UTF-8) or code units (UTF-16).
- Android: use `toByteArray(Charsets.UTF_8)` and a byte array. The JNI functions `GetStringUTFChars` and `NewStringUTF` use another form for characters above U+FFFF, and lime-core refuses it.
- The host owns each input and each buffer. They stay valid until the function returns.
- A text or a list in a callback is valid until the callback returns. The host copies what it needs.
- An object of the library, for example `LimeLd`, is freed only by its own close or free function. Null is permitted there.
- Each other null pointer with a length, and each impossible length, gives an error. The library cannot find another wrong pointer.

### 5.3 Errors

The C functions for LIME return `LimeResult`: a code, and the SQLite code or 0. [lime_files.h](../include/lime_files.h) has the list. The numbers never get another meaning.

| Code | Usual reaction of the host |
|---|---|
| `LIME_BUSY`, `LIME_DATABASE_BUSY` | Try again after some time. Nothing changed. |
| `LIME_OUTDATED` | The data changed after the list or the batch. Search again, or drop the batch. |
| `LIME_CANCELLED` | The host stopped the work itself |
| `LIME_READ_ONLY` from `lime_ld_open` | A process stopped during a write. Call `lime_learning_settle`. On Apple systems, a process that can write the file repairs it and does not give this error. The keyboard without full access still gives it. Then only the app can repair the file. |
| `LIME_DAMAGED`, `LIME_NEWER`, `LIME_OTHER_SCHEMA` | Do not use the file. Use the feature without it. |
| `LIME_ARGUMENT` | A fault in the host, or a text that is not permitted |
| `LIME_INTERNAL` | A panic in Rust. Use the feature without this result. |

The functions in `model.h`, `selection.h`, and `session.h` return a number, a pointer, or `PhraseState`. 0, null, or `Failed` is the error. `dbserver.h` has its own `Code`.

- **Panics:** each function catches a Rust panic. No panic goes through the C interface.
- **Exceptions:** a callback must not throw. The C code of LIME clears a waiting Java exception and returns an error.
- **An error never gives a part of a result.** A callback for a list runs only after a complete search.
- **Input always goes on.** An error of lime-core means fewer or other candidates, and never a lost key. The host has its own simple search for this case.

### 5.4 Threads

| Object or function | Rule |
|---|---|
| `Model`, `Graph` (DIME) | One thread at a time. The host makes sure of it. |
| `LimeLd` | Each thread. One search at a time, others wait. Keys and picks never wait for a search. `lime_ld_cancel` and `lime_ld_table_changed` never wait. |
| `LimeEmoji` | All threads at the same time |
| `lime_han_convert` and the other conversions | All threads at the same time, also the thread of the user interface |
| Functions with a path | A worker thread, because they read and write files |
| Close functions | No other call at the same time or after it |

## 6. The data

### 6.1 Files

| File | Content | Who writes it |
|---|---|---|
| Supplied `lime.db` | The model and the supplied tables | [A script](../scripts/build_common_seed.py) on the computer of a developer. The installed file is read-only. |
| `lime.db` of the user | The tables, the model, the learning, and the decisions | lime-core and LIME. In DIME, only lime-core. |
| `emoji.bin` | The data for the emoji | [A script](../scripts/build_emoji_data.py). Read-only. |
| Inside the library | The 繁簡 table and words. With `backup`, the lists for a merge. | Scripts: [table](../scripts/build_han_table.py), [words](../scripts/build_han_words.py) |

```mermaid
flowchart LR
    seed["supplied lime.db<br/>model and tables"] -->|"first copy,<br/>new supplied rows"| core["lime-core"]
    core <-->|"search, learning"| user["lime.db of the user<br/>tables, model, learning"]
    dime["DIME"] <-->|"C interface"| core
    lime["LIME"] <-->|"C interface"| core
    lime <-->|"tables, settings<br/>of the keyboards"| user
```

- **One copy of SQLite for each process.** The locks of a file belong to the process, so two copies of SQLite in one process can damage the file. On Android, LIME uses the copy inside lime-core for each access to `lime.db`. On Apple systems, both use the library of the system. [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md#3-one-copy-of-sqlite) has the measurement.
- **The iPhone has two files with the same format**, one for the app and one for the keyboard. [DESIGN_LD_QP.md](DESIGN_LD_QP.md#52-the-two-files-on-the-iphone) describes the exchange.
- **A process that cannot write** reads the installed file of DIME and learns nothing, for example in an app container.

### 6.2 The table `ngram`

[DESIGN_SMART_IM.md](DESIGN_SMART_IM.md#2-the-data) has the columns and the contexts. The most important rule for each program that uses this table:

- `basescore` belongs to the supplier of the model.
- `userscore` and `customorder` belong to the user. **An update never changes them.**

### 6.3 Versions

| Value | Place | Meaning |
|---|---|---|
| `user_version` 105 | SQLite header | The tables of LIME version 105 |
| `ngram_schema` 3 | Table `metadata` | The form of `ngram`. It shows that the database has a model. [It always stays 3](DESIGN_ONE_DATABASE.md#11-the-version-numbers-a-fixed-limit). |
| `common_schema` | `metadata` | Which tables, indexes, and names the file has |
| `ngram_data` | `metadata` | The version of the supplied rows. A larger number replaces them. |
| `generation` | `metadata` | Another number after a restore, a reset, or an import of a 大易 table. Learning from before it has no effect. |
| Manifest format 2 | `.limedb` package | A restore also reads format 1 |

The README describes the [generation](../README.md#generation), the [common database](../README.md#common-database), the [maintenance lock](../README.md#maintenance-lock), and [backup and restore](../README.md#backup-and-restore).

## 7. One key press

The diagram shows 連打 in LIME, from the key to the output and to the learning. 智慧選字 in DIME has [its own diagram](DESIGN_SMART_IM.md#3-one-key-press-in-dime).

```mermaid
sequenceDiagram
    actor User
    participant Host as LIME (keyboard thread)
    participant Worker as LIME (worker thread)
    participant Core as lime-core
    participant DB as lime.db

    User->>Host: types a key
    Host->>Core: lime_ld_key
    Core-->>Host: new revision
    Host->>Worker: start a search
    Worker->>Core: lime_ld_results
    Note over Core: key map, then the syllables
    Core->>DB: rows of the table for new codes
    Core->>DB: words of the model and of the user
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
    Core->>DB: one transaction
```

Three rules are visible here, and they are true for all features:

1. **The search and the learning see the original text.** Only the output is converted. [DESIGN_FILTERS.md](DESIGN_FILTERS.md#2-the-fixed-steps) explains the order of the steps.
2. **Nothing is learned before the text is in the application.** The host reports the success.
3. **The thread of the keyboard never waits** for a search or for a write.

## 8. Safety of the data

- Each change of the learning is one transaction. A stop of the process at any time leaves a usable file.
- A long change, for example a new model, has many short transactions. Other processes can work between them. The next call continues after a stop.
- A restore in DIME writes a safety backup first. It never replaces a `lime.db` file that SQLite can read.
- A new package gets its name only after its check. A stop leaves no incomplete file with this name.
- Deleted text is overwritten (`secure_delete`). The README describes [the one exception](../README.md#common-database).
- A restore checks the names, the sizes, the hashes, and the database of a package before it changes something.

## 9. Tests

| Kind | Where | What |
|---|---|---|
| Unit tests | `src/**/tests.rs` | Each module, with small databases made by the test |
| Comparison | `src/continuous/tests.rs`, `src/emoji/tests/sqlite.rs`, `src/cases.rs` | The step-by-step search against a new search, the emoji search against SQLite, 連打 against the reference cases of LIME |
| Random | `src/learn/tests/random.rs` | The exchange of the two files on the iPhone, with stops, resets, and restores |
| Several processes | `src/dbserver/tests/safety.rs` | A restore while others read and write |
| Python | [tests/](../tests/) | The scripts that make data. They read public sources from the network. |
| Headers | The workflow | Compile the headers for LIME as C99 and as C++, and each header for DIME alone as C++ |
| C++ client | [tests/binding.cpp](../tests/binding.cpp) | Load, use, and unload the DLL |

```sh
cargo test                  # the default build
cargo test --all-features   # with the features backup and continuous
```

The hosts test the features in their own applications, also on real devices.

**Measurements.** The times in the documents come from a PC. A document names the build and the data of each measurement. The language models and the texts of the measurements are not in the repository.

## 10. How to make a change

1. Read the design document of the feature. Change it together with the code.
2. Add a field only at the end of a struct. Add a new number only at the end of a list. Never change the meaning of an old number.
3. Keep the header as the exact rule. A host developer reads only the header.
4. Make generated files with their script, never by hand: `src/han/table.rs`, `src/han/words.bin`, `src/emoji/emoji.bin`, `src/merge/*.bin`, and `txt/artificial_model*.sqlite`.
5. Data from another project needs its license text in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).
6. Give a new version the same number in `Cargo.toml` and in [lime_version.h](../include/lime_version.h). A version gets a tag, and the hosts pin the tag or a commit.
7. If a change can move a candidate, compare the complete lists before and after it. [DESIGN_ONE_ENGINE.md](DESIGN_ONE_ENGINE.md#6-how-to-check-a-change) names the scripts.

## 11. All documents

| Feature | Interface for | Document |
|---|---|---|
| Files, functions, build commands, data maintenance | All | [README.md](../README.md) |
| The search and the ranking that all features share | | [DESIGN_ONE_ENGINE.md](DESIGN_ONE_ENGINE.md) |
| `lime.db`: format, model, package, merge | All | [DESIGN_ONE_DATABASE.md](DESIGN_ONE_DATABASE.md) |
| What counts as a use, and what a use does | All | [ONE_LEARNING_RULE.md](ONE_LEARNING_RULE.md) |
| 智慧選字, 智慧組詞, added and removed phrases | DIME. The phrases also LIME | [DESIGN_SMART_IM.md](DESIGN_SMART_IM.md) |
| 二碼模式 of 大易 | DIME | [LIME_CORE_DAYI2.md](LIME_CORE_DAYI2.md) |
| 連打 and 快拼, with the exchange on the iPhone | LIME | [DESIGN_LD_QP.md](DESIGN_LD_QP.md) |
| 連打: prediction with an unfinished last code | LIME | [DESIGN_LD_UNFINISHED.md](DESIGN_LD_UNFINISHED.md) |
| Next words after a committed text | All | [DESIGN_NEXT_WORD.md](DESIGN_NEXT_WORD.md) |
| Next words with each text: each sign, each length | All | [DESIGN_NEXT_WORD_ANY_TEXT.md](DESIGN_NEXT_WORD_ANY_TEXT.md) |
| 繁簡 conversion, scores for an import | All | [DESIGN_HAN.md](DESIGN_HAN.md) |
| Emoji | All | [DESIGN_EMOJI.md](DESIGN_EMOJI.md) |
| Key maps, and the fixed steps from a key to the output | All | [DESIGN_FILTERS.md](DESIGN_FILTERS.md) |
| What a desktop program on macOS can use | LIME for macOS | [DESIGN_MACOS_DESKTOP.md](DESIGN_MACOS_DESKTOP.md) |
