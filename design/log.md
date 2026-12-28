# What changed

Newest first: the date, what changed for a player, and why. It tells what was known then. It does not decide what is right now.

## 2026-12-28: Ratlings and fire spirits gather in camps and leave burning ground

- Replaced 188 scattered ratling and fire spirit packs across Phoenix Castle with 20 landmark camps (10 ratling camps from `east_glade` through the autumn wood to `overrun_village`; 10 fire spirit camps across the southern wooden bridge from `bridge_glade` to `elf_corner`), all at least 40 free cells apart (44+ cells across all 33 Phoenix Castle camps) with the central meadow and southern bridge left clear.
- Gave both kinds lingering multi-pulse fire marks (`times = 3..4`, burning once a second): ratling aides lay an 8-pace burning trail, Fire Rats add a 2-pace melee ember circle, eidolon aides scorch a 5-pace cone ahead, Fire Spirit Elites ignite a 2-to-6-pace burning ring beside the cone, and Rat King, Blue Elf, Eidolon King and Elf King carry matching fire blows. Raised camp life (~2.6x original) and softened plain melee bite (`38-42` / `42-46`) while keeping `exp` untouched.
- Proved in headless live runs: Pathfinding from Phoenix Castle reaches `east_glade` (`[377, 265]`) and crosses the southern bridge to `bridge_glade` (`[646, 670]`) at 100% life. Across all 9 non-boss camps of each ground in shop gear with no potions, Trojan cleared 9/9 ratlings (7.1-22.5 s, 22-93% life) and 9/9 fire spirits (6.6-23.9 s, 39-99% life), Fire Taoist cleared 7/9 ratlings (7.1-24.1 s, 66-100% life) and 7/9 fire spirits (12.5-28.3 s, 50-96% life) — fixing the old fire taoist deaths at 42 — and Archer cleared 2/9 and 1/9 (2 fell per ground; the rest still fighting at 42 s under the `fight` script's close-range bow penalty). Plain blows alone died in 4.2-7.4 s in every class.
- Verified painted-map placements (`phoenix_bigmap`, `east_glade`, `overrun_village`, `bridge_glade`, `twin_ponds`, `elf_corner`) and live burning marks (Scorching Trail, Cinder Cone, Ring of Fire).
- The independent review verified all 20 camps' spacing and walkability, inspected headless screenshots and multi-pulse fire frames (8-pace burning line and simultaneous burning ring + fan), confirmed unhurt Pathfinding to both grounds, and ran live fights (including a real rank-1 level-37 taoist with `Thunder` and `Pervade` clearing `east_glade` in 26.5 s with 27% life left).
- Joined with "Every boss has a trick": the four keep their burning marks and what a mark takes, but mark a third less often, strike 40% weaker by hand and reach 2 to 3 paces, as all bosses do. With 99 points for the tree, scripts of all classes won 27 of 32 camp fights on flat ground and 41 of 64 against the four. In the table of `camps.md` heroes still had 200 points.
- Not checked in live play: killing `blue_elf`, `elf_king`, `rat_king`, or `eidolon_king` to zero life; archer kiting at 8+ paces; a person.

## 2026-12-28: No necklace for nothing

- The CrystalNecklace of level 45 cost 23,000 silver and did nothing more than the one of 37. Necklaces now give a little more defense, and each one that a shop sells is better than the last.
- All 1,700 pieces were read as the game reads them: each class finds each piece in a shop at most 22 levels apart up to 121, none is weaker than the one before it, and all have their names in both languages. Two bracelets, of 115 and 117, are still equal.
- Not checked: how anything looks when worn.

## 2026-12-28: Every boss has a trick

- Bosses and kings only walked up and struck. Nobody could dodge, so the stronger number won: no class could beat the boss of level 15, and only the ninja those of 25 and 35. Later ones took up to over a minute of standing there.
- Now each kind has two blows that it shows on the ground first: apes leap on where you stood, sand monsters pull you into their fan, snakes leave poison, bandits throw nets. A hit costs a tenth to a quarter of a life, more of an archer's. Their plain blows are 40% weaker and reach 3 paces instead of 9, so distance counts again, but their circles come 10 paces far. The bosses up to level 45 have less life.
- Played with scripts: 8 classes against 14 bosses and 2 kings of their level, alone, in shop gear, without potions. Who never leaves a mark dies in 60 of 64 fights. Who dodges wins 109 of 128.
- Not checked: how the marks look on these monsters and in their places, and a person.

## 2026-12-28: The taoist keeps up

- A young taoist had mana for ten spells, then stood there and struck with her sword. She killed 14 to 28 monsters a minute, where others killed 20 to 97, and the water taoist stayed at 10 for life. Now Thunder is twice as strong against monsters, and one that dies by it gives back 10% of her mana. So a good last blow keeps her going.
- Played with scripts, 40 seconds each, against three plain monsters of the hero's level, before and after. Level 7: 14, now 38. Level 22: 26, now 56. Level 32: 8, now 25. Fire of 47: 26, now 46. Water of 62: 10, now 23. The tower's floors fall sooner to her too: fire wins floor 30 in 26 seconds, water in 44.
- Between heroes nothing changed.
- Not checked: a person. The ninja still kills twice as many as the middle.

## 2026-12-28: A duel leaves time to answer

- Ninja, trojan and fire taoist killed an equal who stood still in 6 to 7 seconds. That is no time to see what comes and answer it. Now heroes take a quarter off each other's blows and spells: the quickest classes need 7 to 9 seconds, warrior and monk 12. Monsters and hunting are as before.
- One LifePotion gave a whole life back in 5 seconds, so who carried one won. In a fight with another hero, the arena too, a potion now gives at most 30% of a life, and its tip says so.
- Measured with scripts at level 70: every class for 12 seconds on a hero that stands still, and each class against each before and after. A LifePotion drunk at 200 life ends at 1,365 alone and at 613 in a duel.
- Not solved: fire taoist and pirate still beat an archer in 5 to 6 seconds. Not checked: persons, who move better than scripts.

## 2026-12-28: A new weapon is worth saving for

- A full set of gear cost near 3% of the silver that a hero earned meanwhile, so from level 10 on silver meant nothing. Now each piece costs a share of what the five levels before it bring: 7% for a weapon in one hand, 14% for two hands or a bow, 10% for armor, 5.5% for the rest. At level 50 a blade costs 40,000 instead of 5,920, at 100 350,000 instead of 45,000. All of it together takes a quarter to two fifths, by class.
- A newcomer notices little: the things for level 10 cost less than before, a whole set for level 15 costs 6,000 of near 30,000 earned. From level 20 on a new weapon is something to look forward to. Rich players still have what they had.
- Worked out from what each ground pays and what each level needs, for every class from 1 to 121. No price falls as the level rises.
- A shop buys gear from level 10 on back for a twentieth instead of a third. That is near what the old gear in a bag sold for before, so nobody gets rich overnight.
- Not checked: how it feels, a person.

## 2026-12-28: Company pays

- A team shared a kill's experience and its cost, so hunting with a friend was never better than hunting alone. Now those who fight near each other each get more: 10% with one friend, 15, 20 and 25% with two, three and four. A line says so whenever somebody joins.
- Who wants to hunt alone loses nothing. Old friends have a reason to call each other. A second account that only stands there brings nothing, even with monsters at it, and one that a script lets fight brings a tenth.
- Played before and after with ninjas of 72 on a kill worth 890: alone 890 both times. Two who fight got 445 each, now 489. Three got 296, now 341. With one who only stands there 445 each, both times.
- Who heals one who fights counts as fighting too. Read, not played.
- Flowers, gifts and nobility were read through, not played: each hero has one free gift a day from level 50, and titles give no power. Nothing there needed a change.
- Not checked: four and five heroes, a person.

## 2026-12-28: The pirate prepares, then shoots

- A Black Spot let EagleEye fire without a wait for 8 to 12 seconds, so one key won. Now a shot uses the spot up: one spot, one free shot. Kraken's Revenge on three enemies gives three.
- GaleBomb throws enemies to the pirate's own keg if it stands within 10 paces of them, else away as before. It no longer blows the keg up itself, nor does Kraken's Revenge. So the class's best moment is now three keys: keg, bomb, shot.
- ScurvyBomb is gone, and its points come back. T is empty in every class now, and all play with six keys.
- An old pirate finds the known chain, but must feed it. A new one learns it from the first Black Spot. Who only pressed Q loses most.
- Played before and after at level 115. Kraken's Revenge on three bosses, then Q whenever it was ready: 16 shots in 12 seconds before, 6 now. Three bats 5 paces beyond the keg: the bomb threw them past it and the keg was spent, now it laid them at the keg and the shot struck each for 1,344 to 1,419. A hero who stood still lost 187% of its life in 12 seconds, now 159%.
- Alone against a whole camp of level 32 without the ultimate, passives taken, five of six scripts won in 29 to 36 seconds.
- Every class then beat on a trojan who stood still, at levels 70 and 115: `systems/fighting.md` has the times and what they should be.
- Not checked: a good player's chain, how the throw to the keg looks, a person.

## 2026-12-28: Old skills in plain words

- Eighteen skills that work by themselves were written in the old game's words: "Passive skill. Must have a sword equipped. Grants you a 40% chance to cause …". Now they read as all other skills do: "Passive. With a sword: your blows have …". Two said "a 1/3 chance against players", where it is a third of the chance on monsters. Perseverance spoke of BP, which this game does not have.
- The conductress offered a portal to Ape Mountain. The place behind it is called Ape City everywhere else.
- In Turkish, the player you trade with was "the target", a window's button said bank where the thing is a warehouse, and rüzgâr was written in two ways.
- A script held both languages side by side: no line is missing in one, and the numbers they fill in are the same. All lines but the names of the 3,700 items and the monsters were then read by eye.
- Not checked: whether each line fits its window, a person whose first language is Turkish.

## 2026-12-28: The arena pays for wins, not for friends

- One fight a day was enough for a whole day's honor, 15,000 for the first of two. Now each win earns a fifth of what the rank pays, up to five wins a day. A line after the fight says how many it is.
- Two friends could give each other wins without end. Now only two wins a day over the same account move points or earn honor. A line tells both when a fight did not count.
- A call to the arena was a door out of a lost fight: whoever was being beaten accepted, was gone at once, and came home protected. Now the arena waits until 10 seconds have passed without a blow between that hero and another. If that takes longer than the call, the match is off and nobody loses a point, or a friend of the rival could win it by striking.
- The arena's day ends at midnight in Istanbul as every other day of the game, not at three in the night.
- Played before and after with three ninjas of level 80. One gave up four times in a row: 16, 15, 13 and 12 points before; 16, 15 and nothing now. A struck one took the call and was gone after 0.2 seconds, now after 10.4.
- A friend of the rival struck the called one every 8 seconds: the match was called off after 30. A team with one member just struck, or dead, stayed out too.
- Not checked: a whole team fight, how the lines look on the screen, a person.

## Older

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
