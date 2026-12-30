# The Seal Tower

The old kings could not be killed, for they rose again. So each was sealed on a floor, and the next floor built on top of him. Now the seals fail from the bottom up.

## In short

| | |
|---|---|
| Opens | At level 40. The TowerKeeper stands at the palace door in Twin City, on the north-east island |
| Floors | 1,000, always the next one you have not won |
| Each day | 3 new floors; up to 9 wait. So all take 11 months, for everybody |
| A lost floor | Costs nothing: try again at once |
| Alone | Each hero in rooms of its own |
| Length | 1-3 minutes a floor |
| Falling | Rise after 6 seconds at the entrance; the floor begins anew. So it does for who leaves |
| The gate up | Behind the last fight, sealed while an enemy lives and when the day's floors are used up |

## What a floor is worth

> **Floor F has monsters of level 40 + F / 10.** The hero's own level does not matter.

| Floor | 1 | 100 | 200 | 300 | 500 | 700 | 1,000 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Level of its monsters | 40 | 50 | 60 | 70 | 90 | 110 | 140 |

| Won floor | Pays |
|---|---|
| Every one | As much as 10 plain monsters; nothing from the hunting pool |
| Every 10th | As much as 30, and +3 life for good |
| Every 50th | Also +1 attack and magic attack for good |
| All thousand | +300 life, +20 attack |

Killing in the tower pays nothing by itself.

## How a floor is made

A rule (`crates/data/src/tower.rs`) makes it from a room, a company and a twist, the same for every hero. Only the ten sealed kings are made by hand.

| Part | |
|---|---|
| Room | One of 99, with one to three halls and two or three side ways. Another look every five floors: dark rock, ice, lava. After a hundred floors they come again |
| Company | One or two of seventeen kinds, never those of the floor before |
| Every 10th floor | One of thirty strong enemies, alone in the last hall |
| Twist | Alone at first; two may meet from floor 61, three from 701. Never that of the floor before |

`pack tower` made the rooms once from the pieces of the old mazes and crypts, and wrote their halls and gates to `data/tower_rooms.toml`.

## Twists

Each is a mark on the ground that one can walk out of, so no class needs a skill for it.

| Twist | From floor | What happens |
|---|---:|---|
| Embers | 11 | Where an enemy falls, 3 paces burn a second later, 3 times |
| Twins | 16 | Two that fall only together: the first stands up again after 8 seconds |
| No jumping | 21 | Walk, or use your dash |
| The ward | 31 | Nothing hurts those within 6 paces of the bearer. Fell the bearer, or draw them out |
| The rim | 41 | Fire closes in from 22 paces to a safe eye of 10, 8, then 6 |
| The light | 46 | All burns but one circle of 6 paces, which moves |
| The chain | 51 | A burning line between two elites. Keep from between them |
| The hand | 56 | A quarter of the hall burns, then the next. Walk behind it |

## The sealed kings

| Floor | King | Place | His fight |
|---:|---|---|---|
| 100 | HollowKing | A mine | His dead get up for as long as he stands |
| 200 | ElderBrother, YoungerBrother | Under the great tree | A chain between them; they fall only together |
| 300 | DrownedKing | Water terraces | The flood takes one half of the cave, then the other |
| 400 | WhiteKing | A glacier | No jumping; the ice breaks near him, then farther |
| 500 | ThunderKing | A cave | Thunder where you stood; below 60% the storm turns round the cave |
| 600 | ChainedKing | A prison | Four jailers with wards. Free him of them, or draw him out |
| 700 | ManyFacedKing | A garden | Four of him; only the true one marks the ground |
| 800 | StormKing | By the sea | A wind round the shore throws whom it finds |
| 900 | LanternKing | Over lava | All burns but where his lantern shines; below half the fire closes in |
| 1,000 | FirstKing | His palace | Quake and wave, then the flood, the light, the hand |

## What others see

A hero's floor stands in its status window, in the window that shows its equipment, and in the website's rankings. Of two on one floor the first there stands higher. Nothing announces a floor or a win.

## Want

"I am on floor 214." Everybody understands it, and tomorrow it can be 217. Nobody can buy a floor or be carried. A floor that stops a hero says why: I can do better, or I must grow first.

## Weak

- No person has climbed it yet: scripts played ten floors and the ten kings.
