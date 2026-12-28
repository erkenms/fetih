# What changed

Newest first: the date, what changed for a player, and why. It tells what was known then. It does not decide what is right now.

## 2026-12-28: Ratlings and fire spirits gather in camps and leave burning ground

- Replaced 188 scattered ratling and fire spirit packs across Phoenix Castle with 20 landmark camps (10 ratling camps from `east_glade` through the autumn wood to `overrun_village`; 10 fire spirit camps across the southern wooden bridge from `bridge_glade` to `elf_corner`), all at least 40 free cells apart (44+ cells across all 33 Phoenix Castle camps) with the central meadow and southern bridge left clear.
- Gave both kinds lingering multi-pulse fire marks (`times = 3..4`, burning once a second): ratling aides lay an 8-pace burning trail, Fire Rats add a 2-pace melee ember circle, eidolon aides scorch a 5-pace cone ahead, Fire Spirit Elites ignite a 2-to-6-pace burning ring beside the cone, and Rat King, Blue Elf, Eidolon King and Elf King carry matching fire blows. Raised camp life (~2.6x original) and softened plain melee bite (`38-42` / `42-46`) while keeping `exp` untouched.
- Proved in headless live runs: Pathfinding from Phoenix Castle reaches `east_glade` (`[377, 265]`) and crosses the southern bridge to `bridge_glade` (`[646, 670]`) at 100% life. Across all 9 non-boss camps of each ground in shop gear with no potions, Trojan cleared 9/9 ratlings (7.1-22.5 s, 22-93% life) and 9/9 fire spirits (6.6-23.9 s, 39-99% life), Fire Taoist cleared 7/9 ratlings (7.1-24.1 s, 66-100% life) and 7/9 fire spirits (12.5-28.3 s, 50-96% life) — fixing the old fire taoist deaths at 42 — and Archer cleared 2/9 and 1/9 (2 fell per ground; the rest still fighting at 42 s under the `fight` script's close-range bow penalty). Plain blows alone died in 4.2-7.4 s in every class.
- Verified painted-map placements (`phoenix_bigmap`, `east_glade`, `overrun_village`, `bridge_glade`, `twin_ponds`, `elf_corner`) and live burning marks (Scorching Trail, Cinder Cone, Ring of Fire).
- The independent review verified all 20 camps' spacing and walkability, inspected headless screenshots and multi-pulse fire frames (8-pace burning line and simultaneous burning ring + fan), confirmed unhurt Pathfinding to both grounds, and ran live fights (including a real rank-1 level-37 taoist with `Thunder` and `Pervade` clearing `east_glade` in 26.5 s with 27% life left).
- Not checked in live play: killing `blue_elf`, `elf_king`, `rat_king`, or `eidolon_king` to zero life; archer kiting at 8+ paces; a person.

## 2026-12-28: The trojan heals from BloodDebt and plays on six keys

- BloodDebt now pays back part of the remembered HP as healing when it bursts: 20% of the HP lost during its 4 seconds for each enemy struck within 5 paces, up to the skill's share (50-90%). Paid among a camp it saves him; paid with nobody in range it deals nothing and heals nothing.
- Hercules and TwilightDance move from T to D; SpiritHealing is gone from `skills.toml`, `tree.toml`, and both language files (it was BloodDebt without the risk). T is empty both normally and during SuperCyclone.
- Played alone against 7 bandits (`old_stump`, level 40, Skilled preset): old trojan cleared in 11.2 s with 80% life left; new trojan cleared in 8.2 s with 89% life left on six keys (`Q`/`W`/`E`/`R`/`D`/`F`, `T` empty). Verified SuperCyclone switches `Q` to FatalCross and `D` to TwilightDance with `T` empty, and verified in a 1v1 PK duel that BloodDebt strikes an opponent who stays within 5 paces and heals the trojan.
- The review verified normal and SuperCyclone hotbars, English and Turkish tooltips, camp and duel BloodDebt behavior (including no burst if the caster dies before 4 s), and caught an ungrammatical Turkish suffix in BloodDebt's tooltip (fixed).
- Not checked in live play: opponent escaping > 5 paces before BloodDebt fires (0-target path verified in `pay_debt`), tower floors, a person.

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

## 2026-12-28: Trade requests end when the deal is off

- A newcomer has 30 seconds to answer, like a team invitation. A regular trader can still take as long as needed to check the goods. A repeat cannot hold the question open forever.
- Rose asked Rain to trade, then accepted Reed’s invitation. Before, Rain still saw a Yes button for a trade that could no longer open. Now it vanished while Rose and Reed traded.
- Not played through death, a map change or opening a booth.

## 2026-12-28: A second proposal waits

- A new hero can read the name before answering. Old friends and busy couples can trust Yes even at a crowded Matchmaker. Even a rich hero pays three meteors to undo a mistake. Repeating a proposal or asking to join the same team again cannot extend the 30 seconds.
- In Desert City, Reed proposed first, then Rain. Before, Rain replaced Reed on Rose’s screen. Now Reed stayed. Rose declined, then accepted, and the saved spouses were Rose and Rain.
- Not checked in play: blocked names or a proposal arriving during a trade.

## 2026-12-28: Invite the whole team

- A new hero has time to read the invitation. An old friend can gather the usual five before an evening hunt without waiting for each reply. Even a full-grown hero has four places to fill, so the leader gets four invitations at once. Sending the same one twice cannot keep a prompt open past 30 seconds.
- In Twin City four friends answered in reverse order. Before, only the last invited joined. Now all four did. In another round one friend declined between two who accepted, and both joined.
- The reviewer filled all five places too. In a separate round the first invitation expired despite a repeat, and the friend invited seven seconds later could still join.
- Marriage proposals and a crowded town remain unchecked in play.

## Older

- 2026-12-28: Desert City held up; Mystic Castle's robbers moved into side-room camps (76 from 109) so heroes walk the halls unhurt, and level-97 bandits became "Robber".

- 2026-12-28: The ninja plays on six keys (T empty), PoisonStar is gone, and ShadowStep comes out behind enemies to open a wound on her next Q before stepping back to her shadow.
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
