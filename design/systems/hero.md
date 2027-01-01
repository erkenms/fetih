# A hero: levels, points, ranks

For the numbers of each class at each level, see `../classes/README.md`. For the reasons behind the numbers, see `growth.md`.

## Levels

Once a day, the captain gives you a jar for the souls of one kind of monster. The jar gives almost all of your experience. Your blows give a little.

### The first tasks

A new hero starts at the south gate of Twin City, in front of the Captain. Each NPC sends you to the next one. You cannot skip one, and you get no daily jar before the last one.

| Who | Your task | Levels | You learn |
|---|---|---:|---|
| <!-- icon menu_quest -->Captain | Kill 30 pheasants | 3.5 | Where to hunt, and how the jar works |
| <!-- icon kind/blade -->Blacksmith | Talk | 0.5 | Where to buy weapons |
| <!-- icon kind/potion -->Pharmacist | Kill 40 turtledoves | 3 | Potions |
| <!-- icon save -->Warehouseman | Kill 45 robins | 2.5 | The warehouse |
| <!-- icon tab_status_on -->The master of your class | Talk | 0.5 | Where to get your next rank |

The chat and the Quest window tell you who waits for you. The window also takes you there.

### The daily jar

| | |
|---|---|
| Who gives it | A captain at the gate of each of the five cities. You can give it back to any of them |
| How often | Once a day for an account, from midnight in Istanbul. If you miss a day, its jar is gone. If you took a jar, you can fill it later |
| Its monster | One of the two kinds nearest below your level. They change each day. Their elites, aides, messengers and king count too |
| It holds | 90 souls at level 1. The number grows evenly to 300 at level 40, and then it stays |
| It gives | Three quarters of the experience soul by soul. The captain gives the rest, and (50 + level) x souls x 2 / 5 silver |
| Who gets the soul | Every player who hit the monster, and their living teammates who are near |

The experience depends on **your** level, not on the level of the monster. With a strong friend you fill the jar faster, but you do not get a second one on that day.

### Experience from blows

> A blow gives **E x (the part of its HP that you took) / (1 + (D / 5)^2)**. E = 90 + 10 x the level of the monster. D = the difference between its level and yours.

At level 40, a monster of your own level gives 490 in total. A monster with 5 levels of difference gives half.

| D | 0 | 3 | 5 | 10 | 20 | 120 |
|---|---:|---:|---:|---:|---:|---:|
| Part of E | 100% | 74% | 50% | 20% | 6% | 0.2% |

- You get the experience for your own blow, at once. The last blow is not worth more than the others. A team does not share this experience.
- The highest hunting ground is level 103. If your level is higher, it counts as 103 here.

| E is higher for | Messenger | Aide | Elite | King, boss |
|---|---:|---:|---:|---:|
| Times | 1.3 | 3.2 | 3.7 | 11-24 |

### How much experience a level needs

> The number of kills is **100 x 200^((L - 1) / 39)**. From level 40 on, it is 20,000. Multiply it by the E of level L to get the experience.

> The daily jar gives **5 - 1.5 x (L - 1) / 39** levels below level 40. After that, each level has an eighth less. From level 60 on, the jar gives 1 level.

| Level | E at that level | Kills without a jar | Experience for the next level | Levels from a daily jar | Souls | Silver from the jar | Tree points |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100 | 100 | 10,000 | 5.00 | 90 | 1,836 | 12 |
| 5 | 140 | 172 | 24,080 | 4.85 | 111 | 2,442 | 17 |
| 10 | 190 | 339 | 64,410 | 4.65 | 138 | 3,312 | 23 |
| 15 | 240 | 669 | 160,560 | 4.46 | 165 | 4,290 | 32 |
| 20 | 290 | 1,321 | 383,090 | 4.27 | 192 | 5,376 | 38 |
| 30 | 390 | 5,140 | 2,004,600 | 3.88 | 246 | 7,872 | 51 |
| 40 | 490 | 20,000 | 9,800,000 | 3.50 | 300 | 10,800 | 66 |
| 50 | 590 | 20,000 | 11,800,000 | 2.25 | 300 | 12,000 | 79 |
| 70 | 790 | 20,000 | 15,800,000 | 1.00 | 300 | 14,400 | 107 |
| 100 | 1,090 | 20,000 | 21,800,000 | 1.00 | 300 | 18,000 | 147 |
| 120 | 1,290 | 20,000 | 22,400,000 | 1.00 | 300 | 20,400 | 175 |

This is your level at the end of each day, if you play every day. The first day has the first tasks and a jar:

| Day | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 20 | 40 | 96 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Level | 16 | 20 | 24 | 28 | 32 | 36 | 40 | 63 | 83 | 140 |

If you only kill monsters, without jars, at 30 in a minute from level 40: three hours give a quarter of a level. A bot that plays for a full day gets about two levels.

## The body

The body is the same for every class. Gear, the tree and subclasses add to it: first the plain numbers, and then the percentages.

| | At level 1 | For each level | At level 140 |
|---|---|---|---|
| Life | 600 | +5 | 1,295 |
| Mana | 40 | +5 | 735 |
| Attack | 40-44 | +1 every 4 levels | 74-78 |

A taoist has more mana: 3 times these numbers until level 40. After that, it is 5 to 8 times, and it grows with each rank.

## Ranks

The master of your class gives you the next rank. Each rank gives 3 points for the tree.

| Level | You must bring |
|---|---|
| 15 | Nothing |
| 40 | Nothing |
| 70 | <!-- icon item/Emerald -->An emerald |
| 100 | <!-- icon item/Meteor -->A meteor |
| 110 | <!-- icon item/MoonBox -->A moon box |

## The tree

| | |
|---|---|
| <!-- icon round_plus -->Points | 12 at level 1. Then one for each level, and two at every fourth level. 3 with each rank. This makes 200 at level 140 |
| Nodes | 694. A plain node gives a little, and a gold node gives more. A red node gives much but also takes something, such as +15% attack and -18% HP |
| <!-- icon tab_tree_on -->Skills | Each level of a skill costs one point. All six keys of a class, at their last levels, cost 30 to 37 points |
| Where you start | Each class starts at its own place on a ring and has its skills on its own branch. The middle is open to all. An outer ring connects the classes |
| Use points | Left click to plan a point, and right click to take a planned point back. **Confirm** keeps your points. Undo removes the planned points, and so does closing the window |
| Start again | Only the WisdomSage in the market can do this, for a Dragon Ball. You get all your points back at once |

- A bonus can have a half. The game adds all bonuses and uses only the full number.
- We raised the points from 120 to 200 and made every bonus three fifths as big. So a full tree is about as strong as before. With a full tree, a hero is 3 to 6 times as strong as without one, if you count damage and HP together. A script that always takes the best node measured this.
- If a tree costs more points than your level gives, you get all points back for free. A line in the chat tells you when you log in.

## The first minute

| You have | You start |
|---|---|
| The weapon of your class (two for a ninja), a ring, clothes and 10 potions. An archer also has 200 arrows | At the south gate of Twin City, in front of the Captain |

While you have points, an empty key shows a "+". Click it to see the skills for this key in gold in the tree. Your first skill goes to its key automatically.

## Subclasses

From level 70 on, each level gives 1,000 study points, 70,000 in total. Give them to any subclass master.

| Subclass | At level 9, the last level | Study points |
|---|---|---:|
| <!-- icon subclass_martial_artist -->Martial Artist | 15% chance that a blow does 1.5 times the damage | 30,800 |
| <!-- icon subclass_warlock -->Warlock | 15% chance that a spell does 2 times the damage | 30,800 |
| <!-- icon subclass_chi_master -->Chi Master | The enemy has 15% less chance for the two above | 60,800 |
| <!-- icon subclass_sage -->Sage | Spells ignore 15% of magic defense | 40,800 |
| <!-- icon subclass_apothecary -->Apothecary | 72% less poison | 16,300 |
| <!-- icon subclass_performer -->Performer | +50 attack, and dances | 40,800 |
| <!-- icon subclass_wrangler -->Wrangler | +240 life, a faster steed | 40,800 |

## Want

- Every level gives you something: at least one point for the tree.
- You think about each choice in the tree, but no choice is a mistake that you cannot correct.

## Weak

- From level 15 to 40, you need 5,700 kills. You get points, but nothing else is new.
- 70,000 study points are enough for one or two subclasses. At the last level, there is no way to get more yet.
- The outer ring has the same kinds of bonus as the other parts. It has more of them, but nothing new.
- A subclass changes a number, but not how you play.
