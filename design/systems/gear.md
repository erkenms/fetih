# Gear

To see where gear comes from, read `shops.md` and `loot.md`. To see what each class can wear, read `../classes/README.md`.

## How strong a piece is

> **Its number at level 1 x (1 + (its level - 1) / 100) x its grade x its plus**

| Level of the piece | 1 | 20 | 40 | 60 | 80 | 100 | 120 | 140 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Times | 1 | 1.19 | 1.39 | 1.59 | 1.79 | 1.99 | 2.19 | 2.39 |

| Grade | Normal | Refined | Unique | Elite | Super |
|---|---:|---:|---:|---:|---:|
| Strength | 100% | 105% | 110% | 115% | 120% |

| Plus | +1 | +2 | +3 | +4 | +5 | +6 | +7 | +8 | +9 | +10 | +11 | +12 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Strength | 103% | 106% | 109% | 112% | 115% | 118% | 121% | 124% | 127% | 130% | 133% | 136% |

- **Strength** multiplies every number of the piece: attack, defense, magic defense and dodge. Tenths count too, so every plus helps.
- **HP** grows with the plus on only four kinds of gear, as in the original: the necklace, the taoist bag, the scythe and the throwing knife. Each plus gives 8 HP, so +12 gives 96.

Example: a super blade of level 100 with +12 has 27 x 1.99 x 1.20 x 1.36 = 88 attack.

## Numbers at level 1

<!-- gear blade sword rapier katana ninja_weapon hook whip club axe hammer scepter dagger prayer_beads backsword glaive halbert spear poleaxe long_hammer wand scythe bow pistol throwing_knife -->

<!-- gear trojan_armor warrior_armor archer_coat ninja_vest monk_frock pirate_armor taoist_robe trojan_coronet warrior_helmet archer_hat plume ninja_hood ninja_veil monk_headband headband pirate_headgear pirate_hood taoist_cap shield necklace taoist_bag earring ring heavy_ring bracelet boots -->

## The effect of each weapon

**These effects do not need luck.** Every blow has the effect, also a skill with that weapon. You do not need a point in the tree. The weapons without an effect have the most attack.

| Effect | Weapons | What a blow does |
|---|---|---|
| None | Sword, blade, glaive, katana, bow, prayer beads, rapier, backsword | The most attack |
| Armor break | Axe, poleaxe | The enemy has 4% less defense for 5 seconds. This adds up five times, to 20% |
| Magic break | Wand | The same, for magic defense |
| Bleeding | Hook, halbert | The enemy takes 30% of the damage again during 3 seconds. If it still bleeds from the last blow, the rest is added |
| Sweep | Club, long hammer | Every fourth normal attack hits all enemies within 2 paces |
| Pierce | Spear | A normal attack also hits the enemies up to 3 paces behind the target, for half the damage |
| Backstab | Dagger | From behind, a blow is always critical, unless the immunity of the enemy stops it |
| Slow | Whip, hammer | The enemy walks slower for 1.5 seconds |
| Deep wound | Scepter | The enemy heals 30% less for 5 seconds |

- Each dagger makes your attacks 10% faster, so two daggers make them 20% faster.
- With two different weapons, you have both effects. With two weapons of the same kind, you have the effect once.
- **Where is the back?** It is opposite to the direction of the last move or the last blow.
- Four weapons have a class skill instead. You take it in the passive tree: TripleAttack for the prayer beads, Windstorm for the rapier, KineticSpark for the throwing knife and GapingWounds for the ninja.

**Poisonous arrows** poison the enemy: it loses 2% of its current HP every 2 seconds.

<!-- kind arrow -->

## The forge

ArtisanWind in the market works for every level, as often as you want. **The work never fails.**

| Bring | To raise | How many |
|---|---|---|
| <!-- icon item/Meteor -->Meteors | The level of a piece that you wear, up to your own limit or as far as the meteors reach | See below |
| <!-- icon item/DragonBall -->Dragon Balls | The grade of a piece that you wear | Refined 1, unique 1, elite 2, super 3 |
| <!-- icon item/+1Stone -->A second piece, or a stone | The plus | See below |

This is the only way to get gear above level 121. You can use Dragon Balls for the riding crop too.

**Meteors** from level A to level B: (B x (40 + B) - A x (40 + A)) / 400, rounded up.

| From | 1 | 15 | 40 | 70 | 100 | 120 | 130 | 1 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| To | 15 | 40 | 70 | 100 | 120 | 130 | 140 | 140 |
| Meteors | 2 | 6 | 12 | 16 | 13 | 8 | 8 | 63 |

**The plus.** You join two pieces of the same type. You keep the first one, the Major. The second one, the Minor, is used up and gives its points. Extra points stay for the next plus.

| Plus | +0 | +1 | +2 | +3 | +4 | +5 | +6 | +7 | +8 | +9 | +10 | +11 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Points for the next plus | 20 | 20 | 80 | 240 | 720 | 2,160 | 6,480 | 19,440 | 58,320 | 2,700 | 5,500 | 9,000 |
| Points that it gives as a Minor | 0 | 10 | 40 | 120 | 360 | 1,080 | 3,240 | 9,720 | 29,160 |  |  |  |
| The same, in +1 pieces | | 1 | 4 | 12 | 36 | 108 | 324 | 972 | 2,916 |  |  |  |

- Up to +9, a Major needs two Minors with the same plus for the next plus.
- A piece with +9 or more can only be the Major. The last three steps need 17,200 points together. This is less than a third of the step to +9. The numbers are from the original.
- A piece without a plus can only be the Major.

| These are the same type | |
|---|---|
| Armor, hats | Of the same class |
| Weapons | The same number of hands. Bows only with bows |
| Rings, necklaces, boots, things for the left hand | Any piece for the same slot |

**Blessing** makes every blow that you take weaker, by a percent. It costs Super Tortoise Gems:

| Blessing of a piece | 1% | 3% | 5% | 7% |
|---|---:|---:|---:|---:|
| Gems for this step | 5 | 1 | 3 | 5 |

**Two sets.** You can carry a second set of gear and change to it during a fight.

## What is bound

Bound things have the mark (B). You cannot sell them, trade them or put them in a stall, and you cannot lose them when you die. Everything else is free, **also upgraded gear**.

| Bound | Why |
|---|---|
| The first gear of a new hero | So that nobody makes new heroes only to sell it |
| <!-- icon menu_arena -->Looks for honor | Nobody can buy honor |
| <!-- icon item/Saddle -->Saddles, and the steeds that you get for them | You must catch the thief yourself |
| <!-- icon item/RidingCrop -->The riding crop from the trainer | It is a reward for your work |

If you join a piece with a bound one, the result is bound too. An upgrade alone does not bind a piece.

## Want

- The way is long, but there is a small step almost every day. There is no luck in it: if a step could fail, you could lose a full day.
- *Only an idea:* after super, a piece could grow by what you do with it, such as a king that you killed or a hundredth floor that you won. So the piece has a history.
