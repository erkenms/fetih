# Fighting

What a hero does. For monsters, see `monsters.md`.

## Now

**Keys.** Q is the main strike, W helps, E is a dash or a pull, R is the ultimate, D and F are one more each. The bar and its settings show these six slots. T is free to bind. Every skill has a cooldown; there is no stamina. A plain blow comes once a second. Jumps reach 16 cells and take 0.7 to 1.6 seconds, by their length. The server counts that time, so no script jumps faster than a player.

When several blows are due together, the earliest lands first. For an exact tie the one scheduled first lands first. A kill or stun can still cancel a later blow even if the server has fallen behind.

**A blow** (weapons and most skills):

1. A random number between the hero's least and most attack, times the skill's percent.
2. A critical strike does 1.5 times. Lucky Time has a 5% chance to double it.
3. The target's defense takes its part: **damage × 100 / (100 + defense)**. So 100 defense halves it and 300 leaves a quarter.
4. A block halves what is left. Then blessed gear takes off its percent.
5. Against another hero, a quarter is taken off at the end: of blows, poison, bleeding and what takes a share of the life left; of spells, which no luck dodges and no armor softens much, half.

**A spell** is a share of the magic attack, as a blow is of the attack, and so are a taoist's heals and shields. A critical one does 2 times. Magic defense works like defense.

**No hero falls before it can answer.** A hero takes a quarter of its full life from one other hero at once, and an eighth more each second; what goes beyond counts only a third. A steady fight hardly reaches that; a burst does. Poison and what takes a share of the life left stay outside. Two who strike the same hero each have their own quarter, so friends who choose one target still fell it.

**Dodge** is a percent chance, 60 at most, that a plain blow misses a hero, from a monster too. Skills, spells, marked blows and guards always hit. Monsters never dodge. Boots give up to 14%; the rest is in the tree, thickest near archer, ninja and monk, where life and defense are thin.

**Holds.** After a skill has held a hero, no other can for 3 seconds.

**How long a duel lasts.** A hero that stands still before an equal in shop gear, both with their points spent well, loses all its life in this time, without ultimates: to a trojan, assassin, monk or pirate in 6 to 10 seconds, to an archer (from 8 paces on), ninja or fire taoist in 9 to 14, to a warrior in 12 to 15, to a water taoist in 21 to 29. If both spent every point on strength and none on life, in 4 to 8, a water taoist in 14 to 15. Measured by scripts.

**Potions** give their life in 10 parts over 5 seconds, one every 20 seconds. In a fight with another hero, one gives at most 30% of a life.

**Heals and shields** from skills are a third as strong on oneself while one fights another hero or a guard, and half as strong on a friend who does. Against monsters they are whole. BloodDebt pays back in full, for it gives only what was lost.

**Death.** A hero can rise after 23 seconds and cannot be hurt for 5 more. Death costs nothing else.

## Want

**Six keys: Q, W, E, R, D, F.** Seven are too many to play well.

**A skill is a decision, not a number.** Two skills that differ only in damage, size and picture are one skill. Each should ask something of the player (when, where, on whom, after what) and give the enemy an answer to it. The skills of a class should speak to each other, so that a good player does more than press what is ready. A class is known by how it plays, even with its colours taken away.

Each class asks its player one question that no other asks. Its page has the six keys and what goes:

| Class | The question | What it plays with |
|---|---|---|
| Trojan | How long do you dare to stay? | His own life |
| Warrior | Where do you stand, and when do you hold? | The enemy's blow |
| Archer, bow | How far away are you? | Distance |
| Archer, knives | Where do your knives lie? | The way between |
| Ninja | Whom, and how do you get out? | The way back |
| Monk | Where do you put them? | The enemies' bodies |
| Pirate | What did you prepare? | What he set down |
| Fire taoist | When do you stop feeding it? | Time |
| Water taoist | Where does the water lie? | The ground |

- All have their dash on E from level 40 at the latest, so the hand that learned one class can play another. A pirate needs his rapier for it.
- Where two skills share a key and both can be cast, the player chooses one before the fight. No design may need both in one fight. The ultimates wait together, so nobody casts two.
- Each has one new thing at most. The known skills keep their names, their pictures and their feeling.
- If a class needs its question explained, the design is wrong: it must be found by playing.
- **Alone too.** Whatever a class does for friends must also be worth its key alone in a camp.

**A duel between equals gives time to answer.** Who stands still should live 8 to 12 seconds, and twice that who moves well. No single blow but an ultimate takes much more than a quarter of a life.

**It must look and sound as good as it plays,** in the style of this game, and what the hero does must be what the hero is seen and heard to do.

This is the best thing we have. Aimed skills, jumps and dashes stay the heart, and the rest of the game must give reasons to use them.

## Weak

- Before `BladeFlurry` was fixed to hit heroes for 50% (instead of 240 to 360%) and `BlisteringWave` / `DaggerStorm` were lowered against heroes, scripts meeting at 8 paces with points spent well saw an assassin win 67 to 73% of duels at levels 40, 70 and 120, warrior 47 to 52%, pirate 36 to 59%, trojan 34 to 55%, monk 33 to 52%, ninja 33 to 44%. Archer (81, 50 and 39%) faded with the levels, fire (22, 55 and 62%) and water taoist (36, 42 and 75%) grew. Re-measure the full matrix after the assassin PvP changes; a script does not keep its distance as a person would, so watch people before changing more.

The formulas and numbers here were only somewhere to start. Nobody has found out whether they are right.
