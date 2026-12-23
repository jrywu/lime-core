# Third-party notices

lime-core includes work from the third party below. A source distribution must keep this notice. A binary distribution that contains lime-core must include this notice in its documentation or in other materials.

## Yahoo! KeyKey

[src/selection.rs](src/selection.rs) is derived from the Manjusri framework in the [Yahoo! KeyKey 1.1.2528 source code](https://github.com/YahooArchive/KeyKey/tree/81e05f070c070af65cac21e8da28ca4ff2d58905/YahooKeyKey-Source-1.1.2528). The file keeps the notice below.

```text
Copyright (c) 2012, Yahoo! Inc.  All rights reserved.

Redistribution and use of this software in source and binary forms,
with or without modification, are permitted provided that the following
conditions are met:

* Redistributions of source code must retain the above
  copyright notice, this list of conditions and the
  following disclaimer.

* Redistributions in binary form must reproduce the above
  copyright notice, this list of conditions and the
  following disclaimer in the documentation and/or other
  materials provided with the distribution.

* Neither the name of Yahoo! Inc. nor the names of its
  contributors may be used to endorse or promote products
  derived from this software without specific prior
  written permission of Yahoo! Inc.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS
IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## The list of supplied pairs

[src/merge/related_d9466e7.bin](src/merge/related_d9466e7.bin) is made from the table `related` of LIME. A build with the Cargo feature `backup` contains it. The rows of this table come from the language model 「DIME 智慧選字詞庫」, which has the license [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Changes: the file has a part of a hash and the base score of each pair, and no text.

[src/merge/related_d9466e7_LICENSE.txt](src/merge/related_d9466e7_LICENSE.txt) has the sources of the model, their licenses, and the names of the contributors. A distribution that contains this file or a build with the feature `backup` must include this text.

[src/merge/related_base.bin](src/merge/related_base.bin) is made from the table `related` of [LIME](https://github.com/lime-ime/limeime), in the file `lime.db` of version 6.1.38. LIME has the license GPL version 3. The file has a part of a hash and the base score of each of the 64,325 pairs, and no text. [scripts/build_related_base.py](scripts/build_related_base.py) made it. A build with the Cargo feature `backup` contains it. The owner of lime-core approved the use of this file in this repository on 2026-12-23.

## The supplied scores of the table `scj`

[src/merge/scj_scores.bin](src/merge/scj_scores.bin) is made from the file `Database/scj.limedb` of [LIME](https://github.com/lime-ime/limeime). LIME has the license GPL version 3. The file has the score of each row, and one SHA-256 of all codes and words together. It has no code and no word. [scripts/build_scj_scores.py](scripts/build_scj_scores.py) made it. A build with the Cargo feature `backup` contains it. The owner of lime-core approved the use of this file in this repository on 2026-12-23.

## The reference program for the tests

[scripts/ld_qp_reference/Harness.java](scripts/ld_qp_reference/Harness.java) runs classes of [LIME](https://github.com/lime-ime/limeime) for a comparison. LIME has the license GPL version 3. The repository does not contain the classes `SearchServer` and `LimeDB`. The methods `pick` and `backspace` of the file, and the command `finish`, are a short copy of the rules for the input buffer in `commitTyped`, `handleBackspace`, and `onFinishInput` of `LIMEService.java`. No build of lime-core contains this file.

## Crates for backup and restore

A build with the Cargo feature `backup` contains the crates below. `DIMESettings.exe` of DIME is such a build. A build without this feature, for example `DIME.dll`, contains no crate. This project uses each crate under the MIT License. The crate `libsqlite3-sys` contains the source of SQLite, which is in the public domain.

| Crate | Version | Copyright notice |
|---|---|---|
| [adler2](https://github.com/oyvindln/adler2) | 2.0.1 | The licence file of the crate has no copyright line. |
| [block-buffer](https://github.com/RustCrypto/utils) | 0.12.3 | Copyright (c) 2018-2025 The RustCrypto Project Developers |
| [cfg-if](https://github.com/rust-lang/cfg-if) | 1.0.5 | Copyright (c) 2014 Alex Crichton |
| [cpufeatures](https://github.com/RustCrypto/utils) | 0.3.2 | Copyright (c) 2020-2026 The RustCrypto Project Developers |
| [crc32fast](https://github.com/srijs/rust-crc32fast) | 1.5.6 | Copyright (c) 2018 Sam Rijs, Alex Crichton and contributors |
| [crypto-common](https://github.com/RustCrypto/traits) | 0.2.2 | Copyright (c) 2021-2026 RustCrypto Developers |
| [digest](https://github.com/RustCrypto/traits) | 0.11.3 | Copyright (c) 2017-2025 RustCrypto Developers; Copyright (c) 2017 Artyom Pavlov |
| [flate2](https://github.com/rust-lang/flate2-rs) | 1.1.11 | Copyright (c) 2014-2026 Alex Crichton |
| [hybrid-array](https://github.com/RustCrypto/hybrid-array) | 0.4.16 | Copyright (c) 2022-2026 The RustCrypto Project Developers |
| [itoa](https://github.com/dtolnay/itoa) | 1.0.19 | The licence file of the crate has no copyright line. |
| [libsqlite3-sys](https://github.com/rusqlite/rusqlite) (Android and Linux only) | 0.35.0 | Copyright (c) 2014 The rusqlite developers |
| [memchr](https://github.com/BurntSushi/memchr) | 2.8.4 | Copyright (c) 2015 Andrew Gallant |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide) | 0.9.1 | Copyright 2013-2014 RAD Game Tools and Valve Software; Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC; Copyright (c) 2017 Frommi; Copyright (c) 2017-2024 oyvindln |
| [serde_core](https://github.com/serde-rs/serde) | 1.0.230 | The licence file of the crate has no copyright line. |
| [serde_json](https://github.com/serde-rs/json) | 1.0.157 | The licence file of the crate has no copyright line. |
| [sha2](https://github.com/RustCrypto/hashes) | 0.11.3 | Copyright (c) 2016-2026 The RustCrypto Project Developers; Copyright (c) 2016 Artyom Pavlov; Copyright (c) 2009-2013 Mozilla Foundation; Copyright (c) 2006-2009 Graydon Hoare |
| [simd-adler32](https://github.com/mcountryman/simd-adler32) | 0.3.10 | Copyright (c) [2021] [Marvin Countryman] |
| [typenum](https://github.com/paholg/typenum) | 1.20.1 | Copyright (c) 2014 Paho Lurie-Gregg |
| [zmij](https://github.com/dtolnay/zmij) | 1.0.23 | The licence file of the crate has no copyright line. |

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
