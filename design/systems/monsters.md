# Monsters

What they leave is in `loot.md`, what they pay in `hero.md`, how they stand in the world in `camps.md`.

A camp should feel like a fight with a player: you read it, you move, you choose when to use your skills.

## Who is who

| | Does | Life, times a plain one's | Alone |
|---|---|---:|---|
| Plain | Presses and surrounds | 1 | Easy |
| Messenger | Stands back. Every 3 seconds a circle of 2 cells under you, shown 900 ms; each bolt sends one more monster | 1.45 | Reach it first |
| Aide | Leads, with one marked blow every 6-7 seconds. Six fallen aides bring their king | 3.1 | Let it miss, then strike |
| Elite | Two marked blows in turn | 3.6 | |
| King, boss | Marks about every 4 seconds; below half its life in pairs | 8-20 | Half a minute to a minute and a half |

## How strong they are

One curve for all levels (`plain` in `crates/data/src/tower.rs`), which `data/monsters.toml` follows. **Change what heroes gain, and this must follow.** A plain one falls to plain blows in 3.5 seconds at level 1, and in 5.6 from level 40 on.

| Kind | Level | Life | Attack | Aide's life | Aide's attack | King's life | King's attack |
|---|---:|---:|---:|---:|---:|---:|---:|
| Pheasants | 1 | 222 | 13-14 |  |  | 3,810 | 27-28 |
| Turtledoves | 7 | 258 | 13-15 |  |  | 3,390 | 19-22 |
| Robins | 12 | 290 | 14-15 |  |  | 4,410 | 22-25 |
| Apparitions | 17 | 330 | 14-16 |  |  | 6,030 | 22-23 |
| Poltergeists | 22 | 360 | 15-16 | 1,130 | 16-18 | 6,370 | 29-32 |
| Winged snakes | 27 | 410 | 15-17 | 1,260 | 17-18 | 6,210 | 30-33 |
| Bandits | 32 | 450 | 16-17 | 1,410 | 23-24 | 6,880 | 30-32 |
| Ratlings | 37 | 500 | 16-18 | 1,560 | 20-22 | 6,520 | 33-36 |
| Fire spirits | 42 | 550 | 17-18 | 1,700 | 21-23 | 6,520 | 35-38 |
| Macaques | 47 | 580 | 18-20 | 1,800 | 20-22 | 6,800 | 32-36 |
| Giant apes | 52 | 610 | 20-22 | 1,900 | 22-24 | 7,300 | 35-39 |
| Thunder apes | 57 | 650 | 21-23 | 2,010 | 23-26 | 7,480 | 38-42 |
| Snakemen | 62 | 690 | 23-25 | 2,120 | 25-28 | 8,110 | 41-45 |
| Sand monsters | 67 | 720 | 25-27 | 2,240 | 27-30 | 8,150 | 45-49 |
| Hill monsters | 72 | 760 | 27-30 | 2,360 | 30-33 | 8,620 | 49-54 |
| Rock monsters | 77 | 800 | 29-32 | 2,490 | 32-35 | 8,610 | 52-57 |
| Blade ghosts | 82 | 850 | 31-35 | 2,620 | 35-38 | 9,260 | 57-63 |
| Birdmen | 87 | 890 | 34-38 | 2,760 | 37-41 | 9,370 | 61-68 |
| Hawk kings | 92 | 940 | 37-41 | 2,900 | 40-44 | 10,240 | 66-73 |
| Robbers | 97 | 980 | 40-44 | 3,050 | 44-48 | 10,330 | 71-79 |
| Tomb bats | 102 | 1,030 | 43-47 | 3,200 | 47-52 | 26,500 | 72-79 |

The king is the kind's own, up to three levels higher. Besides these there are bosses that stand in the world.

**A bigger one for a team:** a king or boss gets 60% more life with each teammate of the one who struck first, and pays as much more. When all have left it is as big as before.

## How they behave

| | |
|---|---|
| Swing | Every 1.5 seconds; it lands 280 ms after it starts, so only dodge helps |
| Step | One cell each half second |
| See | 15-22 cells ahead, less to the sides; a fight or a jump is heard farther |
| Give up | 20 cells from home |

## Marked blows

Shown on the ground first, then they strike what stands there. The monster stands still until then: kill, stun or throw it, and the blow is called off.

| | Costs who stands in it |
|---|---|
| An aide's or elite's | A fifth of a life with no points on life, a tenth with many |
| A king's or boss's | A tenth to a quarter; up to half of an archer's with no points on life |

**One trick to a kind.** The elite has the aide's first.

| Kind | Aide | Elite's second | King or boss |
|---|---|---|---|
| Birds | | | A line of 12 paces that throws; a circle |
| Ghosts | A cold ring that slows | A fan | The ring; a circle |
| Winged snakes, snakemen | A line of 9-10 paces that poisons | A pool that burns 3 times | Poison that lies 3 seconds; a line |
| Bandits, robbers | A net in a line of 12 paces, holds 2 seconds | A fan that throws | The same two |
| Ratlings | A burning line of 8 paces | A burning circle of 2 paces | The same two |
| Fire spirits | A burning fan of 5 paces | A burning ring, 2 to 6 paces | The same two |
| Elves | | | A burning ring; a small burning circle |
| Macaques, apes | A wide fan that throws | A circle | A leap on where you stood; the fan |
| Sand monsters | A ring that pulls you in | A wide fan, just after | The same two |
| Hill monsters | A ring: stand close or far | A circle | The same two |
| Rock monsters | A ring that breaks twice | A circle | The same two |
| Blade ghosts | A long line | A short fan | The same two |
| Birdmen, hawks | A gust that pushes you far | A line | The same two |
| Bats | A circle that strikes 3 times | A ring that slows | The same two |

Fire on the ground strikes three or four times, a second apart.

## Rules for a good marked blow

- What is drawn is what strikes.
- It gives time: about 900 ms, never less than 600.
- It stays where it was put.
- It costs about a quarter of a life. Three mistakes are a lesson, not one.
- Everybody can walk out of it, without a skill. Fly is no shelter.
- The body shows it too: raised arms, a step back.

## Keep it fair

- One hard hold (stun, net, throw) at a time, then 3 seconds of none.
- At most two marks on one hero.
- Nothing strikes from outside the screen.
- Every class can win at its level. Difficulty comes from tricks that meet, not from more life.

## How a mark looks

Darkened ground with a rim like embers. A wave runs out from its source and reaches the rim when the blow strikes; then the ground flares or lightning falls. The rim shows weakly over what stands on it. It is a sign on the ground, clear on sand, grass and stone, never a glowing game board.

## The test

- A hero of the camp's level who only holds the attack key **dies**, from level 17 on.
- The same hero who dodges and uses skills wins with a third of its life or more, without potions.

## Weak

- The marks were tuned before the rework of 2026-12-30. Only plain hunts were played since, by scripts.
- The four that burn the ground (both elves, the Rat King, the Eidolon King) were the hardest: scripts won 41 of 64.
