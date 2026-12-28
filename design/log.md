# What changed

Newest first: the date, what changed for a player, and why. It tells what was known then. It does not decide what is right now.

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

## 2026-12-28: Desert City and Mystic Castle

- Desert City holds up. Its keepers stand at fitting places and open the right windows, and heroes of 67 to 82 walked to its four grounds and to the castle's door unhurt.
- Mystic Castle had no way on. Robbers stood in every hall and on every stair of its first two houses, and a trojan of 102 whom Pathfinding led to the tomb bats died among them. Now they camp in the side rooms, 76 of them in place of 109, and the halls between stay free. He arrives with all his life.
- The robbers of level 97 were called "Bandit", as those of 32, in both languages. Now "Robber". In Turkish the hill monsters' leaders had another name than their people.
- Played in the moved camps at 97, 35 seconds each: trojan 11 and 8 kills with 21 and 33% life left, archer 7 and 6 with 11 and 72%, fire taoist 4 with 74%. One trojan who began between two camps died; those packs stand farther apart now.
- The review walked it with three classes, there and back, all unhurt; before, trojan and archer both died. It felled enough aides to bring the robber king. The two western rooms are the hardest: their camps stand near each other.
- Not checked: the robber king's fight to its end, the bats' five houses, a person.

## 2026-12-28: The ninja goes through, and back

- Whom she steps through gets a wound from her next Q, and her Q lights up while it can. Then she steps back to her shadow. Before, every blow had a lucky 30% to take 10-18% of the enemy's life.
- That luck was too strong: a ninja of 60 alone felled a bandit camp with its king in 25 to 29 seconds, half her life left. Now she clears the camp, but the king fells her or outlasts 50 seconds, as he did a trojan. From a king the wound takes at most three blows.
- Her keys: Q, ToxicFog W, ShadowStep E (back 4 seconds sooner), FatalStrike R, ShadowClone D with katanas or MortalDrag D with a scythe, ShurikenVortex F. T is empty. PoisonStar is gone: who is poisoned by ToxicFog can't drink.
- ShadowStep stopped at the enemy it was aimed at. Now it comes out up to three cells behind.
- In a duel one step, Q and way back took about 500 of a trojan's 1,185 life before he answered. A trojan who waited at her shadow won. So the page's answer holds.
- A fault mended: a shadow that faded by itself left ShadowStep looking ready while it was not.
- The review found that the way back was lost without a word when E came right after another spell. Now it waits for the spell and then goes.
- Both ninjas of 60 won floor 10 of the tower in 17 and 23 seconds of fighting. The wound took 747 of its king's 4,242 life, not the 848 of a full share.
- ToxicFog needs up to 3 seconds to bite, so an enemy can still drink first.
- Not checked: the arena, the other floors, a real wall, a person.

## 2026-12-28: The first thirty floors of the tower

- A hero of level 40 now has a number: the floor of the tower it has won. The TowerKeeper in the middle of Twin City leads it to the next one, three new floors a day, up to nine wait. It climbs alone, in its own copy of a maze.
- Losing costs nothing: up again beside the keeper after 6 seconds instead of 23, and the floor begins anew. After a win the keeper comes to the winner, for the walk back to him was the dull part.
- Each floor shows one trick on the ground, from 11 on two, from 21 on more. Every tenth is a king alone, and pays +10 life and +1 attack for good.
- The floor stands in the status window and in the one that shows a hero's equipment. The keeper names the ten highest.
- Played with trojan, archer and fire taoist in shop gear of level 40 to 46, once or twice a floor and without potions. In the end all three won every floor. The archer needed two tries for floors 18 and 21, and ends floor 7 with almost no life, even after three enemies were taken from it. Common floors take 12 to 80 seconds of fighting, kings 30 to 80.
- Two faults of the first try: the king of floor 10 put three marks over one another and felled the trojan in 7 seconds, so kings have fewer and slower blows; and in three mazes the third hall was up to 220 cells away round a wall, now at most 60.
- The review found four things, now mended: a hero who asked for a floor again and again made the server read the maze from disk each time; a game master could edit a room as if it were the world; teammates in two rooms saw each other's dots; and a new hero had nine floors at once. It played the arena from inside the tower: both heroes come back beside the keeper.
- Not checked: a person, so nobody knows whether floor 9 bores; ten days in a row; the four other classes; an archer in the air.

## 2026-12-28: Ape City, and ways that go round monsters

- We looked at Ape City as a hero of 47 to 62: the six keepers, the big map, the lists, the shops and the ways. The shops sell gear from level 45 to 75, right for its grounds, and all stands where it should.
- The road from Twin City was the fault. Pathfinding took the shortest line, through 34 packs. A trojan of 47 came to the city with 772 to 800 of 990 life without ever stopping. Now every way in the game goes round what the packs see, where that is not much longer: here 12 packs, none nearer than 17 cells, for a quarter more cells. He arrives unhurt, on foot and on a steed.
- A hero thrown off his way by a blow forgot it and took the straight line. Now he looks for a way round again. A rider who had to pass somebody forgot it too: the review found that, and now he comes back to his way behind them.
- One strong macaque stood at the only bridge to the city. It stands with the others to the south now.
- Tried also in Phoenix Castle, Desert City and Twin City: nobody lost life. The review reckoned 772 ways: from the doors of Desert City they meet 0.5 packs in place of 8.8, and the longest detour is 1.8 times the old way. In Mystic Castle there is no room to go round, so nothing changed: its camps must leave it.
- Not checked: Bird Island in play, and a person.

## 2026-12-28: Twenty steps on: the evening after level 40

- We asked again whether we would build this today, and looked at the evening one: the hero of 40 to 100 whose daily hunt is the middle of the plan. Nobody had ever played it with a normal hero.
- It was broken. Ten steps ago the bite of monsters went down, but only to level 32. The ratling of 37 bit more than twice as hard as the bandit of 32 and had less than half his life, and so did all after it. A trojan in shop gear kept 13 to 39% life after 35 seconds up to level 62, and fell at 77 and 87. An archer kept over 80%. The day's 300 kills were done in ten minutes.
- Now all from 37 up have 1.8 times the life and half the bite. Trojan, archer and fire taoist lived through 35 seconds at six levels from 47 to 97, one to three tries each, with 9 to 20 kills. Who only strikes falls within 17 to 32 seconds.
- The first try gave them the bandits' 2.4 times the life. The review found the fire taoist without mana and with half her kills. Then archers of 62 and 77 fell too: these grounds are crowded, and a longer fight wakes the next pack. So less life, and fire and water taoists have more mana, 5 to 8 times others' in place of 3 to 6.
- Experience was a monster's life. It is now its own number, 850 to 920 for a plain one, so that a ratling pays no less than a bandit and the road to 140 stays at 260 to 300 days of hunting. The bat king paid 58,400 for one kill of the day; now 22,000, as the other kings.
- The larger doubt: ten steps mended fights, and none gave a reason to come tomorrow but the saddle thief. The tower, the best answer we have, stood in no step. Its first thirty floors are now first, and what they give is decided on its page.
- Still so: a fire taoist of 42 falls among the fire spirits, and archers end nearly dead at 62 and 77.
- Not done: a new hero's 40 minutes were not played again. Not checked: kings, the water taoist with her new mana, the four other classes, two hours of rounds, a person.

## Older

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
