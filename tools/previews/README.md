# Combat previews

Run from the repository root with the Windows 5939 files, the pack fonts, Rust, FFmpeg and FFprobe on PATH, and Python 3.11+ with Pillow. The pack virtual environment already includes Pillow on the development machine. Use a fresh output directory for each review. The temporary server requires loopback access and the renderer requires a GPU.

## Compare revisions

```sh
build/tools/venv/bin/python tools/previews/render.py --against a9a3a39 --rev 16de6e7 \
  --out /private/tmp/fetih-review bloody_scythe radiant_palm gaping_wounds
open /private/tmp/fetih-review/index.html
```

Omit `--rev` to capture working changes. Omit scene names to record every skill in each revision and the additional combat scenes. Use a compatible trusted local revision. Each version compiles and runs its own combat and rendering code. The source adapter checks for expected insertion points and stops if they change. If a skill exists on just one side, render the two directories separately without selecting that key on the older side.

## Refresh one clip

```sh
python3.12 tools/previews/render.py --out /private/tmp/fetih-review/current radiant_palm
build/tools/venv/bin/python tools/previews/compare.py /private/tmp/fetih-review \
  --left a9a3a39 --right work radiant_palm
```

The first command also works on its own for clean clips. Use `compare.py ROOT --index-only` to index a directory with just a `current/` subdirectory. Keep the gallery with its media folders. No web server is needed. In the player, Space toggles playback and the arrow keys step through source frames. The gallery plays synchronized 30 fps comparisons at quarter speed by default and remembers your speed choice while switching clips. The download link uses the quarter-speed copy in `slow/`. Select a damage or impact frame to pause there. Teal marks show current hits and amber marks show earlier hits. Sound turns on the clip's game sounds. On a skill with a `shake` in `data/skills.toml`, yellow marks show when its view starts up, drops from the top and is at rest; play at 1× and press S, D or E where you hear each, then copy the line into the skill.

Class filtering uses each class’s learned skills in `data/classes.toml`. A skill shared by two classes appears under both. The `.levels` files carry the client’s Turkish tooltip for each rank, with its next rank requirements. Selecting another level updates the text. The recording shows the highest rank.

Run `compare.py ROOT --verify` on a complete gallery to check skill coverage, rank descriptions, selected combat outcomes, marker bounds and comparison lengths.

## Scene rules

- The recorder builds temporary test copies under `build/previews/`. It uses the client's test login, in-memory SQLite, a synthetic walkable grid and fixed practice targets or a second hero. A map key supplies PvP eligibility. No terrain, map objects, map files, spawns from the live world, HUD or saved heroes are needed. Run one rendering command at a time.
- A simulation tick is 1/30 second. Frame 12 is the action cue, labeled frame zero in comparisons. Incoming blows and follow-up attacks can start later. The fixed camera preserves camera shake where supported. Each sound the client plays is laid over the clip at its frame and logged as `sound`. Quarter-speed copies have no sound. Output is H.264 at 768 × 576 per view.
- Each scene equips a class preset, teaches the selected skill at its highest rank and sets up resources, positions and a deterministic random seed. Chosen seeds exercise passives and defenses. These clips do not measure normal proc rates or network latency. Charging Vortex waives its unavailable equipment requirement only in the copied skill table to preview the art.
- The text file next to each standalone MP4 records frame numbers and client/server messages. Comparison marks count server damage notifications, including individual targets hit on one frame. Blue markers show separate server impact frames, including healing, dodges, spell resolution and XP activation. Simultaneous impacts share one marker. Logs made before impact tracking may have only damage markers. Check the messages before using a clip as a tutorial.
- Extra scenes are `melee`, `archery`, `throwing_knife`, `duel`, `receive_hit`, `spell_hit`, `dodge`, `archer_bane_miss` (a grounded opponent), `death`, `miss`, `jump_attack`, `jump`, `run` and `sit`. Edit `record.rs` for choreography or framing, `stage.rs` for server fixtures and `compare.py` for the timeline. The fixture is a short demonstration of each skill. Long buffs and repeated attacks can continue beyond the clip.
