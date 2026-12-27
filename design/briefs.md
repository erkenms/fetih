# Briefs

The work in order. Give an agent one line: *"Do brief N in design/briefs.md."* Remove a brief when its work is on `main`.

For every brief: read `AGENTS.md`, `game.md` and the files the brief names. Work on a branch of your own and do not merge it. Finish with a short report: what you did, what you measured, where you left the design and why, what you are not sure of. Say plainly what you did not check.

## 1. The hunting pool (mechanical)

Read `game.md`, "The hunting pool". Build it for the account, in `store`, `server`, `net` and `client`.

- Rewards go through `reward` and `monster_loot` in `crates/server/src/world.rs`. When a team shares a kill, each member who is paid spends 1 of its own pool; one with an empty pool gets nothing, and its share is not given to the others. Drops need the killer's pool.
- The day is the server's day in Istanbul, as for gifts. Days away fill the pool too, up to its limit.
- Show what is left where a hunting player sees it, in the original's style, without a caption.

Done: with a scripted hero, kills at level 40+ lower the pool, an empty pool pays nothing, a new day adds 300, 900 is the most, and two heroes of one account share it.

## 2. Camps in the data and the server (mechanical)

Read `world.md`. Add a camp to `data/spawns.toml` beside today's spawns: its place, how far its rim is, and who stands where in it.

- The server wakes, resets, heals and returns a camp as one, as `world.md` says. Kings still come after six aides.
- `data` checks when it is built: two camps of a map have 40 free cells between their rims, unless the file names the pair as parted by walls. The message says which two and how far.
- Spawns that are not camps work as before: the maps move over one at a time.
- The GM's world editor can show, move and save a camp.

Done: one trial camp wakes together, goes home and heals together, and returns whole. A second camp put too near stops the build. Remove the trial.

## 3. Marked blows (mechanical, then the look)

Read `fights.md`. After brief 2. Let a monster kind have marked blows in `data/monsters.toml`: shape (circle, line, fan, ring), size, warning time, wait between two, harm, and what it does (stun, hold, slow, push, pull, poison, or something left on the ground).

- The server strikes who is in the shape when the time is over, and keeps the rules of "Keep it fair". Use the effects that skills already have (`rules/src/status.rs`, `fight/placed.rs`) before you write new ones.
- The client draws the mark from the moment it hears of it, for the time that is left.
- Turn the messenger's lightning into a marked circle.
- Take a kill's experience out of `life`, into a number of its own with today's values, so that life can change alone.
- Then, as work of its own for a creative agent: how marks look on sand, grass and stone.

Done: with `--frames`, a hero that jumps away in time is not hurt, one that stays is, and mark and harm have the same shape.

## 4. The first real ground: the bandits (creative)

Read `world.md` and `fights.md`. After brief 3. Make the bandits' ground in Phoenix Castle again: only bandits, their elite, aide, messenger and king, level 32. Leave the other grounds of the map.

- Look at the map first, with `--shot` as a GM, all over the ground. Choose places the land offers and give each a name for the report.
- Give the bandits their trick and tune the camps until both sides of "The test" are true, with at least a trojan, an archer and a taoist.
- Bring: a picture of the whole ground with camps and gaps, a picture of each camp, frames of one fight, and a table of the test (class, camp, seconds, life left).

This is the pattern for all others. **Stop here until the owner has played it.**

## 5. The other grounds (creative, one agent for each map)

After brief 4 is approved. The same work and the same report, for one of: the rest of Phoenix Castle, Twin City, Ape City, Desert City, Bird Island, Mystic Castle. Read the bandits' camps as an example of quality, not as a mould: another kind is another fight.

## 6. The day's other parts

Not ready. The arena's shop, the forge and the tower each need one more talk with the owner first: see "Not decided" and "Open questions".
