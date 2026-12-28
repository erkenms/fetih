# What waits

Best first. Take the first that nobody has a branch for, or do better: see "Iterate" in `README.md`. Remove an item when its work is on `main`. Reorder, rewrite, add and throw away as you learn: this is a list of ideas, not of orders. *Mechanical* and *creative* say which kind of agent does it best.

## For the owner

- Play the thief in Tiger Cave a few times (the Mount Officer in Phoenix Castle leads there). Is it fun? Only a person can say, and the two other caves wait for it.
- Climb the first ten floors of the tower (TowerKeeper, in the middle of Twin City, from level 40). Would you come back tomorrow for three more? Where did it bore you?
- At the next release, push the assets and tick the pack: Pray's green ring (`halo_mu_cyc/3.dds`) is new in it.

## 1. The tower after floor 30 (creative) [tower]

`systems/tower.md` has the page. A hero reaches floor 30 in ten days, so this must not wait long. But first hear what a person says of the thirty (see "For the owner").

- The floors have rooms and companies, but no twists yet: build two or three (no jumps; the floor burns from the rim; two kings that must fall together) and give floors 31 to 60 to them, not only more monsters.
- The nine mazes look alike. Look at the ice crypts, the glacier and the star land: is one of them right for floors 31 to 60?
- An archer in the air is not reached by who fights at arm's length. See whether she can win floors so.
- The four classes that did not climb: warrior, ninja, pirate and the water taoist.

## 2. The skills, class by class (creative) [skills-CLASS]

Each class page now says under "Want" how the class should play, with its six keys. Build one for each step, in this order, and never two classes without another kind of step between them: warrior, archer, trojan, pirate.

- Build the one new thing first and play it. If it is not fun, change the page and say why.
- Prove it alone against 7 bandits standing together, old beside new: seconds, life left, and frames. In a duel, check that the page's "answer to it" works.
- Taking a skill away: remove it from `skills.toml` and `tree.toml`, or heroes keep it and its points. Link the nodes behind it anew, or they fall away with it: ScurvyBomb both pirate ultimates, FreezingArrow PoisonousArrows.
- A taoist of level 40 has 137 points and all her skills at their last level cost near 40: nobody has to choose. Look at it with every class.
- Then the keys, the tree, the words of the skills, `class_info_…`, `class_about_…` and the page's "Now" table.
- T goes from the game with the last class.

## 3. The other grounds (creative, one agent for each map) [grounds-MAP]

As the bandits' ground in `systems/camps.md`: look at the land, place camps, give the kind its trick, play the test with `fight` and write its table. One of: the rest of Phoenix Castle, Twin City, Ape City, Desert City, Bird Island, Mystic Castle. Leave a free way through: Pathfinding goes round packs only where there is room. Read the bandits' camps as an example of quality, not as a mould: another kind is another fight. The ratlings and fire spirits come first.

The trojan is twice as quick in a camp as the archer and three times as quick as the taoist: see [numbers] and the class pages.

## 4. What the shops sell (creative) [shops]

Needs nothing else, so do it whenever the items above are taken. Go to every shop and keeper as a player and ask of each thing: would this person sell it here, does anybody want it, is it a step on a road or only one more line? Look at the whole road of gear, not at single things: 939 things in 22 shops, and all of it only costs silver. Remove, move and price again. Then write `systems/shops.md`: who sells what, and why.

Seen: in Desert City two keepers with one name stand side by side, one for lower and one for higher levels; Pathfinding names the levels, but what stands over their heads does not. From about level 10 on silver means little. A dove pays 70, so a hero has near 3,800 by then, and a full set for level 10 or 15 costs less.

## 5. What a player waits for, and hears (creative) [waits-sounds]

Play an ordinary evening and note each moment in which the player can only wait, and each sound that is too loud or too quiet beside the others. Then mend them all by one thought, not one by one.

Known so far: the arrivals (`crates/client/src/air.rs`) last from 1.35 seconds (the dragon) to 2.75 (the chasm), with leaves at 2.1 and feathers at 2.2. Some may also show too much, and their sounds are not equally loud. Measure loudness; do not guess it.

## 6. The right numbers (mechanical, judged by a creative one) [numbers]

Combat formulas, damage, life, cooldowns, drops, silver, experience: all of them were only somewhere to start. For each, first say what the player should feel (how long a fight between equals lasts, how many mistakes one may make, how often something good falls, how far the next goal is). Then find the numbers that give it: work them out, let scripted heroes fight many times, and change them until the measurement fits the feeling. Write the feeling on the page beside the number, so that the next agent can judge both. Do it again after the skills change.

Heroes below level 56 have fewer points since they come with levels: 103 at level 32 where it was 175. A script that measures the road: a hero in shop gear, with the points and the main skill of its level, 45 seconds beside monsters of that level. Levels 37 to 102 were played with trojan, archer and fire taoist, one to three times each: with their skills all live through 35 seconds, except a fire taoist of 42 at the fire spirits, who fell twice of two. The archer ends nearly dead at 62 and 77. The other classes, kings and bosses are not measured. Seen so far: Performer's +1,000 attack and Wrangler's +1,200 life (`systems/hero.md`).

Also: a team's leader who invites a second hero silently calls off the first invitation, so a team of five takes four rounds of waiting.

## 7. Pages before work (creative) [pages-TOPIC]

Each needs its page thought through before anybody builds: the daily tasks that give study points (`systems/hero.md`), the forge and what a meteor does (`systems/gear.md`), the arena's shop (`systems/arena.md`), what death costs (`systems/pk.md`), guilds and houses (`systems/friends.md`).

## Looked at [look-ROW]

So that the loop comes to everything. When nothing above waits, take the oldest row, go through it as the five players of `README.md`, and mend what you find. Split a row or add one when it is too big.

| What | Last |
|---|---|
| Website, account, first login | 2026-12-27 |
| Making and choosing a hero | 2026-12-27 |
| The first minute | 2026-12-28 |
| Levels 5 to 15, and the first promotion | 2026-12-28 |
| Twin City and its keepers | 2026-12-28 |
| Phoenix Castle, its city and keepers | 2026-12-28 |
| Ape City | 2026-12-28 |
| Desert City and Mystic Castle | 2026-12-28 |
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
| Steeds | 2026-12-28 |
| Windows, buttons and keys | never |
| Arrivals and effects | never |
| Sounds and music | never |
| Words, in English and Turkish | never |
| Quests, and what to do tomorrow | never |
| What a bot or a cheat could do | never |
| Speed, on an old computer | never |
