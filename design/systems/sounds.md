# Sounds and arrivals

This page tells what you hear, and what you see when a scroll takes you to a city.

## Now

**One limit for loudness.** The game measures each sound when it needs it for the first time: the loudest 0.4 seconds, as the ear hears them. No effect is louder than -15 LUFS. This is the loudness of Volcano and Tornado, and we chose it by ear. Quieter sounds stay as they are. The old recordings are up to 25 decibels different, and 10 decibels sound about twice as loud.

You hear the skills of other players at a quarter of this. A new sound does not need its own number, unless it must be quieter than the limit.

**Which sounds.** Every skill of the original has its original sound, and no other. An AI agent cannot hear: it must never add or change a sound by guessing.

| When | What you hear | From |
|---|---|---|
| You cast a skill, and it lands | The two sounds of the skill. Some have only one | `MagicEffect.ini` |
| You swing a weapon | Its own sound, each time up to 3% higher or lower | `ActionSound.ini` |
| You shoot a pistol | `PreciseShot` | `ActionSound.ini`, 674.403 |
| A pistol is ready after loading | `SpeedRldin`, once | `MagicEffect.ini`, Adrenaline Rush of the pirate |
| A blow lands | No extra sound | |
| A monster dies | Its cry. If many die together, only one cry | `ActionSound.ini` |
| You cast a skill that is not in the original | Sounds of the original that fit, chosen in `skill.rs`, `dress` | |

**Music.** Every map has its music. Each piece has the same loudness, -23 LUFS at a full slider, 8 decibels below the effects. The music does not start again when you walk across a map.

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

**Arrivals.** When you use a city scroll, you see a flight. Portals and conductors do not show one. Each flight has one loud sound, within 2 decibels of the limit. The wind recordings start softly, so the game starts them just before their loudest part. You can move during all of this. At the end, you see the name of the city, also after a flight inside one map.

| City | What you see | What you hear | You see the ground after |
|---|---|---|---|
| Twin City | The side of a dragon | Its roar | 1.1 s |
| Desert City | Sand | The sand | 1.0 s |
| Phoenix Castle | Leaves in the sun | Wind | 1.1 s |
| Bird Island | Cloud and feathers | Birds | 1.2 s |
| Ape City | The ground breaks open | The breaking ground | 1.3 s. The cracks close at 1.8 s |

## Want

- You may use ten scrolls in one evening. An arrival is a short moment between two places. You should never wait for it.
- Loud sounds are for things that are rare or important: a new rank, a king, your own ultimate. Today, only the sounds with loud recordings are loud.

## Weak

- An ultimate is not louder than a main attack. For some classes, it is even quieter.
- Nobody listened to all of it yet. We measured the numbers, but we did not check them by ear.
