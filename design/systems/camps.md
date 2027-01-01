# Hunting grounds and camps

## The feeling

You leave the road. Behind the trees you see a camp: seven bandits. One of them is bigger, and one stands at the back with a staff. They did not see you yet. You look at the ground, choose a side and jump in. For almost a minute you are in a real fight. Then it is quiet. You drink a potion, and far away you see the next camp.

You do not walk through a field of monsters. You attack **a camp**, and the full camp fights you together.

## Now

**The bandits, ratlings and fire spirits of Phoenix Castle have camps. The other hunting grounds do not have them yet.** There, about 4,000 monsters still stand in groups. The next group is usually only 8 cells away. But monsters see 15-22 cells and hear 4 more. So all the groups join one fight: in Ape City, 277 monsters are connected with less than 20 cells between groups. A fight has no start and no end.

Monsters with the same `camp` in `data/spawns.toml` follow these rules:

| | |
|---|---|
| Wake up | All within half a second, when one of them sees you or takes a hit |
| Continue the fight | While a player who fought them is within 20 cells of the edge of the camp. After that, all go home and heal |
| Come back | All together, 90 seconds after the last one died. For a camp with a boss, 10 minutes. If you leave a fight, the dead monsters stay dead until then |
| Distance | 40 free cells to the next camp, or the game does not start. If there are walls between two camps, the file names the pair |

In the world editor, a camp has a frame, a name and a mark in the middle. Drag the mark to move the full camp. When you change the name, it changes for all its monsters.

### The bandits

There are thirteen camps around the black lake and south of it, with 5 to 8 bandits each. The land between them is empty. A full camp comes back 90 seconds after its last monster died. Pathfinding and the big map take you to the first camp.

When you travel to any hunting ground, you stop 30 cells before the first monsters and face them. They cannot see you or hear a jump from there. For pheasants and other shy animals, you stop at 12 cells. If you ask for the way again there, you walk to the monsters. The way goes around the area that other groups can see, if this is not much longer. This is the same on foot and on a steed.

| Camp | Who | Its place |
|---|---|---|
| north_shore | Aide, 5 | The open shore below the city. It is the first and the easiest |
| old_stump | Aide, messenger, 5 | By an old stump east of the lake |
| west_shore | Aide, messenger, 5 | Maple trees where the lake starts |
| reeds | Elite, 4 | Open grass by a clump of reeds |
| narrows | Aide, messenger, 5 | The narrow way between two lakes |
| dark_wood | 2 messengers, 5 | No leader, but lightning from two sides |
| isle_path | 8 | Many bandits, no leader |
| bay | The chief, messenger, 4 | The south shore. It comes back after 10 minutes and is for a team |
| maple_bay | Aide, messenger, 5 | Hidden under big maple trees |
| hollow | Aide, messenger, 5 | Under a cliff that closes the north and the west |
| pond | Elite, messenger, 4 | Beside a pond |
| far_wood | Aide, 2 messengers, 5 | The last forest in the south |
| clearing | Aide, messenger, 5 | A clearing at the far end of the lake |

### The ratlings

There are ten camps, from the autumn forest east of Phoenix Castle to the village that the ratlings took. Each has 5 to 8 ratlings and comes back after 90 seconds (the village boss after 600). The meadow in the middle, up to the southern bridge, is free. Pathfinding and the big map take you to `east_glade`.

| Camp | Who | Its place |
|---|---|---|
| east_glade | Aide, 5 | An open place east of the city gate. It is the first camp and has no messenger |
| river_bend | Aide, messenger, 5 | Red maples by the upper river bend |
| maple_hollow | Aide, messenger, 5 | An open place with red and gold maple trees around it |
| crimson_grove | Fire Rat, 4 | Autumn maples west of the bridge road |
| north_bank | 2 messengers, 5 | The high side of the river, with lightning from two sides |
| two_pines | Aide, messenger, 5 | Green pines east of the forest pond |
| burn_trail | 8 | Stony ground deep in the forest. A fast group without a leader |
| amber_wood | Fire Rat, messenger, 4 | Yellow maples on the road to the village |
| high_bank | Aide, 2 messengers, 5 | High bank above the south river bends |
| overrun_village | Blue Elf, messenger, 5 | The village at the far end. It comes back after 10 minutes |

### The fire spirits

There are ten camps, from the southern wooden bridge along the burning shore to the Elf King. Each has 5 to 8 fire spirits. When you cross the bridge, no monster sees you. The first camp, `bridge_glade`, is in front of you.

| Camp | Who | Its place |
|---|---|---|
| bridge_glade | Aide, 5 | An open place south of the wooden bridge, without a messenger |
| river_bluff | Aide, messenger, 5 | West along the turquoise river bluff |
| east_meadow | Aide, messenger, 5 | Open maple meadow east of the bridge |
| ash_bank | Elite, 4 | An open place east of the ponds. Here you meet the fire ring for the first time |
| twin_ponds | Aide, messenger, 5 | Between the two mossy ponds |
| ember_hollow | 2 messengers, 5 | Lower western pond; lightning from two sides |
| cinder_shore | Elite, messenger, 4 | Along the eastern river shore |
| far_cape | Aide, 2 messengers, 5 | Far northeastern maple cape |
| south_pond | 8 | A tight group next to the southern pond, without a leader |
| elf_corner | Elf King, messenger, 5 | The southern corner with maple trees around it. It comes back after 10 minutes |

### How hard they are

Scripts played these camps in shop gear, with full skills, without potions and with 42 seconds for each camp. This was before the changes of 2026-12-30:

| Ground | Level | Trojan won | Archer | Taoist | Death, if you only use normal attacks |
|---|---:|---:|---:|---:|---:|
| Bandits | 32 | 9 of 10 | 5 of 10 | 2 of 10 | 8-12 s |
| Ratlings | 37 | 9 of 9 | 2 of 9 | 7 of 9 | 4-7 s |
| Fire spirits | 42 | 9 of 9 | 1 of 9 | 7 of 9 | 4-7 s |

In most of the camps that they did not win, 1 to 3 enemies were left.

## Want

### A camp

- **A camp is one opponent.** It has 6-10 monsters: usually one aide who leads, one messenger at the back, and the others. Camps can be different: an elite in place of the aide, two messengers, or only small fast monsters.
- **It fights together.** When you attack one, all come. The full camp comes back about 90 seconds after its last monster died.
- **It stops.** If you pull it more than 20 cells away, it goes home and heals. You cannot pull out one monster at a time.
- **It takes 40-50 seconds** for a hero of the same level who moves and uses skills. If you only use normal attacks, you lose.
- **It has a place that you remember**: a ruin, a turn of the river, a low place between rocks. A player should be able to say "the camp at the broken bridge".
- **It has a way in.** Often there is a second, better way for a player who looks first.

### Between camps

- **40 free cells** from the edge of one camp to the edge of the next. Monsters see and hear up to 26 cells, and a normal screen shows 25. So while you fight one camp, you do not see or wake another. In a cave, walls could do this, but today monsters see through walls. So check it.
- The land between camps is empty on purpose. You jump two or three times, you rest, and you choose where to go.
- No monster can see the roads, doors and portals.
- Three or four camps make a round: when the last one is dead, the first one is back.

### A hunting ground

- Each ground has one kind of monster, as today, in the place that old players know.
- The level of the monsters grows with the distance from the city. The first camps are open and simple. The camps far away have more difficult ground and stronger groups.
- The boss stands at the far end. We do not place kings: each sixth dead aide brings one. So a round of camps leads to a king.
- There must be enough camps that a player finds a free one: about 10 for each kind, if there is space. If there is not, make fewer camps. Never make the distances smaller.
- The first birds (levels 1-15) are small open groups that teach the controls. They follow the rule for distances, not the rule for danger.

### Be careful

- Do not put camps on a grid, and do not use one shape again and again. Look at the painted map, and let the land decide.
- Do not change the painted maps, the cities or the market.
- Do not fill a place only because it is empty.

## Weak

- Only five or six players alone have enough space on the ground of the bandits, because each uses about three camps. Before the camps, there was space for more than twice as many. When many people play, check this first.
- The camps far from the city are only a little more difficult than the first ones.
