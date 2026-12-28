# What changed

Newest first: the date, what changed for a player, and why. It tells what was known then. It does not decide what is right now.

## 2026-12-28: A ban works at once

- A banned player kept playing until the next login, and a new or former game master too kept the old powers. Now the server looks every five seconds. The banned one is told and gone, for the others the server at once does, or no longer does, what they ask.
- A script was banned while it played: gone after 3.5 seconds, before it was still there after 12. A new game master sees the tools at the next login.

## 2026-12-28: One question at a time

- A script could put a question on somebody's screen five times a second for as long as it liked, by asking two players in turn or by making its team anew. Now who asked a player to trade, team up or marry, and heard no yes, can ask the same player the same again after 30 seconds. Friends who trade several times in a row wait for nothing.
- A script did so for ten seconds. The one it pestered saw 50 trade requests and 50 invitations before, and one of each now. Two friends then traded twice at once.
- Not checked: marriage, a hundred accounts that ask once each.

## 2026-12-28: A red name is fair game, and guards know a black one

- Everybody begins in Capture, the mode that strikes blue, red and black names. But whoever struck a red one with it turned blue, earned 10 points for the kill and had the guards after them. Now only a white name is innocent. Who killed three may be hunted by everybody, at no cost.
- Black names walked through the city gates, for guards went only for blue ones. The page said otherwise. Now guards go for a black name on sight, and it wakes in jail.
- A newcomer is safe in Twin City as before. An old player finds the guards they remember. A killer must think before the tenth kill of an evening: the portals between the maps have guards too.
- Played before and after: a trojan of 90 in Capture killed a red name; the name turned blue and got 10 points, now nothing. A white, a red and a black name of 70 stood by the road guards of Phoenix Castle for 21 seconds: the black one is in jail after 4 seconds, before it was let be. The two others stayed unhurt.
- Not checked: a black name that fights the guards, a person.

## 2026-12-28: Pulling the plug saves nobody

- Whoever was losing to another hero could pull the plug and be gone. A black name escaped jail so. Now a hero stays in the world until 10 seconds after the last blow between it and another hero, as a blue name already stayed until it faded. Fights with monsters, in the arena and in jail let go at once.
- A new connection also washed off poison, stuns and bleeding, and made the next blow ready. Now a hero comes back as it left: what was cast on it went on, and poison bites from where it stopped. Its own buffs stay too, so a short break of the line no longer costs an honest player the ultimate.
- Played before and after with two ninjas and trojans of level 80. A poisoned trojan signed in again: the poison was gone, now it is still there. A black name was struck to a third of its life and cut its line: a second later nobody saw it, now it was killed and woke in jail.
- Not checked: a real client's way back in, a person.

## 2026-12-28: Nobody jumps faster than a player

- A changed client could jump three times as fast as ours: the server asked only 0.4 seconds for a jump that takes a player 1.3. In a fight nobody could hit or catch such a cheat. Now a jump costs its whole time in the air. A dash that breaks one off gives the rest back.
- Who plays honestly notices nothing. Two of the longest jumps may still arrive at once, as after a short stop of the connection.
- A script jumped 12 seconds, 16 cells each time. Asking every 0.42 s: 36 cells a second before, 14 now, no faster than our client (12) but for what it saved by standing. Jumps at our client's own pace, long, short, slanted and cut half way: never put back, before or now.
- The review broke the first try: a jump of 16 cells cut one cell beside its start gave all its time back, so a script glided 30 cells a second. Now what is given back is by the ground covered, and the same script makes 15, less what it saved.
- Not checked: our own client on a bad line.

## 2026-12-28: Find the right Desert City shop at a glance

- Three pairs of keepers shared names. Their names overhead now include the same gear levels as Pathfinding. A newcomer can pick a shop on arrival, a returning player still knows the keeper, a regular saves a wrong click and a veteran can go straight to the higher shelves. A bot gains no new prices or goods.
- GM screenshots in English and Turkish showed both blacksmiths (65–95 and 105–121), armorers (67–100 and 102–120) and storekeepers (65–97 and 105–120). All 22 lists had positive prices and no repeated item within a shop. No purchases or human timing checked.

## 2026-12-28: Keep your stall when you click next door

- A seller could open the neighbour’s stall, lose the selling controls and shut down their own business by closing the neighbour’s window. Now the seller must stop vending first. A hidden stall window also stays hidden when its contents change.
- A newcomer can try a flag safely. A returning trader and a regular with forty minutes keep their prices and their place. A rich merchant loses the convenience of browsing while seated. The server applies the same rule to scripted clicks.
- Two scripted sellers sat at flags 1 and 2. Clicking 1 from 2 used to show the other seller’s goods. Now booth 2 keeps its controls. A second run hid the window and requested fresh booth data. Only the reopen and quit buttons stayed up. No actual sale or human play checked.

## 2026-12-28: The archer shoots farther with a bow and plays on six keys

- A bow now scales with distance: full damage from 8 paces on, about two thirds (67%) beside the enemy. For 1 second after landing a jump she shoots as from near, so StarArrow and Snare win real distance rather than jump spam.
- Fly moves from T to F and no longer allows jumping in the air. Plain melee blows still cannot reach her, while monsters' marked blows now target and hit her in the air.
- FreezingArrow is gone from `skills.toml`, `tree.toml` (PoisonousArrows now links from ScatterFire), and both language files.
- With knives: Tumble moves to E, DaggerStorm moves to F and drops only two knives in its middle when cast instead of wiping out all 6 placed knives on every hit. T is empty for both bow and knives.
- Played in live scripted tests: bow six-key hotbar (`Q`/`W`/`E`/`R`/`D`/`F`, `T` empty), jumping refused while flying, BanditMessenger marked blow hitting a flying archer, 7-bandit camp (`old_stump`) cleared in 22.9 s with 61% life left, and 1v1 duel showing RapidFire dealing full damage at 8 paces and ~two thirds at 1 pace.
- Not checked: knife Recall/DaggerStorm in live play (verified in code), post-jump penalty in a duel, tower floors, a person. (The automated reviewer subagent stopped on a TLS handshake timeout before finishing.)

## 2026-12-28: Bird Island, and field bosses' experience

- Bird Island holds up. All six keepers (Conductress, Pharmacist, Blacksmith, Armorer, Storekeeper, Warehouseman) stand in fitting places and open the right windows, the big map and Pathfinding lists read cleanly in English and Turkish, and heroes walked between the Twin City portal, Bird Island city, Birdman ground (87) and HawkKing ground (92) unhurt.
- `hawk_king_elite` was the only elite monster whose name did not match its base kind ("Hawk" / "Doğan" beside "HawkKing" / "DoğanKral"). It is now "HawkKing" / "DoğanKral" in both languages.
- Bird Island's field bosses (`bird_king` at 52,832 and `silver_hawk` at 55,152) — and all other field bosses from level 3 to 95 — still paid their full life as experience for one kill of the daily pool, up to 2.5 times a summoned king (`bat_king` was already 22,000). All field bosses now sit on the same scale as the summoned kings (`2,500` at level 3 up to `20,700` at level 95).
- The review verified `hawk_king_elite` in English and Turkish, all six keepers, both Bird Island bosses, and portal/hunting paths unhurt, and caught the five Twin City field bosses (level 3 to 25) that still had `exp = life` (now aligned too).
- Not checked: fighting Birdmen and HawkKings in level-appropriate shop gear across all classes, a person.

## 2026-12-28: The warrior parries with ShieldBlock and gathers with Challenge

- ShieldBlock is now a timed parry: any blow in its first half second is stopped whole. Against a monster's marked blow or a hero's skill, Dash comes off cooldown at once, lights up in brass, and stuns its target for 2 seconds; a plain blow is stopped without empowering Dash. Waiting past the half second lets skills land normally.
- Challenge moves from T to D and calls all monsters within 8 paces at once, reducing their damage against everybody (the warrior included) by 40-80% for 4 seconds. Against players it stays on one target.
- Roar moves from D to F, sharing F with ShieldWall (as Dash shares Q and ShieldBlock shares W); T is empty. With Perseverance, the warrior chooses before a fight which skill sits on each shared key.
- Played alone in two 7-bandit camps (old_stump and west_shore): cleared all 7 in 15.6 s (57% life) with D/W/E/Q and 15.0 s (70% life) with E/Q. In 1v1 PK duels: a timed ShieldBlock stopped FastBlade whole (0 damage), reset Dash from cooldown with a brass outline, and the empowered Dash knocked back and stunned the attacker for 2 seconds; waiting 800 ms past the half second let FastBlade hit normally without lighting Dash.
- The review verified plain-blow parry (0 damage, no Dash glow), skill parry with Dash cooldown reset and 2 s stun, AoE monster Challenge within 8 paces, single-target player Challenge (FastBlade dropped from 711 to 109 at rank 5), and caught three stale `hurt_hero` call sites in `tests.rs` (fixed).
- Not checked: monster marked-blow parry in live camp play (verified in code), ShieldWall behind-the-wall counter in a duel, tower floors, a person.

## Older

- 2026-12-28: Trade requests end after 30 seconds or when their asker turns to another, for a Yes could answer a deal long gone.
- 2026-12-28: Marriage proposals wait in the order they came, so Yes always answers the name on the screen.
- 2026-12-28: A team's leader can invite four friends at once; before, each new invitation replaced the last, and only the last invited could join.
- 2026-12-28: Mystic Castle has a free way through: its robbers camp in the side rooms, 76 in place of 109, and are called robbers in both languages.
- 2026-12-28: The ninja steps through an enemy, wounds it with her next Q and steps back to her shadow; before, every blow had a lucky 30% to take 10-18% of its life, which felled camps alone.
- 2026-12-28: The first thirty tower floors opened at level 40, three a day. Every tenth floor gives +10 life and +1 attack. A loss lets you try again after six seconds.
- 2026-12-28: Pathfinding skirts packs when the detour is short and finds a safe way again after a hit or a blocked ride. The road to Ape City crosses 12 packs instead of 34.
- 2026-12-28: From level 37 up monsters now have 1.8x life and half bite, taoists have more mana, experience is decoupled from life (850-920 plain, 22,000 bat king), and the tower moved to the front of `next.md`.
- 2026-12-28: The water taoist's HealingRain and Tide leave water on the ground that conducts Thunder (60%) and heals friends; Pray wards the living, keys are Q/W/E/R/D/F with T empty.
- 2026-12-28: Phoenix Castle holds up; Pathfinding now stops 30 cells before hostile grounds (12 for shy animals) so idle heroes arrive unhurt.
- 2026-12-28: Thirteen bandit camps by the black lake replaced 238 scattered bandits. Leaders cast nets before lightning and the camp returns 90 seconds after the last falls.
- 2026-12-28: The monk kicks one enemy into others, frees nearby teammates with Serenity and shackles fallen heroes automatically.
- 2026-12-28: Pathfinding leads to the keepers for Market, Arena and Jail. Tiger Cave has its own name and counts thieves before greeting the hero.
- 2026-12-28: The fire taoist plays with six keys, and Volcano feeds flames that the other spells eat; what belongs to the young is given back at the promotion, and all ultimates of a hero wait together.
- 2026-12-28: Three thieves a day hide in Tiger Cave with stolen saddles, one for each account; a chase of half a minute gives a steed worth 10 lineage, a second reason to come tomorrow.
- 2026-12-28: The first rank is reached within the first evening: levels to 40 cost less, for level 15 alone took 540 kills; a new hero has 10 potions, and an archer 200 arrows.
- 2026-12-28: A captain in Twin City sends the new hero to the monsters of his level, one after another, for nobody knew where to go.
- 2026-12-28: Monsters up to level 32 bite with 28 to 62% of their old strength, for in shop gear the game was a wall after the pheasants; classes take turns with other work.
- 2026-12-28: A new hero wakes among pheasants that fight only who struck them, with 10 points and 3 more each level, all 175 at level 56; before, it woke on an empty square and a taoist was dead in 36 seconds.
- 2026-12-28: The fire taoist's spells leave flames, one of each spell, and FireMeteor and HeavenBlade eat them; an old flame must pay less than a fresh one, or eating late is always best.
- 2026-12-28: Each class page says how the class should play, with six keys and one idea of its own; T goes, and classes are built one at a time.
- 2026-12-27: Each class says in one line how it plays, and names take only Latin letters that nobody can mistake for another's; monks, ninjas and pirates start with a blade, as their own weapons begin at level 5.
- 2026-12-27: On a marked blow's ground a wave runs from its source to its rim and arrives as it strikes, so you see when, not only where.
- 2026-12-27: The messenger's lightning marks the ground first, so one who watches can step out of it.
- 2026-12-27: Long passwords work in the game as on the website, a typed one stays when the server is busy, and the login panel's words no longer cover each other.
- 2026-12-27: Monsters can stand in camps, which attack, go home, heal and return as one, with one leash from the camp's rim.
- 2026-12-27: A day's hunting has an end: from level 40, 300 kills a day pay and up to 900 wait, shared by an account's heroes; a team pays one kill together.
- 2026-12-27: The design can now grow by itself: a page for each system and class, agents who judge as five players, and a chase after saddle thieves in place of killing for a rare saddle.
- 2026-12-27: The first direction: growth has a daily limit (300 paid kills, up to 3 days wait), camps stand apart and fight as one, a hero can take in only so much a day, a tower of 1,000 floors at 3 a day.
