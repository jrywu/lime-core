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

## Crates for backup and restore

A build with the Cargo feature `backup` contains the crates below. `DIMESettings.exe` of DIME is such a build. A build without this feature, for example `DIME.dll`, contains no crate. This project uses each crate under the MIT License.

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

## Cangjie tables and character counts

The folder [data](data/README.md) contains unchanged files of three projects with the MIT license. The script [build_cangjie_tables.py](scripts/build_cangjie_tables.py) changes the format and the order, removes codes, and adds codes from `data/table.txt` of [libcangjie](https://gitlab.freedesktop.org/cangjie/libcangjie) 1.4.0, commit `98241ed512cc10e33b4b023b3022780efc49182c`. The authors placed this file under the public domain. The script also derives codes with rules that Wikibooks 倉頡輸入法 describes ([特別注意](https://zh.wikibooks.org/wiki/倉頡輸入法/特別注意), [版本差異](https://zh.wikibooks.org/wiki/倉頡輸入法/版本差異)). For these codes it uses the component list [IDS.TXT](https://www.babelstone.co.uk/CJK/IDS.TXT) of BabelStone by Andrew West, who waives all copyright claims. The script [build_phonetic_tables.py](scripts/build_phonetic_tables.py) makes the 注音 tables from McBopomofo and from `DataTables/bpmf-ext.cin` of [OpenVanilla](https://github.com/openvanilla/openvanilla), commit `4a5ccb74df46db6872353456acd6dae8de73651b`. The header of that file says that it revises `phone.cin` of opendesktop.org.tw and that it includes characters from CNS11643 and Unicode. It also says "License：Public Domain". A product that contains the generated tables must include the text of [data/NOTICE.txt](data/NOTICE.txt). The authors of these projects did not make, examine, or approve lime-core, DIME, or LIME.

### Cangjie3-Plus

[Cangjie3-Plus](https://github.com/Arthurmcarthur/Cangjie3-Plus) supplies the codes of the table `cj`.

```text
MIT License

Copyright (c) 2025 朱邦復（發明）/倉頡之友·馬來西亞（修訂）/倉頡三代補完計劃（修訂）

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

### Cangjie5

[Cangjie5](https://github.com/Jackchows/Cangjie5) supplies the codes of the table `cj5`.

```text
MIT License

Copyright (c) 2025 朱邦復（發明）/倉頡之友·馬來西亞（修訂）/倉頡五代補完計劃（修訂）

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

### McBopomofo

[McBopomofo](https://github.com/openvanilla/McBopomofo) supplies the counts for the order of the candidates, and readings of characters and phrases.

```text
MIT License

Copyright (c) 2011-2026 Mengjuei Hsieh et al.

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
