# Pirate

You use a rapier and a pistol. One skill makes the next one ready.

Your normal attacks use the rapier when the enemy is near. If the enemy is one pace too far, you step to it. If it is farther, you shoot, up to 9 paces. You do not shoot while you strike with the rapier.

## Base values

These are the numbers at level 1. For a higher level, multiply by 1 + (level - 1) / 100. To compare all classes at levels 15, 40 and 140, see [README.md](README.md).

| | |
|---|---|
| Weapons | Rapier, pistol, or both |
| Attack | 27 (rapier), 22 (pistol) |
| Armor: defense / magic defense | 12 / 6 |
| Hat: defense / magic defense | 7 / 1 |
| Life, mana, own attack | 600, 40, 40-44 (see `../systems/hero.md`) |

## What makes it special

- **The chain.** A dash or a keg makes EagleEye ready again. If you prepare well, you shoot three or four times without a wait. Then you must prepare again.
- **Six bullets.** The sixth bullet is always critical, and it glows. Other normal shots are never critical. Skills have their own critical chance.
- **Loading.** When the pistol is empty, loading takes 2.5 seconds. You can run, ride and sit during this time, but you cannot shoot. Loading stops while you are in the air and while you strike or cast. It continues when you are on the ground again, one second after the blow or skill. So if you only use the rapier, the pistol stays empty: move out of the fight to load it. You do not lose a bullet that is already on its way into the pistol. Everybody can see you load, and there is one sound when the pistol is ready.
- **Loading at rest.** After eight seconds without a blow or a skill, you also load a pistol that is not full. If something stops you, the bullets that are already in stay in.
- **The cylinder.** Next to your life orb you see the cylinder of the pistol. The bullet at the top goes next. Each shot empties one place and turns the cylinder. The sixth bullet has a red face.
- If you kill an innocent player, you get only half of the PK points.

## Skills

<!-- skills eagle_eye gale_bomb blade_tempest cannon_barrage blackbeards_rage powder_keg -->

**Details**

- **PowderKeg**: A new keg does not remove an old one. If enemies break a keg, it does not explode. A keg cannot dodge, and it can be hurt even when you cannot. An explosion starts the next keg after a quarter of a second. Many kegs together hit each enemy only once.
- **Windstorm**: You cannot move away before the third strike.

**Passive skills**

<!-- skills windstorm -->

## Want

**What did you prepare?** First you prepare the fight. Then you start it.

| Q | W | E | R | D | F |
|---|---|---|---|---|---|
| EagleEye | GaleBomb | BladeTempest | With a rapier CannonBarrage | With a pistol Blackbeard'sRage | PowderKeg |

- **A good order**: keg, bomb, shot. GaleBomb throws three enemies to the keg. Then EagleEye at the keg hits them all.
- **Two weapons, two distances.** Against an enemy within 2 paces, Q is a strike with the rapier. The damage and the chain are the same, but it looks and sounds like a sword. It also works without a pistol. Against a farther enemy or a keg, Q is a pistol shot.
- **How to fight a pirate**: attack before the pirate is ready, or move away from the keg.

## Weak

The keg is the best idea in this class: you put something down first and use it later. This class is very good when you play it well, but it is the most difficult to understand. We must measure what a perfect chain does against the other classes.

---

A range such as 150-210% goes from the first level of a skill to its last. One pace is one cell.
