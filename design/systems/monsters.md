# Monsters

For what monsters drop, see `loot.md`. For the experience that they give, see `hero.md`. For where they stand, see `camps.md`.

A camp should feel like a fight against a player. You watch it, you move, and you choose when to use your skills.

## Kinds of monsters

| | What it does | HP, compared with a normal one | If you are alone |
|---|---|---:|---|
| Normal | Comes to you and stands around you | 1 | Easy |
| Messenger | Stays at the back. Every 3 seconds, it marks a circle of 2 cells under you and strikes after 900 ms. Each lightning sends one more monster to you | 1.45 | Kill it first |
| Aide | Leads the group and uses one marked blow every 6-7 seconds. When six aides die, their king comes | 3.1 | Wait until its blow misses, and then attack |
| Elite | Uses two marked blows, one after the other | 3.6 | |
| King, boss | Uses a marked blow about every 4 seconds. Below half of its HP, it uses two together | 8-20 | 30 to 90 seconds |

## How strong they are

All levels use one curve (`plain` in `crates/data/src/tower.rs`), and `data/monsters.toml` follows it. **If you change how heroes grow, you must change this too.** With normal attacks only, a normal monster dies in 3.5 seconds at level 1, and in 5.6 seconds from level 40 on.

| Kind | Level | HP | Attack | HP of the aide | Attack of the aide | HP of the king | Attack of the king |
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

Each kind has its own king, up to three levels higher. There are also bosses that always stand in the world.

## Life bars

| | Its bar |
|---|---|
| Normal, messenger | A small bar with a dark edge |
| Aide, elite: twice the HP of a normal one, or more | Longer, with a thin brass edge |
| King, boss below 10,000 HP | A plain brass edge, its name in the bar, its HP over it in a shade between two small claws |
| From 10,000 HP | The same, longer and with a thicker edge |
| From 20,000 HP | Beast heads bite the ends. No bar is richer than this |

Only the bars of kings and bosses are the moving liquid of the life orb; the others are clear and still. Every monster always shows its name and bar. They always stay right over its head, also where they lie on those of others. What matters to you lies over the rest: the one under your mouse, then your own, the one you struck last, those who struck you in the last 5 seconds, your team, other players, bosses, and aides and elites. Their size is the same at every zoom. The numbers of blows pass over them all.

## How they behave

| | |
|---|---|
| Attack | Every 1.5 seconds. The blow lands after 0.28 seconds: only dodge helps |
| Walk | One cell every 0.5 seconds. After a step, it waits 0.2 seconds before it attacks |
| With nobody near | One step every 2.5-7 seconds, at most 5 cells from home |
| Sees in front (90° to each side) | All of its sight: 15-22 cells for most |
| Sees at its sides (90-120°) | 80% of its sight |
| Sees behind | 55% of its sight |
| Notices you behind it | It turns after 0.2-0.45 seconds, and then it watches you |
| You fought it in the last 10 seconds | It attacks at once and sees you all around |
| Whom it attacks | The nearest hero that it sees. Invisible heroes are safe |
| Stops following | 20 cells from home, or from the edge of its camp. Without a camp, also when you are 36 cells away |
| A messenger calls | The nearest free monster within 12 cells, with each lightning |
| A king comes | 2.5 seconds after the sixth aide died. It leaves after 5 minutes without a fight |

Each monster has a temper. Its sight, range and temper are on its card in the list of all monsters.

| Temper | Watches you first | Then attacks within | Hears a fight or a jump |
|---|---:|---:|---|
| Fierce | 0.3-0.6 s | 100% of what it sees | 4 cells past its sight |
| Steady | 0.5-0.9 s | 85% | 2 cells past its sight |
| Wary | 0.8-1.4 s | 50% | Only within its sight |
| Meek | It never starts a fight | Only the hero who hit it | |

If you are farther away than this share, it only watches you.

## Marked blows

A monster first shows a mark on the ground. Then it strikes everything on the mark.

| | |
|---|---|
| Until the strike | It stands still. Kill, stun or throw it, and the strike does not come |
| After the strike | It rests for 0.6 seconds |
| Below half of its HP | The blows come in pairs |
| Marks on one hero | At most 2 |
| A boss puts a circle | Up to 10 cells away |

| | If you stay on the mark, you lose |
|---|---|
| From an aide or an elite | A fifth of your HP if you have no points in HP, or a tenth if you have many |
| From a king or a boss | A tenth to a quarter of your HP. An archer without points in HP loses up to half |

**Each kind has one trick.** The first blow of the elite is the same as the blow of the aide.

| Kind | Aide | Second blow of the elite | King or boss |
|---|---|---|---|
| Birds | | | A line of 12 paces that throws you; a circle |
| Ghosts | A cold ring that slows you | A fan | The ring; a circle |
| Winged snakes, snakemen | A line of 9-10 paces that poisons you | A pool that burns 3 times | Poison that stays for 3 seconds; a line |
| Bandits, robbers | A net in a line of 12 paces that holds you for 2 seconds | A fan that throws you | The same two |
| Ratlings | A burning line of 8 paces | A burning circle of 2 paces | The same two |
| Fire spirits | A burning fan of 5 paces | A burning ring, 2 to 6 paces | The same two |
| Elves | | | A burning ring; a small burning circle |
| Macaques, apes | A wide fan that throws you | A circle | A leap to the place where you stood; the fan |
| Sand monsters | A ring that pulls you in | A wide fan, just after it | The same two |
| Hill monsters | A ring: stand very close or far away | A circle | The same two |
| Rock monsters | A ring that strikes twice | A circle | The same two |
| Blade ghosts | A long line | A short fan | The same two |
| Birdmen, hawks | A wind that pushes you far | A line | The same two |
| Bats | A circle that strikes 3 times | A ring that slows you | The same two |

Fire on the ground strikes three or four times, once each second.

## Rules for a good marked blow

- The mark on the ground is exactly the place that the blow hits.
- You have time to leave: about 900 ms, and never less than 600.
- The mark does not move.
- It takes about a quarter of your HP. You can make one mistake. Three mistakes are too many.
- Every hero can walk out of it, without a skill. Fly does not protect you.
- The body of the monster shows it too: it raises its arms or steps back.

## Keep it fair

- There are at most two marks on one hero at the same time.
- No blow comes from outside the screen.
- Every class can win at its level. Fights become difficult because tricks come together, not because monsters have more HP.

## How a mark looks

The ground becomes dark, and its edge burns. A wave runs from the source and reaches the edge when the blow strikes. Then the ground burns or lightning falls. You can also see the edge a little over the bodies that stand on it. It is a sign on the ground that you can see well on sand, grass and stone. It must never look like a glowing game board.

## The test

- A hero with the same level as the camp who only holds the attack key **dies**, from level 17 on.
- The same hero, if the player dodges and uses skills, wins with a third of the HP or more, without potions.

## Weak

- We set the marks before the changes of 2026-12-30. After that, only scripts hunted, and only in a simple way.
- The four bosses that burn the ground (both elves, the Rat King and the Eidolon King) were the most difficult: scripts won 41 of 64 fights.
