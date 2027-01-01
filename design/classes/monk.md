# Monk

You fight with kicks and palms, and you help your friends.

## Base values

These are the numbers at level 1. For a higher level, multiply by 1 + (level - 1) / 100. To compare all classes at levels 15, 40 and 140, see [README.md](README.md).

| | |
|---|---|
| Weapons | Two sets of prayer beads (the second from level 40), or a scepter |
| Attack | 26 (beads), 27 (scepter) |
| Armor: defense / magic defense | 11 / 6 |
| Hat: defense / magic defense | 7 / 1 |
| Life, mana, own attack | 600, 40, 40-44 (see `../systems/hero.md`) |

Prayer beads reach only the cell next to you.

## What makes it special

- FlyingKick hurts an enemy or protects a friend, with the same key.
- Enemies are your weapon. When you throw an enemy, it hurts the other enemies that it hits. A wall hurts it too.
- A player that you kill cannot stand up again for some time (SoulShackle).

## Skills

<!-- skills radiant_palm serenity flying_kick oblivion crippling_palm whirlwind_kick -->

**Details**

- **FlyingKick**: The kicked enemy flies up to 5 paces.
- **SoulShackle**: After a normal death, a player waits 23 seconds. While SoulShackle lasts, Pray cannot bring the player back. It does not work in the arena.
- **TripleAttack**: You cannot move away before the third strike.

**Passive skills**

<!-- skills soul_shackle triple_attack -->

**When an enemy that you kick or pull hits other enemies**

| | |
|---|---|
| The thrown enemy | Takes 60% of the blow again. A kicked enemy also takes it from a wall |
| The enemies that it hits | Take the same damage and fall down for 1 second |
| Where a kicked enemy flies | To the nearest enemy behind it, within 60 degrees of the kick and 6 paces |
| A flying archer | Is not hit |
| Your next blow on it, within 1.2 seconds | +33% on a monster, +80% on a player |

## Want

**Where do you put your enemies?** You throw them, pull them and put them in a line. When one enemy hits another, both are hurt.

- **The order is important.** Pull one enemy to you. Kick it back into the others. Then use RadiantPalm along the line where they stand.
- You cannot pull or kick the big monsters (aides and kings) away. But the pull still stuns an aide, and WhirlwindKick still lifts it.
- **How to fight a monk**: do not stand near your friends or a wall. If you are alone, jump as soon as you land.

## Weak

- The kick needs another enemy behind the target. When enemies are all around you, you must jump out first. Nothing in the game tells you this.
- The pulled enemy almost never hits another one, because you usually pull the nearest.
- In a duel against one player, most of this idea does not work. Duels between scripts that it wins:

| Level | 40 | 70 | 120 |
|---|---:|---:|---:|
| Monk | 44% | 33% | 52% |

---

A range such as 150-210% goes from the first level of a skill to its last. One pace is one cell.
