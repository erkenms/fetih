# Fighting

This page is about your hero. For monsters, see `monsters.md`. For the skills of each class, see `../classes/README.md`.

## Keys

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| Main attack | Help | Dash or pull | Ultimate | One more | One more |

T has no skill. Every skill has a cooldown. There is no stamina.

## How damage is calculated, step by step

| | Step | Weapons, most skills | Spells |
|---:|---|---|---|
| 1 | Strength | A number between your least and most attack, times the percent of the skill | Magic attack, times the percent of the skill |
| 2 | Critical | 1.5 times | 2 times |
| 3 | Lucky Time | 5% chance to double | |
| 4 | Defense | x 100 / (100 + defense) | x 100 / (100 + magic defense) |
| 5 | Block | Half | |
| 6 | Blessing | Minus its percent | Minus its percent |

When a blow is critical, all players near see it on the target, as in the original: a flash, "Critical Strike" in red and a big white number. It has no sound of its own.

| Number | Colour |
| --- | --- |
| A blow on another player or a monster | White for every attacker |
| A blow on you | Red |
| Poison, on anyone | Green, with the moving lines of ToxicFog in it. The edge is dark, or red when it is on you. It shows at the middle of the body, each time in a slightly different place. It is smaller than a blow, it does not jump, and it goes away before the next one |
| Healing | Light green |
| Damage that a shield took | Blue |

You do not see the numbers of other players on monsters, unless the blow is critical. In a full camp, they would hide your own numbers.

| Defense | 0 | 25 | 50 | 100 | 200 | 300 |
|---|---:|---:|---:|---:|---:|---:|
| Damage that you take | 100% | 80% | 67% | 50% | 33% | 25% |

*Example:* a blow of 200 against 50 defense does 133 damage. If the target also has 10% blessing: 133 x 0.9 = 120.

## Limits

| Rule | Number |
|---|---|
| Normal attack | One each second |
| Jump | Up to 16 cells, in 0.7-1.6 seconds. A longer jump takes more time. You jump higher over a wall or a house, in the same time |
| Dodge | At most 60%, against monsters and players. You can only dodge normal attacks. Skills, spells, marked blows and guards always hit. Boots give up to 15% |
| Potion | Heals during 5 seconds. You can use one every 20 seconds |
| Player against player | The same as against monsters. Damage, stuns, healing and potions are not weaker |
| Death | You stand up again after 23 seconds, and nothing can hurt you for 5 seconds. You lose nothing, unless another player killed you (`pk.md`) |

## How long a duel lasts

If you stand still in front of an equal player (shop gear, good skill points, no ultimates), you die after:

| Against | Seconds |
|---|---:|
| Trojan, assassin, monk, pirate | 6-10 |
| Archer from 8 paces, ninja, fire taoist | 9-14 |
| Warrior | 12-15 |
| Water taoist | 21-29 |

These numbers are old. Scripts measured them before the changes of 2026-12-30, when damage between players was still lower. Duels are shorter now.

## Want

- **A skill is a decision, not a number.** You must think about when, where, on which enemy and after which skill you use it. And the enemy can do something against it.
- **Skills work together.** To play well, you must do more than press each skill when it is ready.
- **Each class has one main question,** and you find it by playing. If we must explain it, the design is wrong.
- **Also good alone.** A skill that helps friends must also be useful when you are alone in a camp.
- **Every class has a dash on E**, at level 40 or earlier.
- **Two skills on one key** are a choice before the fight. No plan may need both in one fight.
- **Time to answer** comes from numbers that everybody can see: HP, defense and cooldowns. There is no hidden limit for damage.
- **It looks and sounds as good as it plays.** The known skills keep their names, pictures and feeling.

## Weak

- The table shows how many duels the scripts won at levels 40, 70 and 120, before the last changes. A script does not keep its distance as well as a person.

| Assassin | Warrior | Pirate | Trojan | Monk | Ninja | Archer | Fire | Water |
|---|---|---|---|---|---|---|---|---|
| 67-73% | 47-52% | 36-59% | 34-55% | 33-52% | 33-44% | 81, 50, 39% | 22, 55, 62% | 36, 42, 75% |
