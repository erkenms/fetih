## Crates & Running

- **`crates/tq`**: Reads Conquer client files.
- **`crates/client`**: Game client (server-only, no offline mode).
  `cargo run --release -p client` opens one screen (`select.rs`): Star Land's sky between the Windows client's Flash login bars, with the account panel (`login.rs`) on the lower bar. Signed in, the heroes stand on Star Land's platforms, and empty platforms open the hero creation screens (`create.rs`, after the Mac client's `CDlgRoleChoose`/`CDlgRoleCreate`). Each login gets a one-time ticket from the website (`--web URL`), so the website must run too; only the website sees passwords. "Save Account" keeps a 90-day login in the app's support folder (`Saved`), which signs in at start; the panel's sign-out button forgets it.
  `--email E --password P` (or `FETIH_EMAIL` and `FETIH_PASSWORD`) signs in at start; `--name N` plays N, makes it with `--class C`, or opens creation with N typed. Headless runs never read or keep the saved login, and the script's first commands drive the screens. The language beside the account panel switches and is kept; `--lang en|tr` sets it for one run.
- **`crates/web`**: Independent website on 127.0.0.1:8080 (`cargo run --release -p web`). Register accounts here. Templates and assets in `web/` reload on request. It is in Turkish; its forms answer from `web/text.toml`. Generate local art and the heading font into `web/art/` with `build/tools/venv/bin/python web/art.py`.
- **`crates/store`**: SQLite schema, accounts, sessions and game tickets, shared by web and game. Both accept `--db FILE`. No migrations: bump `SCHEMA` on a change and delete `state/fetih.db`.
- **`crates/server`**: Single-process server on `net::PORT` (5816): `cargo run --release -p server`.
  Reads map cells from client files, everything else from `data/`, heroes in SQLite (`state/fetih.db`). First message redeems a website ticket (auto-creating up to three named heroes per account) and plays on that connection.
  - **Roles**: Kept per account; set via `--role EMAIL=game_master` (`net::Role`: `banned`, `player`, `verified` (confirmed e-mail), `moderator`, `game_master`). Only GMs get the ` [GM]` tag, the F12 bar, and `net::Command` (`teleport`, `items`, `level`, `refill`, `outfit`).
  - **Authority & sync**: Server is authoritative for spawns (`data/spawns.toml`), visibility, combat (`crates/server/src/world/fight.rs`), and hero state. Client sends intents (`Up::*`), plays them locally immediately, applies server truth (`Down::*`), and never reports its predictions.
  - **Testing**: Headless `--script` keeps real time so two scripted clients can play together.
  - **Arena Qualifier**: One against one or team against team, from level 40 (`rules::arena` pairs by points and scores; `world/arena.rs` runs queue, call, fight and the daily ranking). Heroes play on while queued. All matches share the map `new_arena`, each in a room of its own (`Player::room`), where only foes can be hurt, nobody revives and nothing is a crime.
  - **World editing**: A GM's F12 bar (`gm.rs`) opens the world editor (`editor.rs`); Tab goes between it and play, where the bar has windows for the hero, items, monsters, movement and graphics. The editor's camera is free of the hero and zooms out to the whole map; the map's name switches maps. Click or drag NPCs, monster spawns, portals and the revive and start points, near or far; Block and Open paint walkability. Edits save at once to `data/maps.toml`, `data/npcs.toml`, `data/spawns.toml` and, for NPC names, `data/lang/*/npcs.toml` (`--data DIR`): commit those files. Cmd-Z and Cmd-Shift-Z undo and redo them in the current GM session. NPCs can stand on blocked cells. A GM editing the world can't be hurt. Its widgets (`panel.rs`) are drawn with the client's art.
- **`crates/net`**: Wire protocol messages. A change to it or to `crates/rules` makes the server turn away clients built before it (`net::build`), so build both.
- **`crates/rules`**: Shared client/server rules.
- **`crates/pack`**: Builds `build/pack`, all that the game and the server read (`FETIH_PACK` or `--pack DIR` names another, whole or in the launcher's parts): upscaled copies (`*.bc7`), the other files as they are (`files.bin`), fonts and our own art (`files/`). Run all of it after a change to what `data/` or the code uses; `pack files`, `pack ui` or `pack roles` runs a part. `pack list` writes `build/assets.tsv`: every file the game can need, found from `data/`, the client's tables and the names in our code, as `original`, `upscaled`, `ours` or `unused`. Only `pack` reads original files, and never an installed client's: those we use are in `build/originals`, from the private bucket (`publish pull originals`). Without the upscaler it builds from the finished copies in `build/upscale/bc7` alone. To take more of them, for a new item or map say, run `pack originals` with `FETIH_CLIENT` (Windows 5939) and `FETIH_MAC_CLIENT` (Mac 1383's `Resources`) naming the installed clients; it adds what `data/` now needs and removes nothing. `pack launcher` makes the launcher's art in `build/launcher`.
- **`crates/publish`**: Keeps what we build from in a private bucket and publishes the game to a public one, both on R2 (`cargo run --release -p publish` lists its commands).
  - **Inputs**: After a new painting (`art.py`), upscale or original, `publish push` uploads what changed to `fetih-private`; `publish pull` fetches what is missing. Neither deletes or replaces your files unless told (`--delete`, `--force`).
  - **Release**: `publish release` cuts files into parts of about 4 MB at places their bytes choose, named by their hash and never changed, uploads the new ones and last the signed `manifest`. What isn't given stays as published. Never change `cut.rs`'s numbers: every player would download everything again. `publish rollback N` publishes version N again; `publish prune --delete` removes versions past the last five and two weeks.
  - **Keys**: Only from the environment: `R2_ENDPOINT`, `R2_KEY_ID`, `R2_SECRET`, `FETIH_SIGNING_KEY`. The public signing key is `crates/launcher/update.pub`. `--store DIR/` works in a folder instead of a bucket.
  - **GitHub**: The "Publish" workflow, started by hand on `main`, builds what is ticked for macOS, Windows and Linux and publishes it. Tick the launcher only when it changed.
- **`crates/launcher`**: What players download: installs, updates, repairs and starts the game (`install.rs` has the folder's layout), and replaces itself (`own.rs`). Development needs none of it. A test build names its site and key as it is compiled: `FETIH_UPDATE_URL`, `FETIH_UPDATE_KEYS`; `--home DIR` installs elsewhere; `--shots DIR` draws every look of its window. Raise `manifest::FORMAT` when older launchers would install a manifest wrongly.

## Directories

- **`data/`**: TOML keyed by our own names (maps/portals, monsters, spawns, NPCs, shops, items). `crates/data` embeds it and validates all references. Never use client IDs—name art only by what it is (map file, model look).
  - **Words**: `data/lang/en/` has every line a player reads, a file per kind (`text.toml` for what the code says: `data::text("key")`); `data/lang/tr/` the Turkish. A line commented out there isn't translated yet and is said in English (`grep '^# [a-z0-9_]* = ' data/lang/tr/*.toml`). Add a line to both. The server speaks no language: it sends `net::Line` (a key and what fills its `%s`). `data/lang/*/original/` is the rest of the client's own text, by its IDs, for reference; the game never reads it.
  - **Items**: `items.toml` owns every item; `gear.toml` gives gear stats by kind, level and quality; `itemtype.dat` is never read. Still keyed by client `type` in saves, messages, and art until own IDs exist.
  - **Blessings**: A stack's third number is the percent of any blow its wearer is spared: 1, 3, 5, then 7 (`rules::gear::next_bless`). Ethereal in the Market (`blesses` in `npcs.toml`) raises it for Super Tortoise Gems.
  - **Bound items**: Named `…(B)`; `rules::gear::BOUND` is added to a stack's third number. No shop, trade or stall takes one, and it is gone when dropped. New heroes wear their class's `starter` (`classes.toml`), all bound.
  - **Skills (in progress)**: `skills.toml` and `classes.toml` (classes, ranks); numbers and art still come from `magictype.dat` and `MagicEffect.ini`.
  - **Guards**: Monsters with `guard = true` (`crates/server/src/world/guard.rs`). `city_guard` (red) stands inside cities, `gate_guard` (blue) at their doors, `road_guard` (yellow) outside. In `spawns.toml`, `spread = 0` stands at its post facing `dir`; a larger `spread` patrols.
  - **Ranks**: A species has an elite, a messenger (`messenger`: lightning, each bolt sends one more monster), an aide and a king (`king`: comes when six of its aides fall on a map, leaves after five idle minutes). In `spawns.toml` an aide and its messenger lead each camp; kings are never placed. A pack at a ground's rim is what a hero of its level beats with plain blows.
  - **Promotion**: `promotions.toml` owns each rank's level, item and tree points; a class's Job Center master (`promotes` in `npcs.toml`) raises it, and the Quest button shows the class's ranks (`ui/quest.rs`). Masters are drawn as heroes from `NpcX.ini`.
  - **Presents**: Items with `present` in `items.toml`: flowers go to women, gifts to men (`crates/server/src/world/gift.rs`), kept by receiver, sender, kind and day in the `present` table; days change at midnight in Istanbul.
  - **Passive tree**: `tree.toml` owns skill points, every node (class starts, skills, stat bonuses, keystones, weapon masteries) and their links; heroes learn skills only there.
- **`assets/`**: Kept client art lists (`maps.txt`, `ui.txt`).
- **`art`** (gitignored; a folder, or a link to one): our own art as the client draws it. Paintings go in `sources` beside it, as big as they come; `build/tools/venv/bin/python crates/pack/art.py` cuts and shrinks the new ones into `art`, and `pack files` ships them, and `publish push` keeps them. It also redraws the client's own pictures from ours into `art/over`, which `pack ui` takes instead of the upscaled copies. Upscaled copies are kept in `upscaled` beside `art`, which `build/upscale/done` links to; what we have redrawn isn't upscaled. Paint no words: the client writes them (`menu_*` in `text.toml`).
- **`build/`** (gitignored, regenerable): `originals/`, `tools/` (upscaler venv/models), `upscale/`, `fonts/`, `files/` (hero creation and login art on its way into the pack), `launcher/`, `pack/`, `picker/`.
- **`state/`** (gitignored): `fetih.db`.
- Put screenshots, frames, and scratch files in the system temp dir, never in the repo.

## Rules

- **Keep it small**: No crate, file, or abstraction not needed yet.
- **Comments**: Only what code can't say (file layout, client quirk, measured number).
- **Conquer is art, not a spec**: Match formulas and timings that feel right, not its IDs or packets.
- **Visual fidelity**: Inspect how the original client draws each UI/visual element (sizes, colours, timings, show conditions) and use its assets; never invent a look.
- **Self-evident UI**: Labels name things; controls show actions. No explanatory captions, hints, or notes—fix the label or design instead.
- **Non-blocking UI**: Nothing steals focus or closes another element (players move, cast, and use windows at once).
- **Verify visually**: Capture visible changes with `--shot` or `--frames` as a GM (`map` / F12 teleport).
- **Commits**: Conventional, one short line, no trailers, small per feature.

## Original Client Reference

Mac client 1383 (same art as Win 5939) keeps symbols:
`~/Developer/co-clients/mac/1383/Conquer.app/Contents/ConquerGameExe.app/Contents/MacOS/ConquerGameExe` (i386; outer `Conquer` is only a launcher).

Inspect with `nm <bin> | c++filt | grep CDlgMpcGoods`, then `otool -tV -arch i386 -p <mangled name> <bin> | c++filt`, or Ghidra.