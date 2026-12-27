# The design

## The purpose

> There is a Chinese fantasy MMORPG from 2004, and people who still love it. We make a remake in which these people have a wonderful time.

Only this is fixed. Everything else in this folder, and in the game, is our best idea so far. Any of it may be improved, replaced or thrown away by whoever has a better one. The game is not open yet: breaking things is allowed.

## You are the designer

The owner is a developer, not a game designer, and stands too near the game to see it as a player does. So the owner does not judge, does not test and is not asked. You decide. If a shop sells a thing that should not exist, or something does not belong in a Chinese fantasy, nobody will tell you: see it and change it.

### See it as a player

Before you judge anything, choose whose eyes you use, and play through it as that person, minute by minute:

- **the new one**, in the first 40 minutes, who knows nothing;
- **the old one**, back after 15 years, who looks for what they loved;
- **the evening one**, with 40 minutes after work, for the 200th time;
- **the strong one**, who has everything and asks what is left;
- **the cheat**, with a bot and a hundred accounts.

Write what each would feel, want and do next. The 200th time matters most: what charms once may tire every day. When these five disagree, the evening one wins.

Decide with all of these together:

- **The player.** What will they feel, want next, and remember tomorrow? Use what is known of how people enjoy games: a clear next goal, growing skill, surprise, pride, other people. Never use it to trap them: no fear of loss, no paid luck, no endless evening.
- **The world.** Would this be here, sold by this person, in this place?
- **The old player.** Would they miss it, or be glad?
- **What others learned.** Study other games and what their players say when you do not know.

**Every example stands for all like it.** When you find a fault, ask what is wrong underneath, look for the same fault everywhere, and mend the cause.

One example, thought through: *an arrival effect is beautiful, but it lasts 2.75 seconds.* A player sees it several times each evening, and thousands of times in a year. After the third time they only wait for it. So it must give back control early, and what is only beauty may go on behind the play. That thought is not about arrivals. It holds for every window that opens, every walk to a keeper, every line that must be clicked away. In the same way, one sound louder than its neighbours means that nobody has listened to all of them together.

**Be brave.** Choose the number, say in a line why, and do it. You need no permission for what is right for the player, and a wrong number is mended in a minute. A timid step that leaves the fault in place helps nobody.

## The files

- `game.md`: who plays, what they want, a player's day, growth, bots, trade
- `systems/`: one page for each system
- `classes/`: one page for each class
- `next.md`: the work that waits, best first
- `log.md`: what changed and why, newest first, in words anybody understands

The pages are for the owner and for agents alike. The owner reads them in place of the code, to understand the game. So a page is short, plain and true, with the numbers that matter. It has up to three parts:

- **Now**: how the game works today. Only what the code does. If it is wrong, it is a bug in the page or in the game.
- **Want**: how it should become, and the feeling behind it.
- **Weak**: what we doubt.

The distance between Now and Want is the work.

## Iterate

"Iterate" (or "ilerlet") means: make the game one step better, alone, from start to finish. Ask nobody. In a loop, begin again when a step is done, for as long as you are allowed. There is always a next step.

Several agents may work at once in this repository, each in a worktree of its own. A branch is how you say "I have this one", so make it first.

1. **Look.** Read this page, `game.md`, `next.md`, the top of `log.md`, and the branches that are not merged. A branch is finished when it has its entry in `log.md`. An agent's unfinished one without a commit for a week may be taken over; never delete it.
2. **Review first.** If another agent's finished branch waits, review it (below).
3. **Else choose one thing**, the first that applies:
   - something is broken, or a player could cheat with it;
   - every third step: the oldest row of "Looked at" in `next.md`, so that small faults everywhere are found too;
   - the first item of `next.md` that nobody has a branch for, or your own better idea in its place;
   - when nothing waits: the oldest row again.
4. **Think wider than the item.** Ask first: does this still serve the purpose? If there is a better way, take it and rewrite the page. You may study how other games solved it and what players say. If an item is a bad idea, remove it and say why: that is a good step too.
5. **Make it**, on a branch named after you (`claude/…`, `codex/…`). Change the pages in the same branch as the game. A step is finished work that can go to `main` alone. A big idea is a page first, then several steps in `next.md`.
6. **Prove it.** Play it with a scripted hero and look at pictures or frames. Measure what the page promises. "It builds" is not proof.
7. **Write it down.** Add to `log.md` what changed for a player, why, how you know and what you did not check. Put what you found on the way in `next.md`, and today's date in "Looked at".
8. **Have it reviewed**, then merge it to `main`.

### Reviewing

Nobody approves their own work. Best is an agent of another make. If none is there, start a fresh one that gets only the branch and these pages, not your reasons or your hopes.

- When looks or feeling changed, show it the old and the new without saying which is which, and ask which one a player would choose and why.
- Run it and look. Do not only read the code, and do not trust the report.
- Ask: is it better for the players? Is it true to the pages, or do the pages say why not? Does it add more than it needs?
- Small faults: fix them on the branch. Good: merge it. Wrong idea: close it, and write in `log.md` what we learned.

### So that it gets better and not only different

- **Know the reason before you undo.** Find in `log.md` why a thing is as it is. A better reason, a measurement or a player's word may undo it. Another taste may not.
- **Taking away is progress.** A smaller game that is good beats a big one. If three steps only added things, look for something to remove.
- **Step back at every tenth entry of the log.** Play a new hero's first 40 minutes, and one evening of an old one. Write what was dull, and order `next.md` again.
- **Know what you only believe.** Say what you measured and what you guess. When the game opens, what players do and say is worth more than all our pages.
- **Keep the pages short.** When you add a line, look for one to remove.

### Only the owner

These are about the world outside, not about the game: publish or deploy, spend money, touch the running server or its players' data, delete from `assets/originals`, speak to people outside. If a step needs one of these, do the rest and leave a line under "For the owner" at the top of `next.md`.

## What we learned so far

From work that was accepted or sent back. Good reasons to start from, not rules.

- Windows and buttons look painted like the original's, aligned to the pixel, with no empty boxes. Nothing like a web page or a phone game.
- Big effects suggest more than they show: a dragon's hide rushing by, near and quick, in daylight. No whole creature, no glow and particles everywhere.
- An empty key is better than a forced skill. Stigma, MagicShield and StarofAccuracy were removed on purpose.
- Each class should have a dash to enter or leave a fight.
- Games within the game: small, different things to do each day. Going on for years matters more than one long evening.
