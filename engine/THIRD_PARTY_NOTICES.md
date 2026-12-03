# Third-party notices

## Microsoft silicon-rans

The public engine reads a separately supplied BCPack table file at runtime.
The 128 rANS probability models at the start of that external file (the first 2,304 bytes:
128 models x 9 u16 frequencies) are the `freq_table` of `mdu_minirans.v` in
Microsoft's public rANS reference decoder,
<https://github.com/microsoft/silicon-rans>, used under its licence:

```
MIT License

Copyright (c) Microsoft Corporation.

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
SOFTWARE
```

The exact wave32 meshlet compiler is adapted from AirKyzzZ/VIctory-Turing, commit cdec94897687e449db0bd41e6154f8d79c2e104c, under GPL-3.0-or-later. Source, origin and license are in `crates/victory-meshlet-wave32`.

Rust package license and attribution texts for the locked Windows dependency graph are in [Rust dependency notices](license-notices/RUST-DEPENDENCY-NOTICES.txt).
