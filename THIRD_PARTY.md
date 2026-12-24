# Third-party references

The included libraries are listed below. These were read for file layouts:

- [GARbro](https://github.com/morkt/GARbro) by morkt (MIT): `ArcFormats/Bishop/ArcBSA.cs`, `ArcBSC.cs` and `ImageBSG.cs` for the `BSAr` archive, `BSS-Composition` and `BSS-Graphics` layouts and their two compressions.
- [BSXScript_Tool](https://github.com/crskycode/BSXScript_Tool) by crskycode: the `BSXScript 3.x` header fields of the name and message tables, and the instruction lengths of `BSXScript 3.0`. Only facts about the format were taken.

## Included

- [PL_MPEG](https://github.com/phoboslab/pl_mpeg) by Dominic Szablewski (MIT): `crates/bsxx-movie/vendor/pl_mpeg.h`, unchanged. It decodes the MPEG-1 video and MP2 audio of the games' movies.

```
MIT License

Copyright (c) Dominic Szablewski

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

- [Lua 5.2](https://www.lua.org/) by Lua.org, PUC-Rio (MIT), built from the sources that the `lua-src` crate carries, and [mlua](https://github.com/mlua-rs/mlua) (MIT), its Rust side. They run the Lua scripts of the games. The text of the licence is the one above, with these notices:

```
Copyright (C) 1994-2015 Lua.org, PUC-Rio.

Copyright (c) 2019-2021 A. Orlenko
Copyright (c) 2017 rlua
```

- [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) by Volker Ströbel ((MIT OR Apache-2.0) AND IJG): writes the picture output of the museum's standing picture editor. This software is based in part on the work of the Independent JPEG Group.
