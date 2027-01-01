# The Seal Tower

Nobody could kill the old kings, because they always came back to life. So people closed each king on a floor with a seal and built the next floor on top. Now the seals break, and the lowest breaks first.

## In short

| | |
|---|---|
| Start | At level 40. The TowerKeeper stands at the palace door in Twin City, on the island in the north-east |
| Floors | 1,000. You always play the next floor that you did not win yet |
| Each day | 3 new floors, and up to 9 wait for you. So the full tower takes 11 months, for everybody |
| If you lose | It costs nothing. You can try again at once |
| Alone | Each hero has separate rooms |
| Length | 1-3 minutes for a floor |
| If you die | You stand up at the entrance after 6 seconds, and the floor starts again. It also starts again if you leave |
| The gate to the next floor | It is behind the last fight. It is closed while an enemy lives, or when you have no floors left for today |

## What a floor gives

> **The monsters on floor F have level 40 + F / 10.** Your own level does not matter.

| Floor | 1 | 100 | 200 | 300 | 500 | 700 | 1,000 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Level of its monsters | 40 | 50 | 60 | 70 | 90 | 110 | 140 |

| Floor that you win | You get |
|---|---|
| Every one | 0.03 of a level |
| Every 10th | 0.1 of a level, and +3 HP forever |
| Every 50th | Also +1 attack and +1 magic attack forever |
| All 1,000 floors | +300 HP, +20 attack |

A kill in the tower gives nothing.

## How a floor is made

A rule (`crates/data/src/tower.rs`) makes each floor from a room, a group of monsters and a twist. The floor is the same for every hero. Only the ten kings are made by hand.

| Part | |
|---|---|
| Room | One of 99 rooms, with one to three halls and two or three side ways. The look changes every five floors: dark rock, ice, lava. After a hundred floors, the rooms come again |
| Monsters | One or two of seventeen kinds. They are never the same as on the floor before |
| Every 10th floor | One of thirty strong enemies, alone in the last hall |
| Twist | A special rule for the floor. First there is one. From floor 61 there can be two together, and from floor 701 three. It is never the same as on the floor before |

`pack tower` made the rooms from parts of the old mazes and crypts. It wrote their halls and gates to `data/tower_rooms.toml`.

## Twists

Each twist is a mark on the ground that you can walk out of. So no class needs a special skill.

| Twist | From floor | What happens |
|---|---:|---|
| Embers | 11 | When an enemy dies, the ground around it burns for 3 paces. It starts a second later and burns 3 times |
| Twins | 16 | You must kill two enemies together. If one still lives, the other stands up again after 8 seconds |
| No jumping | 21 | Walk, or use your dash |
| The ward | 31 | One enemy carries a ward. You cannot hurt enemies within 6 paces of it. Kill this enemy, or pull the others away from it |
| The rim | 41 | Fire comes from 22 paces away toward the middle. The safe circle is 10 paces, then 8, then 6 |
| The light | 46 | Everything burns except one circle of 6 paces, and this circle moves |
| The chain | 51 | There is a burning line between two elites. Do not stand between them |
| The hand | 56 | A quarter of the hall burns, and then the next quarter, like the hand of a clock. Walk behind it |

## The sealed kings

| Floor | King | Place | The fight |
|---:|---|---|---|
| 100 | HollowKing | A mine | The dead enemies stand up again while the king lives |
| 200 | ElderBrother, YoungerBrother | Under the big tree | There is a chain between them. You must kill them together |
| 300 | DrownedKing | Water terraces | The flood covers one half of the cave, and then the other |
| 400 | WhiteKing | A glacier | You cannot jump. The ice breaks near the king, and then farther away |
| 500 | ThunderKing | A cave | Lightning strikes the place where you stood. Below 60% HP, the storm moves around the cave |
| 600 | ChainedKing | A prison | Four jailers with wards protect the king. Kill them, or pull the king away from them |
| 700 | ManyFacedKing | A garden | There are four kings, but only the real one marks the ground |
| 800 | StormKing | By the sea | A wind moves along the shore and throws you if it hits you |
| 900 | LanternKing | Over lava | Everything burns except the place where the lantern shines. Below half of the HP, the fire comes closer |
| 1,000 | FirstKing | The palace of the king | First an earthquake and a wave, then the flood, the light and the hand |

## What other players see

Other players can see your floor in your status window, in the window with your equipment, and in the rankings on the website. If two players are on the same floor, the first one there is higher. The game does not announce a floor or a win.

## Want

"I am on floor 214." Everybody understands this, and tomorrow it can be 217. Nobody can buy a floor, and no friend can win it for you. If a floor stops you, you know why: you must play better, or you must grow first.

## Weak

- No person climbed the tower yet. Scripts played ten floors and the ten kings.
