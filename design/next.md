# What waits

Best first. Take the first that nobody has a branch for, or do better: see "Iterate" in `README.md`. Remove an item when its work is on `main`. Reorder, rewrite, add and throw away as you learn: this is a list of ideas, not of orders. *Mechanical* and *creative* say which kind of agent does it best.

## For the owner

Nothing.

## 1. The hunting pool (mechanical)

Read `game.md`, "The hunting pool". Build it for the account, in `store`, `server`, `net` and `client`.

- Rewards go through `reward` and `monster_loot` in `crates/server/src/world.rs`. When a team shares a kill, each member who is paid spends 1 of its own pool; one with an empty pool gets nothing, and its share is not given to the others. Drops need the killer's pool.
- The day is the server's day in Istanbul, as for gifts. Days away fill the pool too, up to its limit.
- Show what is left where a hunting player sees it, in the original's style, without a caption.

Done: with a scripted hero, kills at level 40+ lower the pool, an empty pool pays nothing, a new day adds 300, 900 is the most, and two heroes of one account share it.

## 2. Camps in the data and the server (mechanical)

Read `systems/camps.md`. Add a camp to `data/spawns.toml` beside today's spawns: its place, how far its rim is, and who stands where in it.

- The server wakes, resets, heals and returns a camp as one, as `systems/camps.md` says. Kings still come after six aides.
- `data` checks when it is built: two camps of a map have 40 free cells between their rims, unless the file names the pair as parted by walls. The message says which two and how far.
- Spawns that are not camps work as before: the maps move over one at a time.
- The GM's world editor can show, move and save a camp.

Done: one trial camp wakes together, goes home and heals together, and returns whole. A second camp put too near stops the build. Remove the trial.

## 3. Marked blows (mechanical, then the look)

Read `systems/monsters.md`. After item 2. Let a monster kind have marked blows in `data/monsters.toml`: shape (circle, line, fan, ring), size, warning time, wait between two, harm, and what it does (stun, hold, slow, push, pull, poison, or something left on the ground).

- The server strikes who is in the shape when the time is over, and keeps the rules of "Keep it fair". Use the effects that skills already have (`rules/src/status.rs`, `fight/placed.rs`) before you write new ones.
- The client draws the mark from the moment it hears of it, for the time that is left.
- Turn the messenger's lightning into a marked circle.
- Take a kill's experience out of `life`, into a number of its own with today's values, so that life can change alone.
- Then, as work of its own for a creative agent: how marks look on sand, grass and stone.

Done: with `--frames`, a hero that jumps away in time is not hurt, one that stays is, and mark and harm have the same shape.

## 4. The first real ground: the bandits (creative)

Read `systems/camps.md` and `systems/monsters.md`. After item 3. Make the bandits' ground in Phoenix Castle again: only bandits, their elite, aide, messenger and king, level 32. Leave the other grounds of the map.

- Look at the map first, with `--shot` as a GM, all over the ground. Choose places the land offers and give each a name for the report.
- Give the bandits their trick and tune the camps until both sides of "The test" are true, with at least a trojan, an archer and a taoist.
- Bring: a picture of the whole ground with camps and gaps, a picture of each camp, frames of one fight, and a table of the test (class, camp, seconds, life left).

This is the pattern for all others, so the review is strict: it must be a good fight, not only pass the test.

## 5. The other grounds (creative, one agent for each map)

After item 4 is on `main`. The same work and the same report, for one of: the rest of Phoenix Castle, Twin City, Ape City, Desert City, Bird Island, Mystic Castle. Read the bandits' camps as an example of quality, not as a mould: another kind is another fight.

## 6. What the shops sell (creative)

Needs nothing else, so do it whenever the items above are taken. Go to every shop and keeper as a player and ask of each thing: would this person sell it here, does anybody want it, is it a step on a road or only one more line? Look at the whole road of gear, not at single things: 939 things in 22 shops, and all of it only costs silver. Remove, move and price again. Then write `systems/shops.md`: who sells what, and why.

## 7. What a player waits for, and hears (creative)

Play an ordinary evening and note each moment in which the player can only wait, and each sound that is too loud or too quiet beside the others. Then mend them all by one thought, not one by one.

Known so far: the arrivals (`crates/client/src/air.rs`) last from 1.35 seconds (the dragon) to 2.75 (the chasm), with leaves at 2.1 and feathers at 2.2. Some may also show too much, and their sounds are not equally loud. Measure loudness; do not guess it.

## 8. The thief in Tiger Cave (creative)

Read `systems/steeds.md`. The road into the cave from Phoenix Castle, one plain chase, the saddle, and the stableman. Only this cave. Play it ten times before you say that it is fun.

## 9. Numbers that look wrong (mechanical)

Measure, then mend: Performer's +1,000 attack and Wrangler's +1,200 life (`systems/hero.md`), GapingWounds on kings (`classes/ninja.md`), whether a water taoist can hunt alone (`classes/taoist.md`).

## 10. Pages before work (creative)

Each needs its page thought through before anybody builds: the forge and what a meteor does (`systems/gear.md`), the arena's shop (`systems/arena.md`), what power the tower gives, what death costs (`systems/pk.md`), guilds and houses (`systems/friends.md`).

## Looked at

So that the loop comes to everything. When nothing above waits, take the oldest row, go through it as the five players of `README.md`, and mend what you find. Split a row or add one when it is too big.

| What | Last |
|---|---|
| Website, account, first login | never |
| Making and choosing a hero | never |
| The first 40 minutes | never |
| Twin City and its keepers | never |
| Phoenix Castle | never |
| Ape City | never |
| Desert City and Mystic Castle | never |
| Bird Island | never |
| The market and booths | never |
| Shops and prices | never |
| Gear, looks and garments | never |
| Each class alone, hunting | never |
| Each class against each | never |
| The tree and subclasses | never |
| Monsters, kings and bosses | never |
| Death, PK, guards and jail | never |
| The arena | never |
| Teams, marriage, gifts, nobility | never |
| Steeds | never |
| Windows, buttons and keys | never |
| Arrivals and effects | never |
| Sounds and music | never |
| Words, in English and Turkish | never |
| Quests, and what to do tomorrow | never |
| What a bot or a cheat could do | never |
| Speed, on an old computer | never |
