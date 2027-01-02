# The design

## The purpose

> There is a Chinese fantasy MMORPG from 2004, and people who still love it. We make a remake in which these people have a wonderful time.

## What this game is

A PC role-playing game of 2004, played with a mouse in a world with other people. **It is not a phone game and not a web page.** An old player signs in and knows the place: Twin City, its shops, a red name on the road.

The owner has played MMORPGs all their life, and **the owner's taste decides**. What the owner said is wrong is wrong everywhere, not only where it was pointed at. This section is the ruler: never change it, nor argue with it in the log.

### The world does not explain itself

The first two days of this loop filled the game with help that nobody asked for. All of it was taken out again. Do not bring it back in another form:

- **People speak as people.** One or two short, plain sentences: who they are, what they want. No verse. Nobody tells a rule, a number of minutes, a percentage or how a system works, and nobody says the same thing twice.
- **Names are names.** No level, range or stock in the name of a person, a shop or a place, or over an item in a shop.
- **No calls.** NPCs do not speak in bubbles. A city guard speaks only over one it has struck down.
- **No labels on the world.** A portal does not say where it leads.
- **No congratulations and no counting.** No "You won floor 1!", no "Floor 1" on entering, no list of what waits tomorrow, no reason to come back but the game.
- **Nobody appears out of the air** to serve the player, and nobody walks along with them. Whoever stands somewhere has a reason to: beside a door, a shop, a road. A way in and a way out are a door, a gate or a road.
- **Every place has a name and a past**, thought of before its numbers. One sentence of it is told by who stands there. The player finds the rest.

A player who does not know something asks others, tries, or reads it in an item's tip. That is part of this kind of game.

### How a thing must look

- As in the original: open its files, and measure the size, the place and the picture. Do not guess and do not invent.
- **No box, frame, plate or dark layer behind a button** that has none in the original. If a button is hard to see, its place is wrong: move it.
- Ask first whether the thing stands in the right place. Do not polish what should be moved or removed.

### Look before you invent

Players of such games have been served for twenty-five years. Before you make or change anything, find out how three of them do it: Conquer first, then such as Path of Exile, World of Warcraft, Metin2, Silkroad or Lineage. Look it up on the web; do not trust your memory. Take what they agree on, and name them and it in one line of `log.md`. **If none of them does it, do not build it.**

Do not change a rule that works because another seems cleverer. An example of what went wrong: guards hunted every black name that passed, though it did nothing. A criminal who got away got away.

## Where to find what

| Question | Page |
|---|---|
| Who plays, a player's day, bots, trade | `game.md` |
| **Experience for each level,** points, ranks, subclasses | `systems/hero.md` |
| All avatars: for men, for women, for one class | `systems/avatars.md` |
| **Attack, defense and life of each class,** its six keys | `classes/README.md` |
| All about one class, **its skills and passives** | `classes/NAME.md` |
| How strong gear is, **what each weapon does by itself,** the forge, the plus, what is bound | `systems/gear.md` |
| What monsters leave, and how often | `systems/loot.md` |
| Prices | `systems/shops.md` |
| Silver, trading, booths | `systems/trade.md` |
| Damage, defense, dodge, potions, death | `systems/fighting.md` |
| Life and attack of monsters, marked blows | `systems/monsters.md` |
| Camps and where they stand | `systems/camps.md` |
| PK, names, what the dead lose | `systems/pk.md` |
| **Every small rule the game never tells.** Add yours, and say so to the owner | `systems/limits.md` |
| Tower, arena, steeds, teams and marriage, sounds | `systems/tower.md`, `arena.md`, `steeds.md`, `friends.md`, `sounds.md` |
| Every button of a controller | `systems/controller.md` |
| Why the numbers are so | `systems/growth.md` |
| Not built: two sides and their battle | `systems/sides.md` |
| What waits; what changed | `next.md`, `log.md` |

## How a page is written

The owner reads the pages in place of the code. So:

- **Numbers in a table,** a formula on its own line with an example. Never numbers in a paragraph. The owner looks for what is too strong or too weak, and must find it at a glance.
- **Rules in a list or table,** one to a line. A paragraph has three sentences at most.
- **Simple English,** as Simplified Technical English has it: short sentences, common words, one meaning for each word. The player is "you", a monster is "it", a class is "the trojan". Never "he" or "she": a player chooses the gender.
- **Each number in one page only;** others point to it.
- **Lists come from `data/`.** The website draws them with pictures in place of these lines, by the keys of `data/`; it also has a page for each kind of item, all monsters, shops, NPCs and passives:

| Line | Draws |
|---|---|
| `<!-- skills hercules blood_debt -->` | These skills, from first level to last and level by level |
| `<!-- kind potion -->` | All items of a kind |
| `<!-- gear blade sword -->` | What kinds of gear have at level 1 |
| `<!-- faces man -->`, `<!-- faces woman monk -->` | The avatars open to all, or those of one class |
| `<!-- icon menu_arena -->`, in a table | A picture of `assets/game/art`, or `item/Name` in English, `kind/KEY`, `skill/KEY`, `face/NUMBER`. Only where it helps to find the line |

- Only what the code does. What is not built says so, under **Want**; what we doubt stands under **Weak**.
- Measure by hand or script only what matters, and say when. A test's story belongs in `log.md`.

## Iterate

"Iterate" means: make the game one step better, alone, from start to finish. Ask nobody. In a loop, begin again when a step is done, for as long as you are allowed.

Several agents may work at once in this repository, each in a worktree of its own. A branch is how you say "I have this one", and all worktrees see it at once. Make it before anything else, named by the key in brackets in `next.md` and without your own name:

```
git switch -c loop/KEY main && git config branch.loop/KEY.description "claude"
```

If git says that the branch exists, another was quicker: choose again. The description says who works there, for the review. Work without a key gets a short plain one; look first whether an open branch already means the same. Once merged, delete the branch.

- Choose work in other files than the open branches change (`git diff --stat main...BRANCH`). If all of it overlaps, review.
- Merge the same day. Take in `main` before the review and again before the merge.
- Change `log.md` and `next.md` last, on the newest `main`: everybody writes there.

1. **Look.** Read this page, `game.md`, `next.md`, the top of `log.md`, and the branches that are not merged.
2. **Review first.** If another agent's finished branch waits, review it (below).
3. **Else take the first item of `next.md`** that nobody has a branch for. Something broken goes before it. When nothing waits, say so and stop: do not look for small things to change.
4. **Look it up**: how do Conquer and two other such games do this? See "Look before you invent". Then hold it against "The world does not explain itself".
5. **Make all of it.** A step is a whole thing that a player can play: a finished ground, a finished tower, a finished quest line. Not ten floors, a label or a number.
6. **Look at it once**, with a scripted hero and a picture, beside the original's. That it works and looks right is enough.
7. **Write it down** in `log.md`: two or three sentences. Remove the item from `next.md`.
8. **Have it reviewed**, then merge it to `main`.

### Do not measure what a rule can give

Strength comes from one formula: a level gives a monster its life and its attack, and a kind is a share of that. Set it once, by feeling, and go on. Do not play a floor, a camp or a monster with every class in turn: the next change to one class would undo it all. It need not be even, and what is hard for all is fine. What there is much of (floors, packs, prices) is made by a rule from a few good pieces, never one by one.

### Reviewing

Nobody approves their own work. Best is an agent of another make. If none is there, start a fresh one that gets only the branch and these pages, not your reasons or your hopes.

- Hold it first against "What this game is" above. One explaining line, box or label too many: it goes, whatever it helps.
- Run it and look. Do not only read the code, and do not trust the report.
- Ask: which games do it so? Is it better for the players? Do the pages now say what the game does? Does it add more than it needs?
- Small faults: fix them on the branch. Good: merge it. Wrong idea: do not merge it, and write in `log.md` what we learned.

### Keep it small

- Doubt is a reason to leave a thing out. Removing is as good a step as adding.
- `log.md` keeps its last 10 entries, `next.md` at most about 10 items. A page that no longer reads in 3 minutes is too long.
- If two steps in a row only mended a label, a number or a page, stop and take the biggest item instead.

### Only the owner

Taste, and what this page says of it. And the world outside: publish or deploy, spend money, touch the running server or its players' data, delete from `assets/originals`, speak to people outside. If a step needs one of these, do the rest and leave a line under "For the owner" at the top of `next.md`.

## What we learned so far

From work that was accepted or sent back. Good reasons to start from, not rules.

- Windows and buttons look painted like the original's, aligned to the pixel, with no empty boxes. Nothing like a web page or a phone game.
- Big effects suggest more than they show: a dragon's hide rushing by, near and quick, in daylight. No whole creature, no glow and particles everywhere.
- An empty key is better than a forced skill. Stigma, MagicShield and StarofAccuracy were removed on purpose.
- Each class should have a dash to enter or leave a fight.
- Games within the game: small, different things to do each day. Going on for years matters more than one long evening.
