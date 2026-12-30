# Hunting grounds and camps

## The feeling

You leave the road. Behind the trees you see a camp: seven bandits, one of them bigger, one at the back with a staff. They have not seen you. You look at the ground, choose a side, and jump in. For most of a minute you are in a real fight. Then it is quiet, you drink, and you see the next smoke far off.

You do not walk through a field of monsters. You attack **a camp**, and the camp fights you together.

## Now

**The bandits, ratlings and fire spirits of Phoenix Castle have camps; all other grounds wait for theirs.** There, about 4,000 monsters still stand in packs. The next pack is usually 8 free cells away, but monsters see 15-22 cells and hear 4 more. So the grounds melt together: in Ape City, 277 monsters are linked with less than 20 cells between packs. There is no beginning or end to a fight.

Monsters in `data/spawns.toml` that name the same `camp`:

| | |
|---|---|
| Wake | All within half a second, when one sees or is hit by a hero |
| Fight on | While anyone who fought them is within 20 cells of the camp's rim; then all go home and heal |
| Return | All at once, 90 seconds after the last fell; 10 minutes for a boss's camp. Those that fell in a fight you left stay down until then |
| Stand | 40 free cells from the next camp, or the game does not start; a pair with walls between is named in the file |

In the world editor a camp has a frame, a name and a mark in its middle: drag it, and the whole camp moves. Its name is changed there for all of it.

### The bandits

Thirteen camps about the black lake and south of it, 5 to 8 bandits each. The land between is empty. A camp returns whole 90 seconds after its last one fell. Pathfinding and the big map lead to the first camp.

Every way to a ground, with camps or without, ends 30 cells before the first of its monsters, facing them. That is farther than they see, or hear a jump. Pheasants and other shy animals let the hero come to 12 cells. Who asks for the way again there walks up to the pack. Every way, on foot or on a steed, goes round what the packs beside it see, if that is not much longer.

| Camp | Who | Its place |
|---|---|---|
| north_shore | Aide, 5 | The open shore below the city, the first and simplest |
| old_stump | Aide, messenger, 5 | By an old stump east of the lake |
| west_shore | Aide, messenger, 5 | Maples where the lake begins |
| reeds | Elite, 4 | Open grass by a clump of reeds |
| narrows | Aide, messenger, 5 | The narrow way between two waters |
| dark_wood | 2 messengers, 5 | No leader, but lightning from two sides |
| isle_path | 8 | Many, with nobody to lead them |
| bay | The chief, messenger, 4 | The south shore; it returns after 10 minutes and is for a team |
| maple_bay | Aide, messenger, 5 | Hidden under great maples |
| hollow | Aide, messenger, 5 | Under a cliff that closes the north and west |
| pond | Elite, messenger, 4 | Beside a pond |
| far_wood | Aide, 2 messengers, 5 | The last wood in the south |
| clearing | Aide, messenger, 5 | A clearing at the far end of the lake |

### The ratlings

Ten camps through the autumn wood east of Phoenix Castle to the overrun village, 5 to 8 ratlings each, returning 90 seconds after the last falls (600 for the village boss). The central meadow to the southern bridge stays open. Pathfinding and the big map lead to `east_glade`.

| Camp | Who | Its place |
|---|---|---|
| east_glade | Aide, 5 | Open glade east of the city gate; first camp, no messenger |
| river_bend | Aide, messenger, 5 | Red maples by the upper river bend |
| maple_hollow | Aide, messenger, 5 | Clearing ringed by crimson and gold maples |
| crimson_grove | Fire Rat, 4 | Autumn maples west of the bridge road |
| north_bank | 2 messengers, 5 | High river bank; lightning from two sides |
| two_pines | Aide, messenger, 5 | Green pines east of the forest pond |
| burn_trail | 8 | Stony ground in the deeper wood; quick pack, no leader |
| amber_wood | Fire Rat, messenger, 4 | Yellow maples on the road to the village |
| high_bank | Aide, 2 messengers, 5 | High bank above the south river bends |
| overrun_village | Blue Elf, messenger, 5 | The thatched village at the far end; 10 min respawn |

### The fire spirits

Ten camps across the southern wooden bridge along the burning shore to the Elf King, 5 to 8 fire spirits each. Crossing the bridge lands clear of sight; `bridge_glade` waits ahead.

| Camp | Who | Its place |
|---|---|---|
| bridge_glade | Aide, 5 | Open glade south of the wooden bridge; no messenger |
| river_bluff | Aide, messenger, 5 | West along the turquoise river bluff |
| east_meadow | Aide, messenger, 5 | Open maple meadow east of the bridge |
| ash_bank | Elite, 4 | Clearing east of the ponds; introduces the fire ring |
| twin_ponds | Aide, messenger, 5 | Between the two mossy ponds |
| ember_hollow | 2 messengers, 5 | Lower western pond; lightning from two sides |
| cinder_shore | Elite, messenger, 4 | Along the eastern river shore |
| far_cape | Aide, 2 messengers, 5 | Far northeastern maple cape |
| south_pond | 8 | Dense pack beside the southern pond, no leader |
| elf_corner | Elf King, messenger, 5 | Southern corner ringed by maples; 10 min respawn |

### How hard they are

Scripted heroes in shop gear, skills full, no potions, 42 seconds a camp, before the rework of 2026-12-30:

| Ground | Level | Trojan cleared | Archer | Taoist | Who only strikes falls after |
|---|---:|---:|---:|---:|---:|
| Bandits | 32 | 9 of 10 | 5 of 10 | 2 of 10 | 8-12 s |
| Ratlings | 37 | 9 of 9 | 2 of 9 | 7 of 9 | 4-7 s |
| Fire spirits | 42 | 9 of 9 | 1 of 9 | 7 of 9 | 4-7 s |

The others mostly still fought with 1 to 3 enemies left.

## Want

### A camp

- **One opponent.** 6-10 monsters, usually one aide who leads, one messenger at the back, and the rest. Not every camp needs the same people: an elite in place of an aide, two messengers, a camp of only small quick ones.
- **It wakes together, and it falls together.** Attack one and all come. It returns whole, about 90 seconds after its last one fell.
- **It lets go.** Draw it more than 20 cells away and it goes home and heals. You cannot pull it apart one by one.
- **It takes 40-50 seconds** for a hero of its level who moves and uses skills. Plain blows alone lose.
- **It has a place.** A ruin, a bend of the river, a hollow between rocks. A player should be able to say "the camp at the broken bridge".
- **It has a way in,** and often a second, better one for who looks first.

### Between camps

- **40 free cells** from the rim of one camp to the rim of the next. The farthest eyes and ears reach 26, and a normal screen shows 25: while you fight one camp, you neither see nor wake another. In a cave, walls can do this work, but monsters notice through walls today, so check it.
- The land between is empty on purpose. Two or three jumps, a breath, the choice of where to go.
- Roads, doors and portals stay out of every monster's sight.
- Three or four camps make a round: when you finish the last, the first is back.

### A ground

- One kind of monster to a ground, as now, and in the land where old players know it.
- Levels climb with the way from the city. The first camps are open and simple; deeper ones have worse ground and better company.
- The boss keeps the far end. Kings are not placed: every sixth fallen aide brings one, so a round of camps leads to a king.
- Enough camps that players find a free one: about 10 for each kind, if the land holds them. If it does not, make fewer camps. Never make the gaps smaller.
- The first birds (levels 1-15) are small loose flocks that teach the hands. They follow the gaps, not the danger.

### Take care

- Do not lay camps on a grid or repeat one shape. Look at the painted map and let the land choose.
- Do not change the painted maps, the cities or the market.
- Do not fill an empty place because it is empty.

## Weak

- About five or six heroes alone fill the bandits' ground, for each walks a round of three camps or so. The scattered bandits fed more than twice as many. When many play, look here first.
- The camps grow little harder with the way.
