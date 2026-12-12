`crates/tq` reads the Conquer client's files, `crates/client` is the game, always played on a
server: `cargo run --release -p client -- --name N --password P` (or `FETIH_PASSWORD`; client
files default to `~/Developer/co-clients/win/5939`, or `FETIH_CLIENT`, the server to
`127.0.0.1`, `--server HOST`). The Windows client 5939 is the only client the game takes art
from; no other client's files, and no client's text, go in.

Where things live:
- `data/`: the game's own data, in TOML, by our own keys: maps (and where their portals lead),
  monsters, spawns, NPCs, shops, items, and every line of text the game says. `crates/data`
  builds it into each program and checks every name in it points somewhere; code asks for
  text with `data::text("key")`. Neither the data nor the code names a client's ids or text
  lines: art is named by what it is (a map's file, a model's look), nothing else. Items are
  ours: `items.toml` holds every item the game has, its Turkish name, stats by grade and who
  may use it; neither program reads `itemtype.dat`. They still go by the client's numbers
  (`type`), in saves, messages and to pick their art, until they get ids of their own. Skills
  are half-way:
  `skills.toml` has each one's Turkish name and its tip (a template the level's numbers fill),
  `classes.toml` the classes, their ranks' names and what each learns; skills' numbers and
  art are still the client's `magictype.dat` and `MagicEffect.ini`.
- `assets/`: what the game draws, as lists of the client's art it keeps (`maps.txt`,
  `ui.txt`), and art of our own.
- `build/` (not in git, all of it can be made again): `tools/` the upscaler's Python venv and
  models, `upscale/` every upscaled copy kept by its input, `fonts/`, `pack/` what ships (to
  R2), `picker/`.
- `state/` (not in git): the dev server's heroes, `state/fetih.db`.
- Screenshots, frames and other scratch go to the system's temp folder, never into the repo.

`crates/pack` builds `build/pack`: `cargo run --release -p pack` upscales the maps in
`assets/maps.txt` (nomos2-plksr, run by `crates/pack/upscale.py` from `build/tools`; set it
up with `crates/pack/setup.sh`) into one BC7 file, and fetches the fonts (Google Fonts) into
`files/`, which the client reads over its own (`pack files` does only that); `pack ui` bakes
the interface pictures `assets/ui.txt` lists at 4× into their own `ui.bc7` (list them again
with the client's `--shot … --textures FILE`); `pack picker` draws every map into a page to
choose them from.

`crates/server` is the game server, one process on one port (`net::PORT`, 5816) with no
separate login server: `cargo run --release -p server` (heroes in SQLite, `state/fetih.db`; it
reads the maps' cells from the same client files, all else from `data/`). Each hero has a
role (`net::Role`: banned, player, verified, moderator, game master, admin), set with
`cargo run --release -p server -- --role NAME=game_master`; the client shows the developer
panel (F12) to game masters and admins only, and the server carries out its orders
(`net::Command`: teleport, items, level, refill, outfit) for them only; their name shows a ` [GM]` tag. A connection's first message logs in and makes the hero if the name is new; then the
same connection plays; when it closes, the client quits. `crates/net` holds the messages both
sides speak. The server decides everything: the monsters (`data/spawns.toml`; wandering, hunting heroes, life, death, respawn) and who sees whom,
every blow and spell (`crates/server/src/world/fight.rs`: reach, timing, damage, statuses, XP,
experience, who dies), each hero's life, mana, level, skills, things worn and carried, and how it
looks, and how fast it may move. The client only asks (`Up::Swing`, `Up::Cast`, `Up::Swap`,
`Up::Use`, …), plays what it asked at once, and shows what the server says (`Down::Vitals`,
`Down::Status`, `Down::Struck`, `Down::Inventory`, …); what it foresees it never reports. Rules
both sides need (stats, gear, skill numbers, geometry, statuses) are in `crates/rules`. Heroes
hurt each other only off peaceful maps; the server drops a hero's old connection when it logs in
again. A headless `--script` keeps real time, so two scripted clients can play
together (`foe`, `trader`, `offer`, `raise`, `shackle`, `map`); the client's tests welcome it with a server
of their own.

- Keep it small: no crate, file or abstraction the code doesn't need yet.
- Comment only what the code can't say: a file layout, a client quirk, a measured number.
- Conquer is art, not a spec: copy formulas and timings that feel right, not its IDs or packets.
- Anything the client shows on screen, show it the way the client does, with its own assets:
  read how it draws it (sizes, colours, timings, when it shows) before writing it; never make up a look.
- On screen, a label names a thing; the control itself shows what it does. No caption, hint or
  note that explains a button, restates a label or narrates how to use the UI: if it needs one,
  fix the label or the design.
- Nothing on screen steals focus or shuts because of something else: a player flees, casts and
  picks from a window at once, so one thing never closes or blocks another.
- Show visible changes with `--shot` or `--frames`, as a game master (`map` and the
  developer panel then teleport).
- Commits: Conventional, one short line, no trailers. Small, per feature.

The Mac client 1383 (same art as Windows 5939) keeps its symbols, so it can be read to see how
the original does something: `~/Developer/co-clients/mac/1383/Conquer.app/Contents/
ConquerGameExe.app/Contents/MacOS/ConquerGameExe` (i386; the outer `Conquer` is only a
launcher). `nm <bin> | c++filt | grep CDlgMpcGoods`, then
`otool -tV -arch i386 -p <mangled name> <bin> | c++filt`, or Ghidra.
