# A hero: levels, points, ranks

What each class has at each level is in `../classes/README.md`. Why the numbers are so is in `growth.md`.

## Levels

The captain gives a hero a jar for the souls of one kind of monster. Full jars give nearly all the experience, blows a little.

### The jar

| | |
|---|---|
| Who gives it | A captain at the gate of each of the five cities |
| A new hero | Has one for pheasants already |
| Jars a day | 3 for an account, added at midnight in Istanbul; up to 9 wait. A new account has 9 |
| Its monster | One of the two kinds nearest below the hero's level, in turn. Their elites, aides, messengers and king count too |
| It holds | 30 souls at level 1, evenly up to 100 from level 40 |
| Whose jar a soul goes into | Those who struck the monster, and their living teammates nearby |
| Full | Back to any captain, for experience by the **hero's** level and 40 x (50 + level) silver |

A strong friend fills a jar sooner, but there are no more jars for it: nobody is carried past a day.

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

> In jars: **0.55 + 0.15 x (L - 1) / 39** below 40, then 0.1 more each level up to 3, from level 63.

| Level | E at that level | Kills alone | Experience to the next | A jar gives | Jars | Silver of a jar | Tree points |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100 | 100 | 10,000 | 18,181 | 0.55 | 2,040 | 12 |
| 5 | 140 | 172 | 24,080 | 42,590 | 0.57 | 2,200 | 15 |
| 10 | 190 | 339 | 64,410 | 110,175 | 0.58 | 2,400 | 18 |
| 15 | 240 | 669 | 160,560 | 265,895 | 0.60 | 2,600 | 24 |
| 20 | 290 | 1,321 | 383,090 | 614,835 | 0.62 | 2,800 | 28 |
| 30 | 390 | 5,140 | 2,004,600 | 3,030,209 | 0.66 | 3,200 | 34 |
| 40 | 490 | 20,000 | 9,800,000 | 14,000,000 | 0.70 | 3,600 | 44 |
| 50 | 590 | 20,000 | 11,800,000 | 6,941,176 | 1.70 | 4,000 | 51 |
| 70 | 790 | 20,000 | 15,800,000 | 5,266,666 | 3.00 | 4,800 | 67 |
| 100 | 1,090 | 20,000 | 21,800,000 | 7,266,666 | 3.00 | 6,000 | 90 |
| 120 | 1,290 | 20,000 | 22,400,000 | 7,466,666 | 3.00 | 6,800 | 106 |

| Day, all jars filled | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 28 | 58 | 97 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Level | 15 | 19 | 24 | 28 | 32 | 36 | 40 | 70 | 100 | 140 |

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
