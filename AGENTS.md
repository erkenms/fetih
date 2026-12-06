`crates/tq` reads the Conquer client's files, `crates/client` is the game:
`cargo run --release -p client` (client files default to `~/Developer/co-clients/win/5939`).

- Keep it small: no crate, file or abstraction the code doesn't need yet.
- Comment only what the code can't say: a file layout, a client quirk, a measured number.
- Conquer is art, not a spec: copy formulas and timings that feel right, not its IDs or packets.
- Show visible changes with `--shot` or `--frames`.
- Commits: one short line, no trailers.
