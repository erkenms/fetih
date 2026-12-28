# What waits

Best first. Take the first that nobody has a branch for, or do better: see "Iterate" in `README.md`. Remove an item when its work is on `main`. Reorder, rewrite, add and throw away as you learn: this is a list of ideas, not of orders. *Mechanical* and *creative* say which kind of agent does it best.

## For the owner

- Play the thief in Tiger Cave a few times (the Mount Officer in Phoenix Castle leads there). Is it fun? Only a person can say, and the two other caves wait for it.
- Climb the first ten floors of the tower (TowerKeeper, in the middle of Twin City, from level 40). Would you come back tomorrow for three more? Where did it bore you?
- At the next release, push the assets and tick the pack: Pray's green ring (`halo_mu_cyc/3.dds`) is new in it.
- Play a pirate and a trojan for ten minutes each, with sound, and use a few city scrolls. Is anything too quiet now? Agents measured it and cannot hear it.

## 1. The tower after floor 30 (creative) [tower]

`systems/tower.md` has the page. A hero reaches floor 30 in ten days, so this must not wait long. But first hear what a person says of the thirty (see "For the owner").

- The floors have rooms and companies, but no twists yet: build two or three (no jumps; the floor burns from the rim; two kings that must fall together) and give floors 31 to 60 to them, not only more monsters.
- The nine mazes look alike. Look at the ice crypts, the glacier and the star land: is one of them right for floors 31 to 60?
- An archer in the air is not reached by who fights at arm's length. See whether she can win floors so.
- The four classes that did not climb: warrior, ninja, pirate and the water taoist.

## 2. The skills: what is left (creative) [skills-rest]

All classes have their six keys. Left:

- The pirate's Q on an enemy within 2 paces is a thrust of the rapier: the same damage and chain, but it looks and sounds like steel (`classes/pirate.md`).
- Ninja and fire taoist are the quickest against heroes (`systems/fighting.md`): one cast of the ninja's fog takes near 30% of a life. Change such a thing against heroes only (`monsters` in `skills.toml` keeps the share against monsters), or the hunting changes too.
- Taking a skill away: remove it from `skills.toml` and `tree.toml`, or heroes keep it and its points. Link the nodes behind it anew.

## 3. The other grounds (creative, one agent for each map) [grounds-MAP]

As the bandits', ratlings' and fire spirits' grounds in `systems/camps.md`: look at the land, place camps, give the kind its trick, play the test with `fight` and write its table. One of: Phoenix Castle's winged snakes, Twin City, Ape City, Desert City, Bird Island, Mystic Castle. Leave a free way through: Pathfinding goes round packs only where there is room. Read the existing camps as an example of quality, not as a mould: another kind is another fight.

The trojan is twice as quick in a camp as the archer and three times as quick as the taoist: see [numbers] and the class pages.

## 4. What the shops sell (creative) [shops]

`systems/shops.md` has the page, and gear has its prices. Left: what is weak there. Look at potions and a keeper whose goods are worth a look every day.

## 5. What a player waits for, and hears (creative) [waits-sounds]

Arrivals are short and effects have one ceiling (`systems/sounds.md`). Left:

- Play an ordinary evening and note each moment in which the player can only wait. Then mend them all by one thought, not one by one.
- The music: its recordings differ by 20 decibels in their first seconds. Measure whole pieces before you change them, for some begin softly on purpose.
- Which few moments deserve to be louder than all others?

## 6. The day, a second look (creative) [day]

The Quest window shows what is left and what comes tomorrow (`game.md`). Left:

- Who never opens it sees none of it. Would a player want it once, for example in the question that asks before leaving the game?
- The arena row counts solo wins only, but a team's wins earn honor too.
- "Go" for the thieves leads to the Mount Officer even from inside the cave.
- Nothing marks the moment a day's work is done. A small one, without a reward, may be enough.
- Below level 40 only hunting and the thieves are open. What does a hero of level 20 look forward to tomorrow?

## 7. The right numbers (mechanical, judged by a creative one) [numbers]

Combat formulas, damage, life, cooldowns, drops, silver, experience: all of them were only somewhere to start. For each, first say what the player should feel (how long a fight between equals lasts, how many mistakes one may make, how often something good falls, how far the next goal is). Then find the numbers that give it: work them out, let scripted heroes fight many times, and change them until the measurement fits the feeling. Write the feeling on the page beside the number, so that the next agent can judge both. Do it again after the skills change.

A script that measures the road: a hero in shop gear, with the points and the main skill of its level, 45 seconds beside monsters of that level. Levels 37 to 102 were played with trojan, archer and fire taoist, one to three times each: with their skills all live through 35 seconds, except a fire taoist of 42 at the fire spirits, who fell twice of two. The archer ends nearly dead at 62 and 77. 

Duels are measured too (`systems/fighting.md`). Left there: the archer, whom fire taoist and pirate beat in 5 to 6 seconds.

Every class of level 7 to 102 was played alone against three plain monsters at a time, with skills and passives, 40 seconds each. Kills a minute from level 47 on: ninja 77-95, warrior, pirate, monk and trojan 43-53, fire taoist 34-46, archer 26-34, water taoist 22-28. Left: the ninja is twice the middle, and the archer is the slowest while young (20-25 up to level 12, others 34-64) and has the least life. The one that stands still falls at 22: one that keeps her distance lives, but kills no more. Tried and left out, because nothing changed: RapidFire a third stronger against monsters, ScatterFire half again stronger and nearly twice as often. A single hit of hers does what the others' do; her fan only meets what stands before her, and scripts stand amid monsters. Let a person line them up first.

Every class was played against 14 bosses and 2 kings of its level, alone (`systems/monsters.md`). They win 109 of 128. Left: archer and trojan lose or run out of time in 3 or 4 of 16, mostly where a mark lies about the boss for seconds, and the two taoists need 50 to 100 seconds from level 20 on. Look at them with a person at the keys. Elites, aides and plain ones above the bandits still have no trick of their own: [grounds-MAP].

## 8. Pages before work (creative) [pages-TOPIC]

Each needs its page thought through before anybody builds: the daily tasks that give study points (`systems/hero.md`), the forge and what a meteor does (`systems/gear.md`), the arena's shop (`systems/arena.md`), what death costs (`systems/pk.md`), guilds and houses (`systems/friends.md`).

## Looked at [look-ROW]

So that the loop comes to everything. When nothing above waits, take the oldest row, go through it as the five players of `README.md`, and mend what you find. Split a row or add one when it is too big.

| What | Last |
|---|---|
| Website, account, first login | 2026-12-27 |
| Making and choosing a hero | 2026-12-27 |
| The first minute | 2026-12-28, empty skill slots |
| Levels 5 to 15, and the first promotion | 2026-12-28 |
| Twin City and its keepers | 2026-12-28 |
| Phoenix Castle, its city and keepers | 2026-12-28 |
| Ape City | 2026-12-28 |
| Desert City and Mystic Castle | 2026-12-28 |
| Bird Island | 2026-12-28, storekeeper stock |
| Face-to-face trade requests | 2026-12-28 |
| The market and booths | 2026-12-28 |
| Shops and prices | 2026-12-28, gear levels |
| Gear, its numbers and shops | 2026-12-28 |
| Looks and garments | 2026-12-28, dye previews |
| Each class alone, hunting | 2026-12-28 |
| Each class against each | 2026-12-28, by scripts that stand still |
| The tree and subclasses | 2026-12-28, skill shortcuts |
| Monsters, kings and bosses | 2026-12-28 |
| Death, PK, guards and jail | 2026-12-28 |
| The arena | 2026-12-28 |
| Team invitations | 2026-12-28 |
| Marriage | 2026-12-28 |
| Team hunting, gifts, nobility | 2026-12-28 |
| Steeds | 2026-12-28 |
| Windows, buttons and keys | 2026-12-28, skill bindings and shop wheel |
| Arrivals and effects | 2026-12-28, arrivals only |
| Sounds and music | 2026-12-28, loudness of effects |
| Words, in English and Turkish | 2026-12-28, open shop tabs |
| Quests, and what to do tomorrow | 2026-12-29, the day in the Quest window |
| What a bot or a cheat could do | 2026-12-28 |
| Speed, on an old computer | 2026-12-28, skill row scans only |
