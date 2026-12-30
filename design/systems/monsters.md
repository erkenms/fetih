# How monsters fight

## The feeling

A camp should feel like a fight with a player: you read it, you move, you choose when to use your skills. The best thing in our game is its fighting, with aimed skills, jumps and dashes. Monsters must ask for it.

## Now

They walk up and strike, and the blow lands 280 ms after it starts, so nobody can step out of it; a hero's dodge may let it miss. Marked blows can be stepped out of, and only so. Every messenger has its lightning, every aide, elite, boss and king has marked blows of its kind.

- **Marked blows** can be given to any kind in `data/monsters.toml`, as a circle, ring, line or fan, that also stuns, slows, pushes, pulls or poisons, once or some times in the same place. "Two kinds of blow" and "Keep it fair" below hold for all of them. The monster stands still until its blow has struck. Kill, stun or throw it first, and the blow is called off.
- A mark is darkened ground with a rim like embers. A wave runs out in it from its source and reaches the rim when the blow strikes; then the ground flares and dust rises, or lightning falls. One that strikes again sends its wave again. Its rim shows weakly over all that stands on it, so a tree can't hide it.

- **The bandits' trick is a net.** The aide or the elite throws it in a line of 12 paces, about 900 ms after it shows, and it holds for 2 seconds whoever stands there. That is long enough for the lightning. The elite also swings a fan that hurts much and throws back.
- **The ratlings' and fire spirits' trick is lingering fire.** After 900-1050 ms the ground ignites and burns three or four times, a second apart, shrinking safe space:
  - Ratling aides lay an 8-pace burning line; Fire Rats add a burning 2-pace circle under melee foes.
  - Eidolon aides scorch a 5-pace burning fan in front of them; Fire Spirit Elites ignite a burning ring (2 to 6 paces: dive inside or stay outside) alongside the fan.
- **Every other aide and elite has its kind's trick,** a smaller one than its king's. The aide shows one mark every 6 to 7 seconds, the elite two in turn. An aide with a ring marks a small circle or fan at who stands beside it, inside the ring. A hit costs a fifth of a life with no points on life, a tenth with many.

| Kind | The aide's mark | The elite's second |
|---|---|---|
| Ghosts | A cold ring that slows | A fan |
| Winged snakes, snakemen | A line of 9-10 paces that poisons | A pool that burns 3 times |
| Macaques and apes | A wide fan that throws you | A circle |
| Sand monsters | A ring that pulls you in | A wide fan, just after |
| Hill monsters | A ring: stand close or far | A circle |
| Rock monsters | A ring that breaks twice | A circle |
| Blade ghosts | A long line | A short fan |
| Birdmen, hawks | A gust that pushes you far | A line |
| Robbers | A net that holds | A fan that throws you |
| Bats | A circle that strikes 3 times | A ring that slows |

- **Bosses and kings** mark a blow about every 4 seconds. One hit costs a tenth to a quarter of a life, up to half of an archer's who spent no points on life. Their plain blows cost little and reach 1 to 3 paces, but they put a circle under who is up to 10 paces away. **A team meets a bigger one:** with each teammate of the one who struck first, a boss or king gets 60% more life. The share of life it has left stays the same, so nobody comes too late, and what was added to it is paid with as much more experience, to those who are still near. When all have left it is as big as before. It puts its marks for any near who struck it, not only for the one it goes for. **Below half its life its marks come in pairs:** as one blow lands the next is ready, the circle and then the line, and one has to know where to go after the first. All who have two marked blows do the same. After a net nothing marks until it lets go, an elite neither, and nobody is marked high in a jump. Fly is no shelter from marks. Who never leaves the mark dies in 15 to 70 seconds, nearly always; who dodges mostly wins alone at their level, in half a minute to a minute and a half. The four that burn the ground (both elves, the Rat King and the Eidolon King) are the hardest: scripts won 41 of 64, and most others came near. Each kind has its trick:

| Kind | First mark | Second mark |
|---|---|---|
| Birds (the rooster only the first) | A line of 12 paces that throws you | A circle |
| Ghosts | A cold ring that slows | A circle |
| Snakes | Poison that lies on the ground for 3 seconds | A line it spits |
| Bandits, robbers | A net in a line that holds | A fan that throws you |
| Rat King | A burning line | A burning circle |
| Eidolon King | A burning ring: dive in or stay out | A burning fan |
| Elves | A burning ring: stand close or far | A small burning circle |
| Apes | A leap on where you stood | A wide fan that throws you |
| Sand monsters | A ring that pulls you to them | A wide fan, just after |
| Hill and rock monsters | A ring: stand close or far | A circle |
| Blade ghosts | A long line | A short fan |
| Birdmen, hawks | A gust that pushes you far | A line |
| Bats | A circle that strikes 3 times | A ring that slows |

- A monster swings every 1.5 seconds, steps one cell each half second and gives up 20 cells from home.
- It sees 15-22 cells ahead, less to its sides and behind, and hears a fight or a jump farther. People and apes attack quickly, birds watch long.
- A messenger marks a circle of 2 cells under you every 3 seconds, shown for 900 ms. The bolt also sends one more monster after the hero. Six fallen aides bring their king.
- **Life grows as heroes do.** One curve for all levels, in `crates/data/src/tower.rs` (`plain`), and `monsters.toml` follows it: a plain monster falls to plain blows in 3.5 seconds at level 1 and 5.6 from 40 up. It has 222 life at level 1, 550 at 42, 1,030 at 102. An aide has 3.1 times that, an elite 3.6, a messenger 1.45. Change what heroes gain, and this curve must follow.
- **What it gave before the rework of 2026-12-30, by scripts that need half a second to see and a third to press:** five plain ones with their aide and messenger last 12 to 14 seconds against a hero who spent its points well, at every level from 47 to 102, and cost it a tenth to half of its life. With no point outside its six keys it wins against five plain ones, but mostly falls to all seven. Who only strikes falls to them in two of three fights. Kings and bosses kept their life; the bosses up to level 45 have less of it than the original's, or a young hero could not win.
- A plain monster of any level gives 100 experience, a messenger 130, an aide 320, an elite 370. A monster more than 5 levels below the hero gives a tenth less for each level more. More than 10 below, a common one gives nothing at all and takes nothing from the pool; a boss still gives at least a tenth. A king or boss pays 1,100 to 2,400 for a single kill of the day, more to a team. The highest monsters, of level 102, pay all heroes in full. People leave a purse now and then, beasts a thing of their own (`growth.md`). 1 kill in 600 drops a meteor, at any level; below 40, where kills are free, only the first 300 of an account each day can. A hero of level 40 or more is paid for only so many kills a day: "The hunting pool" in `game.md`.

## Want

### Two kinds of blow

- **Plain blows** hurt little and nobody steps out of them. They press you.
- **Marked blows** are shown on the ground first, then strike what stands there. They hurt much, or they hold, push or slow. **Everybody can dodge them.**

A good marked blow:

- shows its true shape. What is drawn is what strikes;
- gives time: about 900 ms on a common one, more for a big one. Never less than 600 ms, because the player's connection takes some of it;
- stays where it was put. It does not follow;
- costs about a quarter of a hero's life when it hits. Three mistakes are a lesson, not one;
- is seen from the body too: the monster raises its arms or draws back.

### Who does what

- **Plain ones** press and surround. Alone they are easy.
- **The messenger** stands back. Its lightning is a marked circle under your feet, and each bolt sends one more monster after you, hit or not. You want to reach it first.
- **The aide** leads. It is slow and heavy: a marked line or fan in front of it that stuns or throws. You want it to miss, and then you strike.
- **Elites, kings and bosses** have two or three marked blows, and when they are hurt these come one on the other's heels.

### Each kind has one trick

A player should know a kind by how it fights. One trick to a kind is enough. Some ideas; better ones are welcome:

| Kind | Trick |
|---|---|
| Birds | Fly through you in a line |
| Apparitions, poltergeists | A cold ring that slows |
| Winged snakes, snakemen | Spit poison that stays on the ground |
| Bandits, robbers | Throw a net that holds; robbers hide traps |
| Ratlings, fire spirits | Leave fire behind them |
| Macaques and apes | Leap on the place where you stood |
| Sand monsters | Pull you to them |
| Hill and rock monsters | Break the ground in a ring: stand close or far |
| Blade ghosts | Dash along a marked line |
| Birdmen, hawk kings | A gust that pushes you |
| Tomb bats | Many and weak; drink life |

### Keep it fair

- Only one hard hold (stun, net, throw) at a time. After one, about 3 seconds in which no other can take you.
- At most two marks on one hero at once. More is noise.
- Nothing strikes from outside the screen.
- Every class can win at its level: a slow warrior, an archer from far, a taoist with little life. If only one class can do a camp, the camp is wrong.
- Difficulty comes from tricks that meet, not from more life.

### How it looks

Like this game in its best year. Use the original client's own effects and the ground marks our skills already have. A mark must be clear on sand, grass and stone, but it is a sign on the ground, not a glowing game board. Nothing covers the monsters.

### The test

- A hero of the camp's level that only holds the attack key **dies**, in every camp from level 17 on.
- The same hero that dodges and uses skills wins with a third of its life or more, without potions.
