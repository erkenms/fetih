Fetih Online: a Conquer Online remake in Rust. Run with `cargo run --release -p CRATE`; each crate's `main.rs` lists its flags.

**Design**: `design/README.md` holds the purpose, how each system and class works, and what waits. Read it before you change how the game plays, and change its pages in the same commit. Players read `game.md`, `classes/` and `systems/` as the website's guide: change their Turkish in `design/tr/` too, and list a new page in `crates/web/src/guide.rs`. Items, skills, monsters, shops and NPCs are listed there from `data/` by `lists.rs`: never copy their numbers into a page. When told only "iterate", do what its "Iterate" says.

## Crates

- **`client`**: The game; needs `web` and `server` running. `--email E --password P --name N [--class C]` signs in and plays; `--lang en|tr`. Headless: `--script`, `--shot`, `--frames`; two scripted clients can play together, in real time.
- **`server`**: One process on port 5816, for the game and for browsers (a WebSocket over HTTPS with `--cert DIR`; from this machine without), saves to `state/fetih.db`. It decides everything: the client sends intents (`Up`), plays them at once, and corrects itself by `Down`. `--role EMAIL=game_master` gives a role; a GM has orders in the chat (`/` lists them) and F12 (Tab: the world editor, which writes `data/*.toml`: commit those).
- **`web`**: The website on 127.0.0.1:8080, in English and Turkish (`data/lang/*/web.toml`). Only it sees passwords; it gives the game one-time tickets. `/admin` (`admin.rs`, `web/pages/admin/`) is the game masters' panel over both databases.
- **`sheet`**: Draws `/character/NAME`, and in the panel a hero's bag and skill tree, in the visitor's browser with the client's code (`ui/profile.rs`). Run `crates/sheet/build.sh` after changing the client, `net`, `rules` or `data/`, then start `web` again: it makes this and `play`.
- **`play`**: The whole game in a browser, at `/play`: `client` with the feature `game`, in a worker (`web/play*.js`). Needs WebGPU. It reads each file as it needs it, and a file not yet here stops the game: `Player::ahead` names what to fetch first.
- **`store`**: SQLite. To change the schema: edit `TABLES`, add a step to the end of `STEPS`, raise `SCHEMA`. New columns go last. Never change a released step or `schema_14.sql`.
- **The log**: `log.db` beside `fetih.db`, backed up daily: all history goes there, never into `fetih.db`. `TABLES` in `store/src/log.rs` says what each table holds, `KEPT` what goes after how many days. What a person may need to find a fault, a cheater or a bot goes there by `store::log` (`log::info("level_gained")`), never by `eprintln!`; in the world, `Player::logs` adds who and where. Set `record::cause` before things change hands for a reason that isn't the order's own. Never log an e-mail, password, ticket or link. What fails on the player's computer comes by `fault::tell` in the client, `tellFault` in `web/play.js` and `tell` in the launcher, as `client_fault`: never by `eprintln!` alone, which nobody sees in a browser.
- **`net`**, **`rules`**: Shared by client and server. After a change to either, the server refuses older clients: build both.
- **`data`**: Embeds and checks `data/`.
- **`tq`**: Reads the original client's file formats.
- **`pack`**: Makes `build/pack`, all that the game reads, from `assets/game`: run it after any change there. `pack take` brings in what is newly needed; `pack put PICTURE PATH` replaces a picture; `pack list` says what uses each asset; `pack tower` makes the tower's rooms anew, always the same.
- **`publish`**: `push` and `pull` sync `assets/` with the private bucket `fetihoyun-source`; `release` publishes to `fetihoyun-download`. Keys come only from the environment. Never change `cut.rs`'s numbers: every player would download everything again.
- **`launcher`**: Installs, updates and starts the game. Raise `manifest::FORMAT` if older launchers would install a manifest wrongly.

**Deploying**: the "Publish" workflow on `main`, by hand (`gh workflow run publish.yml`). Tick the pack after a change to it or the website's art. The machine is NixOS, all of it in `deploy/` and `flake.nix`: never change it by hand. Its state is in `/var/lib/fetih`; `fetih-restore` lists the backups. New machine: `deploy/install.sh`, a deployment with the pack, `deploy/secrets.sh`, `fetih-restore NAME`, then the DNS record `game` ("DNS only": Cloudflare's proxy would slow the game) and GitHub's `FETIH_MACHINE` and `FETIH_MACHINE_KEY`.

## Data and assets

- **`data/`**: TOML keyed by our own names. Never use client IDs; items alone still have the client's `type`.
- **Words**: Every line a player reads is in `data/lang/en/` and `data/lang/tr/`: add to both. The server sends keys (`net::Line`), never text. `lang/*/original/` is only for reference.
- **Skills**: Q is the main strike, W utility, E a dash or pull, R the ultimate, D and F one more each. T goes away. No stamina or XP skills; all have cooldowns.
- **Spawns**: `spread = 0` stands at its post. An aide and its messenger lead each camp; kings are never placed. `design/systems/camps.md` says how camps should become.
- **Bound items** (`…(B)`) can't be sold, traded or put in a stall.
- **`assets/`** (gitignored; a new worktree needs the link): `game/` is every finished asset and nothing else; `originals/` what they were made from, never changed. Pictures we redraw have no words: the client writes them.
- Put screenshots and scratch files in the system temp folder.

## Rules

- **Before launch**: Target only the current version. Do not add or keep code solely for backward compatibility.
- **Keep it small**: No crate, file, abstraction, comment or document not needed yet. Comment only what code can't say: a file layout, a client quirk, a measured number.
- **Look like the original**: Study how the original client draws a thing (sizes, colours, timings) and use its art; never invent a look. Its formulas matter only as far as they feel right.
- **Self-evident UI**: No captions, hints or notes: fix the label or the design. Nothing steals focus or closes another window.
- **Not a phone game**: The world does not explain itself. No rules, minutes or counts in what NPCs say, no NPC bubbles, no levels in names, no "you won" lines, no boxes behind buttons. `design/README.md`, "What this game is", has the owner's word on this.
- **See it**: Check visible changes with `--shot` or `--frames`, as a GM.
- **Commits**: Conventional, one short line, no trailers, small per feature.
- **Tests**: Do not run tests.


The original's code: Mac client 1383, with symbols, at `~/Developer/co-clients/mac/1383/Conquer.app/Contents/ConquerGameExe.app/Contents/MacOS/ConquerGameExe` (i386): `nm BIN | c++filt | grep CDlgMpcGoods`, then `otool -tV -arch i386 -p MANGLED BIN | c++filt`.
