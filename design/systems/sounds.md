# Sounds and arrivals

What a player hears, and what a scroll shows on landing in a city.

## Now

**One ceiling.** The game measures each sound when it is first needed: its loudest 0.4 seconds, as the ear weighs them. No effect plays louder than -15 LUFS, the loudness of Volcano and Tornado, which were set by ear. Quieter sounds stay as they are. The old recordings differ by up to 25 decibels, and 10 sound about twice as loud.

What others cast is heard at a quarter of that. A new sound needs no number of its own, unless it should be quieter than the ceiling.

**What sounds.** Every skill of the original has the sound that the original gives it, and no other. Agents can't hear: never add a sound or change one by a guess.

| When | What is heard | From |
|---|---|---|
| A skill is cast, and where it lands | Its own two sounds, some have only one | `MagicEffect.ini` |
| A weapon is swung | Its own, up to 3% higher or lower each time | `ActionSound.ini` |
| A pistol is shot | `PreciseShot`, as it goes off | `ActionSound.ini`, 674.403 |
| An empty pistol is loaded again | `SpeedRldin`, once, as it is ready | `MagicEffect.ini`, the pirate's Adrenaline Rush |
| A blow lands | Nothing more | |
| A monster dies | Its cry, once for all that die together | `ActionSound.ini` |
| A skill of our own | Sounds of the original that fit it, chosen in `skill.rs`, `dress` | |

**Music.** Every map has a piece, each leveled across its whole length to -23 LUFS at a full slider, 8 decibels under the effects. Walking across a map does not start it anew.

| Piece | Where |
|---|---|
| `music` | Title, hero selection |
| `WeddingMarch` | Weddings |
| `music03`, then `Centralplains` | Twin City; halls |
| `Shore` | Twin City's fields, Star Land |
| `Land-loop` | Birth Village |
| `Jianan` | Market, houses, garden |
| `Mountain` | Ape City, Dragon Cave |
| `DeadorHealth` | Tiger Cave, dark and burning tower floors |
| `Snow` | Phoenix Castle, arena, icy tower floors |
| `Desert` | Desert City, Mystic Castle, Kylin Cave |
| `BigMap` | Bird Island, jail |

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
