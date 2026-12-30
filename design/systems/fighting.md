# Fighting

What a hero does. For monsters see `monsters.md`; for each class's skills, `../classes/README.md`.

## Keys

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| Main strike | Helps | Dash or pull | Ultimate | One more | One more |

T is free. Every skill has a cooldown; there is no stamina.

## A blow, step by step

| | Step | Weapons, most skills | Spells |
|---:|---|---|---|
| 1 | Strength | Between least and most attack, times the skill's percent | Magic attack, times the skill's percent |
| 2 | Critical | 1.5 times | 2 times |
| 3 | Lucky Time | 5% chance to double | |
| 4 | Defense | x 100 / (100 + defense) | x 100 / (100 + magic defense) |
| 5 | Block | Half | |
| 6 | Blessing | Less its percent | Less its percent |
| 7 | Against a hero | Less a quarter; poison and bleeding too | Less half |

Everyone near sees a critical strike on whom it hit, as in the original: a flash, "Critical Strike" in red and a large white number. It has no sound of its own.

| Number | Colour |
| --- | --- |
| A blow on another | White, whoever struck |
| A blow on you | Red |
| Poison, on anyone | Green, ToxicFog's veins drifting slowly through the digits; a dark rim, or a crimson one when it is on you. It stands on the body and not over the head, a little smaller than a blow, without a jump; each bite takes the place of the one before |
| Life given | Light green |
| What a shield took | Blue |

The blows of others on monsters show no number, unless critical: a full camp would hide your own.

| Defense | 0 | 25 | 50 | 100 | 200 | 300 |
|---|---:|---:|---:|---:|---:|---:|
| Comes through | 100% | 80% | 67% | 50% | 33% | 25% |

*Example:* a blow of 200 on 50 defense: 133. On a hero with 10% blessing: 133 x 0.9 x 0.75 = 90.

## Limits

| Rule | Number |
|---|---|
| Plain blow | One a second |
| Jump | Up to 16 cells, 0.7-1.6 seconds by its length. Higher where a wall or house stands in the way, in the same time |
| Dodge | At most 60%. Only plain blows miss: skills, spells, marked blows and guards always hit. Boots give up to 15% |
| Holds | After one, no skill holds that hero for 3 seconds |
| Burst from one hero | A quarter of a full life at once, an eighth more each second. What goes beyond counts a third. Each attacker has its own quarter |
| Potion | Heals over 5 seconds, one every 20. In a fight with a hero at most 30% of a life |
| Heal or shield from a skill, in a fight with a hero | On oneself a third, on a friend half. BloodDebt whole |
| Death | Rise after 23 seconds, 5 seconds unhurt. It costs nothing, but by another hero (`pk.md`) |

## How long a duel lasts

Who stands still before an equal (shop gear, points spent well, no ultimates) falls after:

| Against | Seconds |
|---|---:|
| Trojan, assassin, monk, pirate | 6-10 |
| Archer from 8 paces, ninja, fire taoist | 9-14 |
| Warrior | 12-15 |
| Water taoist | 21-29 |

By scripts, before the rework of 2026-12-30.

## Want

- **A skill is a decision, not a number.** It asks something of the player (when, where, on whom, after what), and the enemy has an answer.
- **Skills speak to each other.** Good play is more than pressing what is ready.
- **One question to each class,** found by playing. If it needs explaining, the design is wrong.
- **Alone too.** What a class does for friends is also worth its key alone in a camp.
- **A dash on E** for all, from level 40 at the latest.
- **Two skills on one key** are a choice before the fight. No design may need both in one.
- **Time to answer.** Who stands still lives 8 to 12 seconds, who moves well twice that. Only an ultimate takes much more than a quarter of a life.
- **It looks and sounds as good as it plays.** The known skills keep names, pictures and feeling.

## Weak

- Share of duels won by scripts at levels 40, 70 and 120, before the last changes. A script does not keep its distance as a person would.

| Assassin | Warrior | Pirate | Trojan | Monk | Ninja | Archer | Fire | Water |
|---|---|---|---|---|---|---|---|---|
| 67-73% | 47-52% | 36-59% | 34-55% | 33-52% | 33-44% | 81, 50, 39% | 22, 55, 62% | 36, 42, 75% |
