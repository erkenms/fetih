# The tower

## Now

**The Seal Tower.** The old kings could not be killed, for they rose again. So each was sealed on a floor of a tower, and the next floor built on top of him. A palace was set before its door. Now the seals fail from the bottom up, one after another. That is why a king waits on every tenth floor, why the fallen there stand up again, and why only a few more floors are open each day.

A rule (`crates/data/src/tower.rs`) makes every floor from a room, a company and a twist, the same for each hero, except the ten of the sealed kings.

- The TowerKeeper stands at the palace door in Twin City, on the north-east island. He opens the door from level 40, and says who went the highest. He never goes in.
- Each hero climbs alone, in rooms of its own. Behind the entrance is the gate back to the city. Behind the last fight stands the gate up: sealed while an enemy lives, and also when the day's floors are used up.
- Nothing announces a floor or a win. The status window has the number.
- Who falls can rise after 6 seconds instead of 23, at the entrance, and the floor begins anew. Who leaves, signs out or uses a scroll is back at the palace, and the floor begins anew too.
- Enemies are kinds of the world, made as strong as the floor's level. Killing them pays nothing: the floor pays, once, and as much to a hero of level 100 as to one of 40, so who starts late climbs for something.
- Nobody can follow a hero in. Its team sees it at the palace door.
- **Rooms**: a hundred maps, `tower_001` to `tower_100`. `pack tower` made them once from pieces of the nine mazes and the six ice crypts, joined only as the old maps join them, and wrote where their entrance, halls, side ways and gate are to `data/tower_rooms.toml`. One to three halls, two or three side ways that end. The look changes every five floors: dark rock, ice, lava. After a hundred floors the rooms come again, with other enemies and another twist. The hundredth floors are the kings', so no floor uses `tower_100` yet.
- **Company**: seventeen kinds of the world: plain ones, their messengers, an elite. A floor has one or two kinds, never one of the floor before or of the same room a hundred floors lower. Sometimes a few wait at the end of a side way.
- **Every tenth floor**: one of thirty strong enemies alone in the last hall; fifteen others pass before one comes back.
- **Twists.** Each comes first alone, and once more two floors later, before it is mixed. From floor 61 two may meet, from 701 three. Never the twist of the floor before, and never two fires of the hall at once, or one with no jumping.
  - **Embers**, from floor 11, most in lava: where an enemy falls, a circle of 3 paces burns a second later, 3 times. So choose where you fell it.
  - **Twins**, from 16: two that fall only together. The first stands up again after 8 seconds unless the other fell too.
  - **No jumping**, from 21, most on ice: walk, or use your dash.
  - **The ward**, from 31: nothing hurts the others within a golden circle of 6 paces round its bearer. Fell the bearer, or draw the others out.
  - **The rim**, from 41: fire closes in from 22 paces to a safe eye of 10, 8, then 6.
  - **The light**, from 46: all of the hall burns but one circle of 6 paces, which moves each time.
  - **The chain**, from 51: a burning line between two elites, wherever the hero stands. Keep from between them.
  - **The hand**, from 56: a quarter of the hall burns, and then the next, round and round. Walk behind it.
- The fires of a hall go out when its last enemy falls. Each twist is a mark on the ground that one can walk out of, so no class needs a skill for it.
- **The sealed kings**, in `data/tower.toml`, each in a place of its own:
  - 100, the HollowKing, in a mine: his dead get up for as long as he stands.
  - 200, the ElderBrother and the YoungerBrother, under the great tree: a chain between them, and they fall only together.
  - 300, the DrownedKing, on water terraces: the flood takes one half of his cave, then the other.
  - 400, the WhiteKing, on a glacier: no jumping, and the ice breaks near him, then farther, then farthest.
  - 500, the ThunderKing, in a cave: thunder where one stood; below 60% of his life the storm turns round the cave.
  - 600, the ChainedKing, in a prison: four jailers with wards. Free him of them, or draw him out.
  - 700, the ManyFacedKing, in a garden: four of him. The false ones get up again; only the true one marks the ground.
  - 800, the StormKing, by the sea: a wind that goes round the shore and throws whom it finds.
  - 900, the LanternKing, over lava: all burns but where his lantern shines; below half his life the fire closes in.
  - 1,000, the FirstKing, in his palace: quake and wave, then the flood, then the light, then the hand.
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

A floor that stops a hero says why: it hit me with that, I can do better, or I must grow first.
