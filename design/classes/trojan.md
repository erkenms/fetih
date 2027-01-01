# Trojan

You hold two weapons, you fight in the middle of the enemies, and you always move.

## Base values

These are the numbers at level 1. For a higher level, multiply by 1 + (level - 1) / 100. To compare all classes at levels 15, 40 and 140, see [README.md](README.md).

| | |
|---|---|
| Weapons | Two one-handed weapons (blade, sword, club, axe, hook, dagger); the second from level 40 |
| Attack | 27 (blade) |
| Armor: defense / magic defense | 12 / 6 |
| Hat: defense / magic defense | 6 / 1 |
| Life, mana, own attack | 600, 40, 40-44 (see `../systems/hero.md`) |

## What makes it special

- You choose your style with your weapon. Blade and sword have the most attack. The club is for many enemies, the axe is against armor, the hook makes enemies bleed, and the dagger is for attacks from behind (`../systems/gear.md`).
- **BloodDebt is the main skill.** It counts the HP that you lose in 4 seconds. Then it turns this HP into damage around you and healing for you. You win long fights against many enemies, but one very strong blow can kill you.

## Skills

<!-- skills fast_blade scent_sword fatal_cross death_blow dragon_whirl super_dragon_whirl super_cyclone hercules twilight_dance blood_debt -->

**Passive skills**

<!-- skills breath_focus mortal_strike -->

## Daggers

**Whose back can you see?** This is another way to play the trojan, not another class. When you hold daggers, you have these four skills, and you keep Hercules and BloodDebt. All the numbers are a first guess.

<!-- skills skipping_blade swallow_return pounce buried_blade -->

**Details**

- **SkippingBlade**: The dagger falls 4 paces behind the last enemy.
- **SwallowReturn**: The dagger falls after 1 second. It is back in your hand 6 seconds after the cast.

- **How to pick up a dagger**: come within 2 paces of it, on foot, with a jump or with Pounce. Pounce also catches each dagger whose ring you fly over. You cannot catch a dagger that is still in the air, but you can jump so that you land at the same time.
- **Your real daggers**: SkippingBlade and SwallowReturn throw the daggers from your hands, the right one first. When both are out, you fight with your fists. The first dagger that comes back goes to your right hand. You cannot change weapons until they are back.
- **With empty hands** you can still use Pounce and BuriedBlade. Pounce takes you to your daggers. BuriedBlade uses a magic dagger, so it always has full strength. The other skills are as strong as the daggers in your hands.
- **You cannot stop** the blow after Pounce or the stab of BuriedBlade. If you give a move order, you move after it.
- **You never lose a dagger.** When its time ends, it comes back to your hand.
- **When you pick one up**, you turn once. Your blades hit all enemies within 3 paces, also along your way, for 60-100% damage. Pounce is ready again.
- **Q and then E** can still reach the enemy that Q hit: land on the edge of the ring that is nearest to it. If the mouse is near both a ring and an enemy, but not on the enemy, Pounce goes to the ring.
- **The ring** around a dagger shows where you can pick it up. It is blue for your side and red for the other side.
- **From behind**, every blow with a dagger is critical, and so are the skills. If you stab from behind, all the bleeding of BuriedBlade is critical too (`../systems/gear.md`). A monster needs a second to turn after Pounce, so this also works when you play alone.
- **R is for one enemy** and its back. It has no spin and no rain of daggers, because the turn at a dagger is already like Katarina from League of Legends.
- **Colors**: the daggers on the ground and in the air look like the ones that you hold. The magic dagger in the back of an enemy is red. In the turn, the light of each blade has the color of its dagger. One dagger alone makes one long light.
- **Numbers**: only the stab of BuriedBlade shows a number. After that, blood falls from the dagger while it is in the enemy.
- **The difference between three classes**: the ninja *goes back* to a shadow, the assassin *calls back* the knives, and the trojan *goes to* the daggers.
- **How to fight a trojan with daggers**: everybody can see the daggers. Stand on the one on the ground, keep your back to a wall, remove a dagger from your back with Serenity or AzureShield, and always face the trojan.
- There is no hiding and no stealing. Together with this, they would be too strong.

## Want

All six keys matter. You risk your life inside the fight, and BloodDebt gives it back when there are many enemies.

- In a camp, use BloodDebt just before the strong blow, not after it. We measured it with a level 42 trojan and the last level of the skill. Next to one bandit, the trojan lost 50 HP and got 10 back. With three bandits, it was 175 and 105. With seven, it was 491 and 441.
- **How to fight a trojan**: go away while BloodDebt counts, or kill the trojan with one blow.

## Weak

- In duels between scripts, the trojan is the second weakest class: 33 to 39% wins against the eight others at levels 40 to 120.

FastBlade and ScentSword are the same skill for two weapons. But old players love them, so they stay.

At level 32 in shop gear, a trojan kills a camp of bandits (an aide, an elite, a messenger and four more) in 19 to 21 seconds. An archer needs 30 to 40 seconds, and a ninja 35 to 50. A script measured this without the ultimate.

Two weapons give both effects at the same time. We must check that this is not always better than the two-handed weapon of a warrior.

---

A range such as 150-210% goes from the first level of a skill to its last. One pace is one cell.
