# Hunting grounds and camps

## The feeling

You leave the road. Behind the trees you see a camp: seven bandits, one of them bigger, one at the back with a staff. They have not seen you. You look at the ground, choose a side, and jump in. For most of a minute you are in a real fight. Then it is quiet, you drink, and you see the next smoke far off.

You do not walk through a field of monsters. You attack **a camp**, and the camp fights you together.

## Now

**The bandits of Phoenix Castle have camps; all other grounds wait for theirs.** There, about 4,400 monsters stand in packs. The next pack is usually 8 free cells away, but monsters see 15-22 cells and hear 4 more. So the grounds melt together: in Ape City, 277 monsters are linked with less than 20 cells between packs. There is no beginning or end to a fight.

Monsters in `data/spawns.toml` that name the same `camp`:

- all attack, within half a second, when one of them sees or is hit by a hero;
- fight on while anyone who fought them is within 20 cells of the camp's rim: when one hero falls or runs, they turn on the next, or on anyone they see. With none left, all go home and heal;
- return all at one moment, some time after the last of them fell. Those that fell in a fight you left stay down until then, so you can't run in and out to kill the aide again and again;
- stand 40 free cells from the next camp, or the game does not start. A pair with walls between is named in the file.

In the world editor a camp has a frame, a name and a mark in its middle: drag it, and the whole camp moves. Its name is changed there for all of it.

### The bandits

Thirteen camps about the black lake and south of it, 5 to 8 bandits each. The land between is empty. A camp returns whole 90 seconds after its last one fell. Pathfinding, the captain and the big map lead to the first camp.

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

A script plays the test: `fight MS KEYS` steps out of marks 300 ms after it sees them and uses its skills in turn; without keys it only strikes. Heroes of level 32 in shop gear, their skills full, no potions, one fight in each of 10 camps (all but the chief's, the old stump and the west shore):

| | Trojan | Archer | Taoist |
|---|---|---|---|
| Camps cleared within 42 s | 9 | 5 | 2 |
| Seconds, when cleared | 12-28 | 19-35 | 16-17 |
| Life left, when cleared | 26-86% | 57-83% | 74-87% |
| Fell | 1 | 1 | 0 |

The others still fought after 42 seconds, with 1 to 3 enemies left.

Who only strikes falls in 8 to 12 seconds, in every class. The taoist is out of mana after five bandits: she needs one mana potion for the rest.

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
