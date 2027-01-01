# Taoist

You use magic. At level 40 you choose fire, to destroy, or water, to keep others alive.

## Base values

These are the numbers at level 1. For a higher level, multiply by 1 + (level - 1) / 100. To compare all classes at levels 15, 40 and 140, see [README.md](README.md).

| | |
|---|---|
| Weapons | Backsword, or a wand |
| Attack | 14 (backsword), 38 (wand) |
| Magic attack | 32 (backsword), 26 (wand), and 6 robe, 8 cap, 8 earring, 4 bag, 4 bracelet |
| Armor: defense / magic defense | 6 / 7 |
| Hat: defense / magic defense | 4 / 2 |
| Life, mana, own attack | 600, 120, 40-44 (see `../systems/hero.md`) |

A wand gives a little less magic attack than a backsword, because its normal attack is stronger.

## What makes it special

- This is the only class whose skills cost much mana. It has 3 times the mana of other classes until level 40, and 5-8 times after that.
- Spells hit the place where you aim. No enemy can dodge them by luck. Only magic defense makes them weaker.
- **All your numbers come from your magic attack**: damage, healing and shields. So a better sword, a robe or a point in the tree makes all of them stronger, and no spell becomes useless later.

## Skills of both

<!-- skills thunder pervade invisibility -->

When you choose fire or water, you lose Pervade and Invisibility. You get their points back at once.

## Fire

<!-- skills tornado flame_step heaven_blade volcano fire_wall fire_meteor -->

**Flames**

| | |
|---|---|
| The spell | Does half of its damage at once |
| The flame | 10% of the full damage every second, for 6 seconds |
| Spells that leave a flame | Tornado, FlameStep, FireWall, Volcano |
| Flames on one enemy | One from each spell, so at most 4. The same spell starts its own flame again |
| A burning enemy dies | Its flames jump to the nearest enemy within 4 paces, for 6 seconds again |
| FireMeteor and HeavenBlade | Use up the flames: 7% at once for each second left. A new flame gives 42%; alone it does 60% in total. If the spell misses, the flames stay |
| What removes them | Serenity, AzureShield, or an enemy that is out of sight, on another map or invisible |
| You die | The flames burn on, but they do not jump |

- You see how many of your own flames are on an enemy. Other players see the highest number that one taoist has there.

## Water

<!-- skills healing_rain tide pray cure azure_shield -->

**Details**

- **Tide**: The wave leaves water for 3 paces to each side of its way.
- **Pray**: Everybody can see a green ring on a player that Pray protects.

**Water carries lightning.** Use Thunder on an enemy that stands in your water or in the water of your team. The lightning jumps to all other enemies in such water within 10 paces, with 60% of the damage.

- The water alone does not hurt an enemy. An enemy that leaves the water is safe at once. The other side sees a red edge on the water.
- You can have two rains and one wave on the ground at the same time.
- The water goes away when you die or leave the map.
- In the arena, Pray does nothing, for the dead or the living.

## Want

**Before level 40:** Thunder is on Q, Pervade on W and Invisibility on E. Three keys are enough to learn the class. At level 40, the new skills replace Pervade and Invisibility, and you get the points of these two back at once. Thunder stays on Q always, because it is the sound of this class.

### Fire: when do you stop adding flames?

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| Thunder | Tornado | FlameStep | HeavenBlade or Volcano | FireWall | FireMeteor |

- **Fire stays on the enemy**, it spreads when the enemy dies, and you can use it up. See "Flames" above. This is built.
- **A flame that you use up does not spread.** So let it burn in a camp, and use it up for a kill or a duel.
- A normal monster of your level must survive two fire skills. If it does not, the flames have no use. Two fire taoists each have their own flames on an enemy.
- Thunder does not leave a flame. Use it while you wait for other skills. If the last blow on a monster is Thunder, you get mana back.
- **R is a choice.** Volcano adds flames: one on each enemy within 9 paces. HeavenBlade uses them up: one enemy, one time. Volcano is for a camp, and HeavenBlade is for a king or a duel.
- We removed FireCircle, and fire taoists do not have Pervade. They were the same as FireofHell. FireWall is in its place: enemies walk into it, or you throw them into it.
- The flames on the enemy are small, and they are from the original game. So you can count them. There is no glow over the full screen.
- **How to fight fire**: remove the flames (with Serenity or a water taoist), or move away from a friend who burns.

### Water: where do you put the water?

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| Thunder | HealingRain | Tide | Pray | Cure | AzureShield |

- **The same water heals your friends and carries your lightning.** So the question is where you put it: under your team or under the enemy. The numbers are in "Water" above.
- **Thunder is always on Q.** The last level of Cure looks like the old AdvancedCure. If its cooldown were short, a water taoist could never die.
- **Pray on yourself** lets you take a risk when you are alone.
- **How to fight water**: fight on dry ground, attack two players so that the taoist must choose one to save, and wait until the green ring goes away.

## Weak

The fire effects look old, and not in a good way. Tornado alone is still too simple. The flame that it leaves must make it interesting.

A script played alone at level 40 in shop gear, against camps of seven bandits. No person played this yet.

| | Water | Fire |
|---|---|---|
| Five bandits die in | 30 s, with one mana potion (before: none in 40 s) | About the same |
| The leader and the messenger | 30 s more, often a second potion | |
| HP that it loses | Almost none | Almost half |

Kills in a minute against three normal monsters at a time, by scripts in shop gear with all points used:

| | Kills |
|---|---:|
| Below level 40, as other classes | 24-52 |
| The same, before Thunder gave mana back | 14-28 |
| Fire, levels 47-102 | 28-34 |
| Water, levels 47-102 | 26-30 |

Duels between scripts that it wins:

| Level | 40 | 70 | 120 |
|---|---:|---:|---:|
| Water | 38% | 44% | 77% |
| Fire | 27% | 59% | 62% |

Pray costs 280 mana of the 1,175 at level 40. The fights above had only 705, so now fewer potions should be necessary.

---

A range such as 150-210% goes from the first level of a skill to its last. One pace is one cell.
