`pl_mpeg.h` is PL_MPEG by Dominic Szablewski (https://github.com/phoboslab/pl_mpeg),
MIT license, taken unchanged from the master branch. See `THIRD_PARTY.md` at the
top of the repository for the notice.

`shim.c` is ours: it builds the implementation and wraps the few calls the Rust
side uses, so no struct layout is repeated in Rust.
