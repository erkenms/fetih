# The tower

## Now

The first seventy floors. `data/tower.toml` has them: the rooms, who stands in which hall, and the marked blows.

- The TowerKeeper stands in the middle of Twin City (Pathfinding: Services). He counts only floors open today, up to the last floor built, takes the hero to its next floor, and names the ten highest. A hero gets its first three floors on the day it comes to level 40.
- Each hero has a private room. Seven mazes take turns up to floor 30. Floors 31 to 40 use six places in two blue ice crypts. Floors 41 to 50 each have their own route through two violet crypts. Floors 51 to 60 each have their own route through two dark red crypts. Floors 61 to 70 climb and descend the glacier (`glacier`) between the moonlit summit and the southeast shelf, 27 to 28 paces to one battle at the far end (with tower monster sight capped at 16 so packs never wake at the entrance). The keeper waits at the entrance. The small map marks enemies within 48 paces. Each fight starts within 42 paces of the entrance or the previous hall’s center, leaving room for enemies to spread four paces. Most floors have two halls of enemies, some one or three. When the last one falls the floor is won, and the keeper comes to the winner for the next one.
- Who falls can rise after 6 seconds instead of 23, beside the keeper, and the floor begins anew. Who leaves, signs out or uses a scroll is back in Twin City, and the floor begins anew too.
- Enemies are kinds of the world, made as strong as the floor's level. Killing them pays nothing: the floor pays, once, and as much to a hero of level 100 as to one of 40, so who starts late climbs for something.
- Nobody can follow a hero in. Its team sees it standing at the keeper in Twin City.
- Floors 1 to 9 show one trick each, 11 to 19 two, 21 to 29 two or three together and more enemies. On floors 10, 20 and 30 the ghost king, the bandit king and the monkey king wait alone in the first hall.
- **Twins**, from floor 31: two of a kind that fall only together. When one falls, the other calls it, and after 8 seconds it stands up where it lay with its whole life, unless the other fell too. So bring both low, then finish both. Every odd floor to 39 has twins, among others or alone; the even ones slow, hook and shake. Floor 40 is two SnowApes.
- **What falls burns**, from floor 41: where an enemy falls, a circle of 3 paces burns from one second later, 3 times, about as long as its body lies there. One small flame on the fallen enemy shows whose circle it is until the last strike. So choose where you fell it, and step away. Where one burns already no other does, and when the last enemy of its hall falls all its fires go out. Twins that fall lie in their own fire. The next fight is 33 to 39 paces away from the entrance or the last hall’s center, close enough to see the pack on the map. Floor 50 leads straight to the Eidolon King with four spirits that burn when they fall.
- **The hall burns from the rim**, from floor 51: once a pack in a hall wakes, a ring of fire up to 22 paces from the hall's center closes inward in three steps — leaving a safe eye of 10, then 8, then 6 paces — warning for 1.5 seconds and striking 5 times at each step. It goes out as soon as the last enemy of that hall falls, so fighting inside the eye and not being pushed out matters. Floors 51 to 59 layer it with shoves, frost, fallen fires, hooks, waves and twins; floor 60 leads straight to the ThunderApeKing inside the closing rim.
- **Slick ice, no jumping**, from floor 61: the glacier forbids jumping until the floor is won — jump orders walk on foot and the server rejects jump steps — while each class's dash skill still works. So dodging frost, lances, hooks, quakes, waves and fallen fires turns on footwork and dash timing. Odd floors descend from the moonlit summit and even floors climb back up; floor 70 pits the hero against the SnakemanKing on the summit under the moon.
- The ten other blows: stone, fire, frost and venom fall under the hero; lance, hook, sweep and shove go straight ahead; the quake is all round (go out), the wave is a ring (go in).
- A hero's floor stands in its status window, in the window that shows its equipment to others, and in the website's rankings, which can be ordered by it. Of two on the same floor, the first there stands higher.

## Want

"I am on floor 214." Everybody understands it, everybody has a number, and tomorrow it can be 217. One floor is one short fight that you must understand. Nobody can buy a floor, and nobody can be carried.

## How it works

- 1,000 floors. A hero goes in alone, and always at the next floor it has not beaten.
- **3 new floors a day.** Unused ones wait, up to 9. All thousand take about 11 months, for everybody.
- A lost floor costs nothing: try again at once, as often as you like. The day's three are floors won, not tries.
- A floor takes 1-3 minutes. Its fights use everything in `monsters.md`.
- Every floor pays experience. Every 10th gives lasting power, bound to the hero: +10 life, +1 attack and +1 magic attack. That is one step in three or four days, 1,000 life and 100 attack after a thousand floors. It is a first guess: a hero of level 140 has 2,385 life, so watch what it does to PK before anybody comes far.
- It opens at level 40, with the daily hunt.
- **A floor has a level, the hero does not matter:** floor F has monsters of level 40 + F / 10, so floor 1,000 is for level 140. Who starts late climbs the first floors easily, three a day like all.
- A won floor pays as much as 10 plain monsters of its level, every tenth as much as 30. It takes nothing from the hunting pool.
- A list shows the highest heroes, and a hero's floor can be seen by others.

## How a thousand floors stay fresh

Nobody can draw a thousand floors by hand, and nobody has to. A floor is a **room**, a **company** and a **twist**.

- **Rooms**: each hundred floors should have its own look.
- **Company**: the kinds that players know, in mixtures the world does not have. Bandits' nets with fire spirits' fire.
- **Twists**: one rule for some floors. Twins that fall only together (built). What falls burns (built). The hall burns from the rim (built). No jumps (built).
- **Every 10th floor** is one strong enemy alone. **Every 100th** is made by hand and people talk about it.

New tricks come early, alone and easy; later floors mix them. A floor that stops a hero says why: it hit me with that, I can do better, or I must grow first.

## Not decided

How the later rooms look, and what the hundredth floors are. `maze_1`, `maze_6`, `dragon_cave` and `flower_garden` remain free; the star land is a chain of small stepping stones, too narrow for a fight.
