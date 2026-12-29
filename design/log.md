# What changed

Newest first: the date, what changed for a player, and why. It tells what was known then. It does not decide what is right now.

## 2026-12-29: Monsters leave gear

Hunting gave silver, experience and a rare meteor, and never a thing to look at. Now a monster can leave a refined, unique, elite or super piece of its own level, for any class, and a king always leaves one. `systems/gear.md` has the chances. We saw them fall with the chances raised for the test; how it feels over a real day is not known.

## 2026-12-29: Ready for a crowd

A crowd of 256 scripted heroes fought on one meadow, all in sight of each other: 99 of 100 answers came within 5 ms, for a processor and a half. `cargo run --release -p server --example crowd` repeats it. An address may now hold 256 connections in place of 8, since Turkish providers put many homes behind one.

A server told to stop warns the players for a minute, lets nobody new in, saves and ends. Their games come back to the choice of heroes by themselves.

The counter over the mana orb is the **hunting spirit**, and says so under the mouse. A common monster more than 10 levels below a hero neither pays nor costs. Thieves and twins stopped shouting. The website links to the game's downloads, and reads its rankings once a minute.

## 2026-12-29: The world stops explaining itself

The owner played, and found a phone game. Out went the captain who called to new heroes, all NPC bubbles, levels in shop names and over goods, portal names, the guards' chatter, minutes and rules in what NPCs say, floor and win lines, and the list of what waits tomorrow. The two boxes behind the inspect and broadcast buttons went too, and the inspect button stands left of the item bar. Guards no longer chase a black name that does nothing.

The tower became the Seal Tower, with a past, a keeper at the palace door, and gates in place of a keeper who appeared inside. All thousand floors exist by a rule. This page's rules changed with it: read "What this game is" in `README.md`.

## 2026-12-29: Count the arrows a bow can use

On floor 60 an archer spent 159 arrows. The quiver showed 100 at the start both with a single bundle and with four. It now adds every usable spare, keeping the bundle counts under the mouse.

A scripted archer saw 400 with three spare bundles and 300 with only those spares. Five shots across a reload took 301 to 296. Arrows above the hero’s level added nothing. We checked empty and five-digit counts, but did not offer arrows in a trade.

## 2026-12-29: A hunt for tomorrow at the last ground

A level 139 warrior cleared three tower floors and kept earning experience in Mystic Castle. On leaving, the game counted tomorrow’s paid kills but lost the hunting ground as soon as there was no higher prey. From level 102 it now names TombBat and Mystic Castle. Below that it still names the next prey and level.

At 40 minutes the last save showed 273 paid kills spent. A fresh trojan reached level 19 with eight deaths. These were scripted GM runs with shortcuts for travel, a preset warrior and a tower start at 60. We checked the exit in English and Turkish at 11, 101, 102 and 139. We did not play a second evening.

## 2026-12-29: Glacier fights wait at the far end without spawn aggro

On the compact glacier map, placing Hall 1 only 17 to 19 paces from `start` let fierce messengers and elites spot and attack an idle hero beside `TowerKeeper` within 8 to 15 seconds, while Hall 2 bled into Hall 1. Each glacier floor (61 to 70) is now a single arena at the far end of the ridge (`19,15` -> `46,40` descending, `44,45` -> `20,17` climbing, 27 to 28 paces away), and tower monster sight is capped at 16 so no pack wakes at the entrance.

A scripted level 47 trojan in shop gear (no tree points or potions) stood idle for 15 seconds at the entrance of all ten glacier floors (61 to 70) at full 1110/1110 HP, cleared floor 61 in 6.0 seconds (73% life left) with a jump rejected while active and accepted (`42,40`) after winning, and beat `SnakemanKing` on floor 70 in 38.6 seconds (21% life left).

## 2026-12-29: Glacier floors 61 to 70 with no jumping

Floors 61 to 70 alternate between climbing the glacier and descending from its summit. On slick ice, jumping gives way to running until the last enemy falls. Class dashes still work. The SnakemanKing waits at the summit on 70.

A level 47 trojan in shop gear without tree points or potions entered all ten floors safely. He cleared 61 in 24.4 seconds and 70 in 43.3, but fell when a SnowApe revived its twin on 65. Both languages showed the warning. In review, a level 139 trojan had a jump refused on 61 and cleared 65 and 70. We have yet to measure slower classes.

## 2026-12-29: Big-map names stay clear of the top-right controls

The big map (`Shift+M`) is drawn under the minimap, Walk/Run and Pathfinding buttons, so gate labels near a map's top-right corner — notably `Twin City` in Ape City and `Tiger Cave` in Phoenix Castle — could sit behind `Pathfinding`. Landmark placement now reserves the minimap frame, Walk/Run and Pathfinding rectangles and tries diagonal and HUD-edge fallbacks beside top-right marks so those labels remain readable.

A scripted GM opened `Shift+M` in Ape City (English, Turkish, and with the minimap hidden via `M`), Phoenix Castle, Twin City, Desert City and Bird Island at 1280×800 and 1024×768 and saw every gate and landmark label clear of the top-right controls. We did not test opening the Pathfinding dropdown over the big map.

## 2026-12-29: Fairer assassin PvP damage and fixed monster shares

Two server bugs skewed assassin damage: `BladeFlurry` never applied its 50% player cap and hit heroes for its full 240 to 360% monster share, while ranged throws (`MortalWound`, `ScatterFire`, `Tumble`) settled their blow before checking `monsters`, so `MortalWound` only dealt its 95 to 155% PvP share to monsters instead of 150 to 230%. `BladeFlurry` now uses `power = 30050` with `monsters = 240..360` so players actually take 50% (and `ChainLightning` splash onto nearby heroes scales down accordingly), ranged throws and `Tumble` now honor `monsters`, and `BlisteringWave` (90 to 130% vs players, 120 to 180% vs monsters) and `DaggerStorm` (40 to 60% vs players, 60 to 100% vs monsters) hit heroes less without changing hunting. English and Turkish tooltips show both shares.

In live two-client checks against a level 139 Warrior dummy, `BladeFlurry` dropped from 319 to 16 damage (shield block on 50% share), `BlisteringWave` from 143 to 94, `DaggerStorm` dealt 185 across 4 pulses, and `MortalWound` kept 112 against heroes while striking `TrainingBandit` at 230%. We verified tooltips in both languages and hunting in Twin City; we did not re-run the full 9-class shop-gear duel matrix across levels 40, 70 and 120.

## 2026-12-29: Music on every map, leveled across whole pieces

Twenty maps had boxed music areas that left 36 portals, landings and keepers (including every Job and Subclass master) in silence and restarted the same track mid-song whenever a hero crossed between rectangles; 22 maps — including all tower floors — had no music at all. Every map now carries a map-wide music fallback (with Twin City still separating its walls from its fields), tower mazes and burning crypts play `DeadorHealth` and blue ice crypts and the glacier play `Snow`. All twelve music pieces were measured across their full length with EBU R 128 and leveled to -23 LUFS at full slider (8 dB under the effects ceiling), preserving quiet openings while removing the 7 dB gap between the title, weddings and Bird Island.

We audited every map, portal, landing, revive and keeper in `data/maps.toml` and verified live client entry into Twin City, Job Center, Ape City's portal and tower floors 1, 31 and 51. Headless runs have no audio device, so loudness was verified by EBU R 128 measurements rather than by ear.

## 2026-12-29: A pirate's Q thrusts with the rapier up close

EagleEye now uses both of a pirate's weapons by distance: against an enemy within 2 paces while holding a rapier, Q is an immediate thrust of the rapier with steel animation, effects (`Rab_Est_att` and `Rab_Est_acc`) and sound (`WildSword.wav`), with the same damage and Black Spot reset. Farther away — or at a PowderKeg when holding a pistol — it fires the pistol as before. A pirate holding only a rapier can now cast Q too, walking up to 2 paces to thrust. Tooltips are updated in English and Turkish, and peers see the same close thrust.

A scripted pirate in Twin City cast Q on the TrainingBandit at 2 paces (captured the rapier thrust lunge and steel slash frames), at 6 paces (captured the pistol shot and smoke burst), chained D into two Q thrusts at 2 paces, and with a rapier alone walked from 5 paces to 2 paces to thrust. We did not test two clients observing each other or PvP peer impact playback live.

## 2026-12-29: Dark red crypts and closing rims for floors 51 to 60

The tower now reaches floor 60 across ten distinct routes in the two dark red crypts (`ice_crypt_5` and `ice_crypt_6`), each with wide open halls 33 to 39 paces apart so the next fight always shows on the small map. Once a hall's pack wakes, a ring of fire closes inward from 22 paces out in three steps — leaving a safe eye of 10, then 8, then 6 paces — and goes out as soon as the last enemy in that hall falls. Floors 51 to 59 layer it with shoves, frost, fallen fires, hooks, waves and twins, and floor 60 pits the hero against ThunderApeKing inside the closing rim.

A scripted level 46 trojan in shop gear (no tree points or potions) entered all ten floors and saw the first pack on the map, verified damage while standing in the rim, cleared floor 51 (6.3 and 12.5 seconds; rim went out cleanly after hall 1) and beat ThunderApeKing on floor 60 in 55.9 seconds with 53% life left, watching the ring tighten to 6 paces. We did not clear floors 52 to 59 or test other classes on 51 to 60.

## 2026-12-29: Complete shield stock across city armorers

Ape City's Armorer skipped the level 55 OctagonalShield (47, then 62 and 70), forcing a warrior hunting there to go back to Phoenix Castle. The same gap hit shields in the other cities: Twin City lacked the level 40 SoftShield, Desert City's first Armorer missed levels 70, 92 and 100, and Bird Island missed levels 85 and 110. Every city Armorer now sells every shield in its level range, and Desert City's second Armorer groups its two shields together.

A scripted warrior opened the Armorer in Ape City, Twin City, Desert City (first keeper) and Bird Island and saw the full shield line in order on the Warrior tab. We did not buy and equip each shield or check Desert City's second Armorer window directly.

## Older

- 2026-12-29: A last kill cancels the hall’s fire even when several blows are due together.
- 2026-12-29: A flame marks the fallen enemy while its fire threatens the hero.
- 2026-12-29: The Mount Officer gives the remaining bandit count and only sends a hero to Tiger Cave while a catch is left.
- 2026-12-29: The kings on floors 10, 20 and 30 wait in the first hall, 32 to 36 steps from the entrance.
- 2026-12-29: Floors 41 to 50 have distinct violet crypt routes with every fight 33 to 39 paces apart.
- 2026-12-29: The goodbye puts an unclaimed promotion ahead of future ranks.
- 2026-12-29: The team bonus message gives the most this team can earn and includes healers.
- 2026-12-29: TowerKeeper counts only remaining built floors, agreeing with the Quest window near the top.
- 2026-12-29: Monk follow-up blows after a throw and ninja wounds after stepping through hit harder against heroes, while assassin's MortalWound hits less in PvP.
- 2026-12-29: A taoist's spells, heals and shields now scale with her magic attack, wands gain magic attack, and tips show percents.
- 2026-12-29: A backsword’s magic attack now grows with its level so a taoist can keep up.
- 2026-12-29: RapidFire and ScatterFire hit harder. Archers cleared a pack in 17 seconds and a boss in 51 in scripted play.
- 2026-12-29: Warriors, ninjas, monks and pirates start with their own weapons so they can use their first skills at level 1. Older heroes keep their blades.
- 2026-12-29: Bosses and kings gain 60% life and matching experience per extra teammate who strikes them and can mark any nearby attacker. Tower fights stay solo.
- 2026-12-29: Below half life, kings, bosses and elites mark blows in pairs so the first dodge sets up the second. Scripts won 79 of 80 boss fights.
- 2026-12-29: Floors 41 to 50 add fires where enemies fall, so where you finish a fight matters. Level 40 scripts won in 11 to 70 seconds with their points spent.
- 2026-12-29: SuperCyclone grants its three replacement skills at its own level and refunds their tree points on login. Without them a trojan was weaker during his ultimate.
- 2026-12-29: An assassin's knives and a monk's Oblivion and TripleAttack are weaker: both cleared camps faster than all others.
- 2026-12-29: The tree near the archer sells life and attack in place of most accuracy.
- 2026-12-29: The tree near the monk sells life and attack in place of healing, and beads strike harder.
- 2026-12-29: Between heroes a skill heals and shields oneself a third as much, a friend half as much.
- 2026-12-29: A hero loses to one other at most a quarter of its life at once in full; the rest of a burst counts a third.
- 2026-12-29: Recalled knives cut the same enemy again for only a third.
- 2026-12-29: Dodge lets monsters' plain blows miss too, 60% at most.
- 2026-12-29: Every aide and elite has the trick of its kind.
- 2026-12-29: Monsters above level 46 have 1.1 to 1.8 times the life, as heroes' blows grow.
- 2026-12-29: The website's rankings list guilds by the week's kills, and a hero's page names its guild.
- 2026-12-29: No hero or guild can be named like the team or a keeper.
- 2026-12-29: The smith waits for level 50, and young heroes hear of the saddle bandits.
- 2026-12-29: The question before leaving names the next monster, rank and what opens next.
- 2026-12-29: The guild that hunts the most in a week wears its name in gold for the next.
- 2026-12-29: Random orders of two hostile clients in towns and at booths found one fault: a divorce could take meteors out of an open booth.
- 2026-12-29: The trader calls out the day's finest piece, and the market sells potions that heal.
- 2026-12-29: Heroes found guilds at the GuildDirector, invite friends, talk in a channel of their own and see who is on.
- 2026-12-29: The question before leaving says what waits tomorrow.
- 2026-12-29: From level 70 a lesson a day gives 500 study points for the subclasses; levels give none.
- 2026-12-29: ArtisanWind in the market works a meteor a day into worn gear and raises it to the hero's level for silver; what he touches is bound.
- 2026-12-29: A hero that another kills drops 10 to 30% of the silver it carries, from level 40; for ten minutes after it loses nothing more.
- 2026-12-29: Honor is paid with each of a day's first five wins, 1,000 to 3,000 by arena points, and buys 13 looks from the ArenaGuard.
- 2026-12-29: The CaravanTrader in the market sells 8 of 176 garments and weapon looks a day; each comes back after 22 days.
- 2026-12-29: The website ranks heroes by their highest tower floor too.
- 2026-12-29: Tower floors 31 to 40 stand on ice, and have twins that fall only together.
- 2026-12-29: The Quest window begins with what is left of the day, how much there will be tomorrow, and the way to each.
- 2026-12-28: The game measures each sound, none is louder than the loudest set by ear, and arrivals are short.
- 2026-12-28: Shop tabs called Others say Hair Dye or Fireworks, and RicePaper is no longer sold.
- 2026-12-28: Storekeepers show a dye on your own hair before you buy it.
- 2026-12-28: Gear in shops shows its level at the top left.
- 2026-12-28: The wheel turns a shop's pages under the pointer.
- 2026-12-28: A change of language keeps the shop's tab and goods.
- 2026-12-28: A click on an empty key rings its skills in gold in the tree.
- 2026-12-28: The tree shows which key a skill will use before it is learned.
- 2026-12-28: The skill bar does less work in each frame.
- 2026-12-28: The empty T slot is gone: the bar has six keys, and D and F follow R.
- 2026-12-28: Ratlings and fire spirits stand in 20 camps in place of 188 scattered packs, and leave ground that burns for some seconds.
- 2026-12-28: Necklaces now gain defense with each upgrade. Two bracelets at 115 and 117 still give the same benefit.
- 2026-12-28: Kings and bosses show two attacks before they hit. A marked hit costs roughly a tenth to a quarter of a life.
- 2026-12-28: Thunder hits monsters twice as hard and a kill with it gives back 10% mana.
- 2026-12-28: Heroes deal a quarter less damage to each other. A potion restores at most 30% of life in PvP.
- 2026-12-28: Gear prices from level 10 take a share of five levels of hunting income, from 5.5% for boots to 14% for a bow.
- 2026-12-28: Friends who fight together get 10 to 25% more experience. An idle teammate adds nothing.
- 2026-12-28: A shot consumes a Black Spot. GaleBomb pulls enemies to a nearby keg without setting it off. ScurvyBomb retired.
- 2026-12-28: Rewrote eighteen passive skills, clarified chances against players and corrected place names and Turkish terms.
- 2026-12-28: Five wins earn the day's arena honor, only two per opponent count, and a call waits for ten seconds out of PvP.
- 2026-12-28: A hero has 99 points for its tree in place of 200, so it has to choose, and Performer and Wrangler give far less; heroes who had spent more get all back.
- 2026-12-28: A ban or a new role counts within five seconds, also for a hero that is playing.
- 2026-12-28: Who asked a player to trade, team up or marry and heard no yes can ask the same player again only after 30 seconds.
- 2026-12-28: Only a white name is innocent: striking a red or black one costs nothing, and guards go for black names on sight.
- 2026-12-28: A hero stays in the world until 10 seconds after a blow between it and another hero, and comes back as it left, poison and all.
- 2026-12-28: A jump costs its whole time in the air, so a script can no longer cross the land three times as fast.
- 2026-12-28: The trojan plays with six keys; BloodDebt gives back 20% of the lost life for each enemy struck, up to 50-90%, and SpiritHealing is gone.
- 2026-12-28: Keepers of one name show the levels of their gear overhead, as in Pathfinding.
- 2026-12-28: A seller must stop vending before opening another's stall, for closing the neighbour's window shut down their own.
- 2026-12-28: A bow does two thirds beside its enemy and all from 8 paces on, and for a second after a jump as if near; the archer plays with six keys, and marked blows reach her in the air.
- 2026-12-28: Bird Island holds up. Field bosses pay as summoned kings do (2,500 to 20,700), for they had paid their whole life as experience.
- 2026-12-28: The warrior stops any blow in ShieldBlock's first half second, which readies a Dash that stuns, and Challenge calls all monsters within 8 paces; he plays with six keys.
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
