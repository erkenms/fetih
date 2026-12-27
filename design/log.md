# What changed

Newest first: the date, what changed for a player, and why. It tells what was known then. It does not decide what is right now.

## 2026-12-28: Ten steps on: would we build this today?

- We forgot the plan and played heroes at the level of the monsters beside them, in shop gear, with the points and the main skill of that level, for 45 seconds. Before, only strong heroes had been tried, and monsters seemed too easy.
- A normal warrior who stood and struck killed 0 to 3 and fell, from level 7 to 32. The game was a wall right after the pheasants. Now monsters bite with 28% of their old strength at level 7, 35% at 12, 42% at 17, 45% at 22 and 27, and 62% at the bandits of 32. Pheasants bite 7-8, in place of 12-13, so that they stay below the doves.
- The warrior now kills about 8 at level 12, 4 to 7 at 17. One who strikes and jumps about killed 5 at 27 and 6 at 32 and lived; before he always fell.
- The messengers' lightning still takes about a quarter of a life: its harm went up as the bite went down.
- Bosses are as before, so a king now stands further above his camp: the ghost king bites 3 times as hard as his aide, not 1.4.
- Still weak: the place matters as much as the level. Beside a camp, or among three snakes, warriors and taoists at 22 and 27 often fall with 0 to 2 kills, even when they jump about. At 17 some who only strike are alive after 45 seconds. Each case was played only once to three times. Above 32 nothing is measured.
- The road: from level 40 on, plain monsters alone need about 134,000 kills, 450 days of the same. We would not mend seven more classes in a row first. So `next.md` now begins with a first goal for new heroes, then the saddle thief as a second reason to come tomorrow; classes take turns with other work.

## 2026-12-28: A new hero's first minute

- A new hero woke on an empty square about 60 paces from any prey, with 175 points to spend in a tree of hundreds of nodes. Now it wakes among the pheasants and has 10 points; each level brings 3 more, all 175 at level 56. From there on nothing changes.
- Pheasants went for anybody who stood near, and a taoist was dead after 36 seconds. Now they are "meek": they fight only who struck them, and bite half as hard.
- The reviewer saw a pheasant rise and kill the hero who had killed it: it still remembered. Now every monster that rises has forgotten. That also holds for the others, which only makes them a little slower to go for their killer again.
- Played with new heroes who are no game masters: 38 seconds of standing still cost no life, nor did 20 seconds of rest after a kill. In 40 to 45 seconds of plain blows and no skill, a warrior reached level 4 and an archer level 3, with most of their life.
- A hero whose tree costs more than its level gives has all its points back at login, and a shield beside a two-handed weapon goes to the bag. Nothing tells the player why; before the game opens to old heroes, it should.
- Not checked: the rest of the 40 minutes, many new heroes at once, and how the bandits feel to a level 32 hero with 103 points where it had 175. The first screen still gives no goal and nobody to talk to.

## 2026-12-28: The fire taoist's flames

- Fire was one skill in many pictures. Now Tornado, FireofHell and FlameStep do half their damage at once and leave a flame; the dead give theirs to the next enemy; FireMeteor and HeavenBlade eat them for more damage now but less in all. So the question is when to stop feeding the fire.
- The flames are the original's own, from the ring of FlameStep, small on the enemy's legs, so that they can be counted.
- The first form was wrong, and the reviewer found it by playing: an old flame paid as much as a fresh one, so eating late was always best, and Tornado alone kept 3 flames alive for twice its old damage. Now each spell has one flame of its own, and eating pays by the time left: 157 for a fresh one, 63 for one with two bites left. Tornado alone does 110% of what it did. The reviewer has not seen this form.
- A level 40 taoist with gear of her level fought 7 bandits, the same keys, two rounds, three fights each: 9, 9 and 7 kills in the old game, 9, 9 and 10 in the new, with about the same life left. So against plain monsters she is about as strong as before.
- Seen in play: washing off with Serenity, no flames on the dead, two taoists on one enemy, each with their own count.
- Not checked: Dispel, HeavenBlade, a blow that is stopped, bosses, high levels. A player who comes near sees flames lit before only when they change.

## 2026-12-28: How every class should play

- Nothing changes for a player yet. Each class page now has a "Want": the one question the class asks its player, its six keys, what is new, what goes, and how an enemy answers it. All seven were written together, so that no two are alike; the table is in `systems/fighting.md`.
- Each class gets one new thing at most, made from what it already has: flames that wait to be eaten, water that conducts, enemies thrown into enemies, a wound earned by a step through the enemy, a shield raised at the right moment, arrows that like distance.
- What goes: SpiritHealing, FreezingArrow, PoisonStar, ScurvyBomb, FireCircle, AdvancedCure, Dispel, and Pervade and Invisibility from level 40. Each was a twin of another skill, or an empty key while hunting. SoulShackle works without a key.
- The reviewer found in the first form two keys that won alone: a shield raised blindly in a camp, and a pistol that shoots without end at a spotted enemy, as it does today. It also found that a bow's distance cost nothing after a jump, that a monk had no question in a duel, and that heroes would lose the skills behind a removed one. The pages answer each.
- Read from the skill tables and the code, not played. All numbers in it are guesses, for whoever builds the class to change.

## 2026-12-27: Making and choosing a hero

Looked at the platforms, both pages of making a hero, and deleting one, as a new player.

- The words about each class were the original's praise ("the strongest attack", "a great tank class", "use Tortoise Gems"). A new player chooses for years and could not tell from them how a class plays. Now each says in one line what it feels like, and on the next page its weapons and what it is good at. Taoist, trojan, archer and ninja also say what they must beware of; warrior, monk and pirate have no clear weakness on their pages yet, so theirs say none. Change them when a class changes: they are `class_info_…` and `class_about_…`.
- A name could be typed in letters that the server refuses, such as Cyrillic, and the message did not say why. Now such letters don't go in, and the message says "Latin letters". The server also took a few that copy another, so that `ſalih` could stand beside `salih`; it no longer does.
- The warrior stands chosen at first, not the pirate, who is the hardest to read.
- The warrior's page said a shield comes at level 15. The lowest one needs level 40.
- Fine as it was: empty, long and taken names, Turkish letters, the confirmation, the first steps into the game, and deleting, which waits 7 days and can be undone.
- Still open: `AIi` with a capital i looks like `Ali`; Big and Small don't say that they are looks; monks, ninjas and pirates start with a blade, as their own weapons begin at level 5.

## 2026-12-27: You can see when a marked blow will strike

- A mark was a plain red shape, so you knew where but had to guess when. Now a wave runs from its source to its rim and arrives with the blow. Where it struck, the ground flares and dust rises, with a deep crack that is heard only near it.
- A blow that strikes several times shows each time.
- It is dark and ember red, so nobody takes it for the cool light of their own skills.
- Looked at in frames of trial monsters, now removed: line, fan, ring and circle on the grass of Phoenix Castle, the sand of the desert and the stone of Mystic Castle, old beside new. The first form was one flat red and its dust lay in rows like dots; both looked like a game board.
- The reviewer chose the new marks over the old without knowing which was which, and found that the first sound lasted 5 seconds, that the red covered bodies, and that dust rose over water. The sound is now one of 1.4 seconds, as loud as the thunder; only the rim is drawn over bodies; dust keeps to open ground, and on sand it is so pale that the flare does its work.
- Not checked: the sound by ear, marks on bridges and raised ground, and whether new players think that the wave itself hurts. Three or more marks over each other are hard to read: remember it when camps are made.

## 2026-12-27: The messenger's lightning can be dodged

- A messenger now marks the ground under you for 900 ms, then the bolt strikes there. Before, it always hit. It comes every 3 seconds instead of 1.5 and hurts three times as much, about a quarter of the life of a hero of its level, so one who stands still loses half as much again as before, and one who moves loses nothing.
- Any monster can now have such blows: circle, ring, line or fan, that stun, slow, push, pull or poison. No other has one yet: that is for whoever makes its ground.
- After a stun or a throw nothing holds or throws you for 3 seconds, and no monster marks a hero who already has two marks.
- What a kill gives is now a number of its own, with the same values, so that life can change alone.
- Played with trial monsters, now removed. Each shape struck who stood in it, and each effect came. A hero that jumped out was not hurt, nor one in the middle of the ring. Of three messengers the third waited until the first had struck. A monster killed during its warning did not strike. In real time the mark, the lightning and the harm came within 7 ms.
- `--frames` runs its clock slower than the server's, so there the lightning seems late. Measure times with `--shot`.
- The reviewer found that a stun from the skill tree did not call the blow off, and that two heroes side by side could have four marks on them. Both are mended.
- Not checked: flying heroes, duels and the arena, sand and stone, a real slow connection, and a hero that arrives in the middle of a warning, who does not see the mark.

## 2026-12-27: The first login

Looked at the website, a new account and the game's login panel as a new player.

- A password longer than 64 letters worked on the website, but the game cut it and called it wrong. Now both take 256, and an account with 80 letters gets in.
- "Music" was written in gold on the gold dragon, so nobody could read it. It now stands first in the column under it.
- When the server is down or busy, the password you typed stays, so you only press Sign In again. After any other failure it is cleared.
- A message has the room between the two columns to itself. The two labels have the same size. The game says "Sign Up" and "Email" as the website does.
- Fine as it was: signing up with mistakes, the website on a phone and in Turkish, changing the password.
- Not checked: the launcher, and the website's drawn heroes. News and Download are empty until the game opens.

## 2026-12-27: Monsters can stand in camps

- Nothing changes for a player yet: this is what the new grounds will be made of. A camp attacks together, goes home and heals together, and returns whole.
- A camp has no place or size of its own in the file. Both come from where its monsters stand, so they can't disagree.
- The fallen of a fight you left do not rise early. Else a hero could kill only the aide, run, and bring a king in minutes.
- The reviewer broke the first form: each monster had its own leash, so a hero could draw out one at a time while the rest stood frozen, and the camp healed when one of two friends died. Now the camp has one leash, from its rim, and remembers all who fight it. Both cases were played again and are gone.
- Played with a trial camp of 7 bandits, now removed: all 7 attacked in the same half second; a hero that ran 40 cells away lost them, and a hurt aide healed from 715 to 1,134; killed, they came back at one moment. A second camp 32 cells away stopped the start and was named. In the editor the camp was dragged, saved and undone.
- Not checked: a hero that shoots from where no monster can walk, and a king that camp aides bring, and deleting a camp's row. A camp that another names in `walled_from` can't be renamed in the editor yet.

## 2026-12-27: A day's hunting has an end

- From level 40, 300 kills a day pay, and up to 900 wait. A bot that hunts for 24 hours gets what a person gets in one. The old counter of kills now counts down what is left.
- The plan let each member of a team pay a whole kill for a part of its experience. Then a team of five would have grown five times slower than five who hunt alone, so nobody would hunt together. Now they pay one kill together, and the drops go by chance to one of those the kill paid.
- Played with scripted heroes at level 60, with exact numbers: 9 kills took 9; a pool of 2 paid 2 of 9 kills; a day away added 300; two heroes of one account shared a pool; in a team of four with one empty pool and one hero of level 4, two paid half a kill each. A reviewer played midnight on a running server: the pool grew by 300 and stopped at 900.
- The review found that a friend with an empty pool destroyed the team's drops, and that a bot kept at level 39 could hunt level 42 monsters, with their meteors, without end. Both are mended and played again.
- Not checked: a killer that dies before its poison kills, and whether 300 is right with today's easy monsters, which die faster than those we plan.

## Older

- 2026-12-27: The design can now grow by itself: a page for each system and class, agents who judge as five players, and a chase after saddle thieves in place of killing for a rare saddle.
- 2026-12-27: The first direction: growth has a daily limit (300 paid kills, up to 3 days wait), camps stand apart and fight as one, a hero can take in only so much a day, a tower of 1,000 floors at 3 a day.
