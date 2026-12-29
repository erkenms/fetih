# Sounds and arrivals

What a player hears, and what a scroll shows on landing in a city.

## Now

**One ceiling.** The game measures each sound when it is first needed: its loudest 0.4 seconds, as the ear weighs them. No effect plays louder than -15 LUFS, the loudness of Volcano and Tornado, which were set by ear. Quieter sounds stay as they are. The old recordings differ by up to 25 decibels, and 10 sound about twice as loud.

| The hero's own | Before | Now |
|---|---|---|
| EagleEye (pirate, Q) | -4 | -15 |
| HealingRain (water taoist, W) | -6 | -15 |
| RadiantPalm (monk, Q) | -11 | -15 |
| Volcano (fire taoist, R) | -16 | -16 |
| Thunder (taoist, Q), Dash (warrior, Q) | -20 | -20 |
| FastBlade (trojan, Q) | -23 | -23 |

What others cast is heard at a quarter of that. A new sound needs no number of its own, unless it should be quieter than the ceiling.

**Music.** Every map plays through a map-wide fallback, with Twin City keeping its city walls (`music03` into `Centralplains`) distinct from its fields (`Shore`). Portals, landings, keepers, houses and every tower floor (mazes and burning crypts on `DeadorHealth`, blue ice and the glacier on `Snow`) now have music, and walking across a single-theme map no longer restarts the piece at old rectangle borders.

Each of the twelve pieces is measured across its full length (EBU R 128) and leveled to -23 LUFS at a full music slider — 8 decibels under the effects ceiling — so quiet openings stay quiet while no map jumps out over another:

| Piece | Used in | Whole piece (LUFS) | At old gain | Now |
|---|---|---:|---:|---:|
| `music` | Title and hero selection | -12.6 | -20.6 | -23.0 |
| `WeddingMarch` | Weddings | -13.8 | -19.8 | -23.0 |
| `music03` | Twin City intro | -14.8 | -20.8 | -23.0 |
| `Land-loop` | Birth Village | -16.1 | -22.1 | -23.0 |
| `Jianan` | Market, houses, garden | -16.5 | -22.5 | -23.0 |
| `Mountain` | Ape City, Dragon Cave | -17.1 | -23.1 | -23.0 |
| `Shore` | Twin City fields, Star Land | -17.3 | -23.3 | -23.0 |
| `DeadorHealth` | Tiger Cave, mazes, burning crypts | -17.6 | -23.6 | -23.0 |
| `Centralplains` | Twin City, halls | -18.1 | -24.1 | -23.0 |
| `Snow` | Phoenix Castle, Arena, ice crypts, Glacier | -19.0 | -25.0 | -23.0 |
| `Desert` | Desert City, Mystic Castle, Kylin Cave | -19.7 | -25.7 | -23.0 |
| `BigMap` | Bird Island, Jail | -20.6 | -26.6 | -23.0 |

**Arrivals.** A city scroll shows a flight; portals and guides do not. Each has one loud voice, within 2 decibels of the ceiling. The winds are recorded with a soft beginning, so they come in just before their loudest part. The hero can move all the while. When the last of it has passed, the city's name comes up, also after a flight within one map.

| City | What passes | Voice | Ground lies open after |
|---|---|---|---|
| Twin City | A dragon's side | Its roar | 1.1 s |
| Desert City | Sand | The sand | 1.0 s |
| Phoenix Castle | Leaves in the sun | Wind | 1.1 s |
| Bird Island | Cloud and feathers | Birds | 1.2 s |
| Ape City | The ground breaks over a void | Its rumble | 1.3 s, and the cracks close by 1.8 |

## Want

- One evening has perhaps ten scrolls in it. An arrival is a breath between two places, never a wait.
- Loud is for what is rare or matters: a rank, a king, one's own ultimate. Today it is only for what was recorded loud.

## Weak

- An ultimate is no louder than a main strike, for some classes even quieter.
- Nobody has listened to the whole of it yet; the numbers are measured, not heard.
