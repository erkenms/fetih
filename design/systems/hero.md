# A hero: levels, points, ranks

What each class has at each level is in `../classes/README.md`. Why the numbers are so is in `growth.md`.

## Levels

Once a day the captain gives a jar for the souls of one kind of monster. It gives nearly all the experience, blows a little.

### The first errands

A new hero stands at the south gate of Twin City, before the Captain. Each keeper sends it to the next; none can be skipped, and the captain has no daily jar before the last.

| Who | Wants | Levels it gives | Shows the hero |
|---|---|---:|---|
| Captain | 30 pheasants | 3.5 | Where to hunt, and the jar |
| Blacksmith | To be greeted | 0.5 | Where weapons are |
| Pharmacist | 40 turtledoves | 3 | Potions |
| Warehouseman | 45 robins | 2.5 | The bank |
| The class's master | To be greeted | 0.5 | The door to the ranks |

The chat and the Quest window say who waits, and the window leads there.

### The day's jar

| | |
|---|---|
| Who gives it | A captain at the gate of each of the five cities; any of them takes it back |
| How often | Once a day for an account, from midnight in Istanbul. A day missed is gone; a jar taken may be filled later |
| Its monster | One of the two kinds nearest below the hero's level, a day each. Their elites, aides, messengers and king count too |
| It holds | 90 souls at level 1, evenly up to 300 from level 40 |
| It gives | Three quarters soul by soul, the rest and (50 + level) x souls x 2 / 5 silver from the captain |
| Whose jar a soul goes into | Those who struck the monster, and their living teammates nearby |

Experience is by the **hero's** level. A strong friend fills a jar sooner, but there is no second one that day.

### A blow

> A blow gives **E x (part of its life it took) / (1 + (D / 5)^2)**. E = 90 + 10 x the monster's level, D = how many levels it is above or below the hero.

A monster of the hero's own level at 40 gives 490 in all; one five levels off gives half.

| D | 0 | 3 | 5 | 10 | 20 | 120 |
|---|---:|---:|---:|---:|---:|---:|
| Part of E | 100% | 74% | 50% | 20% | 6% | 0.2% |

- Who struck gets it, at once. The last blow is worth no more than another, and a team shares none of it.
- Heroes above 103, the highest ground, count as 103.
- E is more for some: messenger 1.3 times, aide 3.2, elite 3.7, king or boss 11-24.

### What a level takes

> In kills: **100 x 200^((L - 1) / 39)**, and 20,000 from level 40. Times E of level L that is its experience.

> The day's jar gives **5 - 1.5 x (L - 1) / 39** levels below 40, then an eighth less each level, and 1 from level 60.

| Level | E at that level | Kills alone | Experience to the next | Levels a day's jar gives | Souls | Its silver | Tree points |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100 | 100 | 10,000 | 5.00 | 90 | 1,836 | 12 |
| 5 | 140 | 172 | 24,080 | 4.85 | 111 | 2,442 | 15 |
| 10 | 190 | 339 | 64,410 | 4.65 | 138 | 3,312 | 18 |
| 15 | 240 | 669 | 160,560 | 4.46 | 165 | 4,290 | 24 |
| 20 | 290 | 1,321 | 383,090 | 4.27 | 192 | 5,376 | 28 |
| 30 | 390 | 5,140 | 2,004,600 | 3.88 | 246 | 7,872 | 34 |
| 40 | 490 | 20,000 | 9,800,000 | 3.50 | 300 | 10,800 | 44 |
| 50 | 590 | 20,000 | 11,800,000 | 2.25 | 300 | 12,000 | 51 |
| 70 | 790 | 20,000 | 15,800,000 | 1.00 | 300 | 14,400 | 67 |
| 100 | 1,090 | 20,000 | 21,800,000 | 1.00 | 300 | 18,000 | 90 |
| 120 | 1,290 | 20,000 | 22,400,000 | 1.00 | 300 | 20,400 | 106 |

Level at the end of each day, all of them played; the first with the errands and a jar:

| Day | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 20 | 40 | 96 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Level | 16 | 20 | 24 | 28 | 32 | 36 | 40 | 63 | 83 | 140 |

Kills alone, at 30 a minute from level 40: three hours are a quarter of a level, a bot's whole day about two.

## The body

The same for every class. Gear, tree and subclasses come on top: first the flat numbers, then the percents.

| | At level 1 | Each level | At level 140 |
|---|---|---|---|
| Life | 600 | +5 | 1,295 |
| Mana | 40 | +5 | 735 |
| Attack | 40-44 | +1 in 4 levels | 74-78 |

A taoist has more mana: 3 times this until level 40, then 5 to 8 times, more with each rank.

## Ranks

A class's master promotes a hero. Each rank gives 3 points.

| Level | He wants |
|---|---|
| 15 | Nothing |
| 40 | Nothing |
| 70 | An emerald |
| 100 | A meteor |
| 110 | A moon box |

## The tree

- **Points:** 12 at level 1, 2 with every three levels, 3 with each rank.
- **Costs:** a point for each level of a skill. The six keys of a class cost 30 to 37 at their last levels.
- **What is left** goes to attack, to life or to both. Big nodes far out trade one for another, such as +25% attack for -30% life.
- **Places:** each class begins at its own place on a ring, with its skills on its own branch. The middle is open to all.
- A hero whose tree costs more than its level gives gets every point back, and a line at login says so.

## The first minute

| It has | It stands |
|---|---|
| Its class's weapon (a ninja two), a ring, clothes, 10 potions, an archer 200 arrows | Among the pheasants before Twin City's south door. They fight back but never begin |

An empty key shows a "+" while there are points. A click on it marks its skills in gold in the tree. The first skill goes onto its key by itself.

## Subclasses

From level 70, one lesson a day gives 500 study points; three wait. Lessons take turns and are learned while hunting, on monsters no more than 10 levels lower. A teammate's kill nearby counts. Who signs out begins the count anew.

| Lesson | What spoils it |
|---|---|
| 3 kills in 5 seconds | Time |
| 15 kills without being hit by a marked blow | One hit: begin anew |
| 15 kills without a healing potion | One sip: begin anew |
| 5 messengers | Nothing |

| Subclass | At its last level, 9 | Study points | Lessons |
|---|---|---:|---:|
| Martial Artist | 15% chance that a blow does 1.5 times | 30,800 | 62 |
| Warlock | 15% chance that a spell does 2 times | 30,800 | 62 |
| Chi Master | Takes 15% off an enemy's chance of these | 60,800 | 122 |
| Sage | Spells go through 15% of magic defense | 40,800 | 82 |
| Apothecary | 72% less poison | 16,300 | 33 |
| Performer | +50 attack, and dances | 40,800 | 82 |
| Wrangler | +240 life, a faster steed | 40,800 | 82 |

All seven take 523 lessons, near a year and a half.

## Want

- A hero at the last level still has something to learn tomorrow.
- A lesson asks for no extra time, only for another way to do what one does anyway.

## Weak

- Between level 15 and 40 lie 5,700 kills with points, but nothing else new.
- One level in three gives only life. It does not feel like a gift.
- Four lessons come back every fourth day. Best next: one that needs a friend, one away from the hunt.
- A subclass changes a number, never how a hero plays.
