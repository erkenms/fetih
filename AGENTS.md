`crates/tq` reads the Conquer client's files, `crates/client` is the game:
`cargo run --release -p client` (client files default to `~/Developer/co-clients/win/5939`).

- Keep it small: no crate, file or abstraction the code doesn't need yet.
- Comment only what the code can't say: a file layout, a client quirk, a measured number.
- Conquer is art, not a spec: copy formulas and timings that feel right, not its IDs or packets.
- Show visible changes with `--shot` or `--frames`.
- Commits: one short line, no trailers.

The Mac client 1383 (same art as Windows 5939) keeps its symbols, so it can be read to see how
the original does something: `~/Developer/co-clients/mac/1383/Conquer.app/Contents/
ConquerGameExe.app/Contents/MacOS/ConquerGameExe` (i386; the outer `Conquer` is only a
launcher). `nm <bin> | c++filt | grep CDlgMpcGoods`, then
`otool -tV -arch i386 -p <mangled name> <bin> | c++filt`, or Ghidra.
