# Ninja

You appear, you make one deep wound, and you are gone.

## Base values

These are the numbers at level 1. For a higher level, multiply by 1 + (level - 1) / 100. To compare all classes at levels 15, 40 and 140, see [README.md](README.md).

| | |
|---|---|
| Weapons | Two katanas, or a scythe that reaches 4 paces |
| Attack | 21 each (katana), 38 (scythe) |
| Armor: defense / magic defense | 10 / 5 |
| Hat: defense / magic defense | 5 / 1 |
| Life, mana, own attack | 600, 40, 40-44 (see `../systems/hero.md`) |

## What makes it special

- **Go through the enemy.** After you step through an enemy with ShadowStep, your next Q on it makes a deep wound. Your Q key lights up while you can do this.
- The wound takes a percentage of the HP that the enemy still has. So it is best at the start of a fight and against enemies with a lot of HP.
- Your shadow stays where you came from. You can go back to it before the enemy answers.

## Skills

<!-- skills twofold_blades super_twofold_blade bloody_scythe toxic_fog poison_star shadow_step fatal_strike archer_bane mortal_drag shuriken_vortex -->

**Details**

| ShadowStep | |
|---|---|
| The dash | Toward the mouse |
| Cast it again | 0.75 to 8 seconds later: you go back to your shadow at once, from any distance, also through a portal |
| You cannot go back | While you are stunned or disarmed |
| It stops | A normal attack, TwofoldBlades or MortalDrag that did not land yet |
| It continues | ShurikenVortex and BloodyScythe: the scythe finishes its turn around your shadow's place, and hits there |
| It waits for | ToxicFog (0.8 seconds after you cast it) and PoisonStar (0.3 seconds). You throw first, then you go back |

- **PoisonStar**: The range is 10 paces.
- **ArcherBane**: The range is 15 paces.
- **FatalSpin**: The wheel flies in the direction of your blow, turns there for half a second and hits each enemy once. Blows that move you to an enemy do not count.
- **GapingWounds**: On a monster, it always does at least the damage of a normal blow.

**Passive skills**

<!-- skills fatal_spin gaping_wounds -->

## Want

**Which enemy do you attack, and how do you get out?** Go in, make one wound, and leave before the enemy answers.

| | Q | W | E | R | D | F |
|---|---|---|---|---|---|---|
| Katanas | TwofoldBlades | ToxicFog / PoisonStar | ShadowStep | FatalStrike | ArcherBane | ShurikenVortex |
| Scythe | BloodyScythe | ToxicFog / PoisonStar | ShadowStep | FatalStrike | ArcherBane / MortalDrag | ShurikenVortex |

- **ShadowStep is the main skill.** The way back is the difficult part: strike, wait for the red mark, and go back to your shadow.
- **You earn the wound.** It comes from a good step, not from luck. Before, each blow had a 30% chance to do it, and a ninja could kill a level 35 king in 25 seconds by luck alone.
- **The scythe is for many enemies.** MortalDrag pulls one into the fog, and BloodyScythe hits all around you.
- **How to fight a ninja**: remember where the shadow is, and wait there.

## Weak

A weak monster often dies from the two cuts of TwofoldBlades before the wound opens. The ninja also has few answers to a group on all sides. Alone against a camp with its king, a ninja dies, and so does a trojan of the same level.

---

A range such as 150-210% goes from the first level of a skill to its last. One pace is one cell.
