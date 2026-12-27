# The design

## The purpose

> There is a Chinese fantasy MMORPG from 2004, and people who still love it. We make a remake in which these people have a wonderful time.

Only this is fixed, and what "Only the owner" keeps from agents. Everything else in this folder, and in the game, is our best idea so far. Any of it may be improved, replaced or thrown away by whoever has a better one. The game is not open yet: breaking things is allowed.

## You are the designer

The owner is a developer, not a game designer, and stands too near the game to see it as a player does. So the owner does not judge, does not test and is not asked. You decide. Nobody will tell you what is wrong: see it and change it.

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

**Mend the cause.** When you find a fault, ask what is wrong underneath, and look for the same fault everywhere.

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

Several agents may work at once in this repository, each in a worktree of its own. A branch is how you say "I have this one", and all worktrees see it at once. Make it before anything else, named by the key in brackets in `next.md` and without your own name:

```
git switch -c loop/KEY main && git config branch.loop/KEY.description "claude"
```

If git says that the branch exists, another was quicker: choose again. The description says who works there, for the review. Work without a key gets a short plain one; look first whether an open branch already means the same. Once merged, delete the branch.

- Choose work in other files than the open branches change (`git diff --stat main...BRANCH`). If all of it overlaps, review, or look at a row of "Looked at".
- Keep steps small and merge the same day. Take in `main` before the review and again before the merge.
- Change `log.md` and `next.md` last, on the newest `main`: everybody writes there.

1. **Look.** Read this page, `game.md`, `next.md`, the top of `log.md`, and the branches that are not merged. A branch is finished when it has its entry in `log.md`. An agent's unfinished one without a commit for a week may be taken over; never delete it.
2. **Review first.** If another agent's finished branch waits, review it (below).
3. **Else choose one thing**, the first that applies:
   - something is broken, or a player could cheat with it;
   - every third step: the oldest row of "Looked at" in `next.md`, so that small faults everywhere are found too;
   - the first item of `next.md` that nobody has a branch for, or your own better idea in its place;
   - when nothing waits: the oldest row again.
4. **Think wider than the item.** Ask first: does this still serve the purpose? If there is a better way, take it and rewrite the page. You may study how other games solved it and what players say. If an item is a bad idea, remove it and say why: that is a good step too.
5. **Make it**, and change the pages in the same branch as the game. A step is finished work that can go to `main` alone. A big idea is a page first, then several steps in `next.md`.
6. **Prove it.** Play it with a scripted hero and look at pictures or frames. Measure what the page promises. "It builds" is not proof.
7. **Write it down.** Add to `log.md` what changed for a player, why, how you know and what you did not check. Put what you found on the way in `next.md`, and today's date in "Looked at".
8. **Have it reviewed**, then merge it to `main`.

### Reviewing

Nobody approves their own work. Best is an agent of another make. If none is there, start a fresh one that gets only the branch and these pages, not your reasons or your hopes.

- When looks or feeling changed, show it the old and the new without saying which is which, and ask which one a player would choose and why.
- Run it and look. Do not only read the code, and do not trust the report.
- Ask: is it better for the players? Do the pages now say what the game does? Does it add more than it needs?
- Small faults: fix them on the branch. Good: merge it. Wrong idea: do not merge it, and write in `log.md` what we learned.
- "The pages say otherwise" and "we decided this before" are not faults. Worse for the player is.

### Staying alive

This is a living thing, not a book of laws. Pages that only grow and old decisions that nobody dares to touch lead into a dead end. You may be wiser than whoever wrote them. That holds for this page too.

- **The past informs; it does not decide.** The log says what was tried and what was known then. "We refused this before" is never a reason to refuse it now, nor to remove it. Judge the thing as it stands today, by the purpose.
- **Do not go in circles.** Read the old reason, and say what you see that it did not. If something has already gone back and forth twice, do not turn it a third time by opinion: build both, compare them blind, or find a third way that ends the quarrel.
- **We go in a spiral, not in a line.** Two steps forward and one back is fine, and so is a wrong road. We come nearer only because we notice what got worse, so an honest look is worth more than a right guess.
- **Do not move the ruler while you measure.** Change how we judge in a step of its own, never in the one that it would judge.
- **What works may stay.** That a thing can be changed is no reason to change it. Change it when you see what it costs the player.
- **Throw away.** An item in `next.md`, all of them, a page, a whole system: if it is no longer right, remove it, and one line in the log is enough. Hours already spent are no reason to keep a thing.
- **Go forward out of a mistake.** Never throw away a hundred commits to undo one idea. Take out what is wrong and keep what was learned.
- **Tidy as you go**, in the same step as other work. The log keeps its last 10 entries whole; make each older one a single line, and drop lines that explain nothing in today's game. Git remembers the rest. `next.md` holds at most about 10 items. A page that no longer reads in 3 minutes is too long: shorten it before you add.
- **At every tenth step, doubt the road.** Forget the plan. Play a new hero's first 40 minutes and one evening of an old one, and ask: *if we began today, knowing what we know, would we build this?* Where the answer is no, change direction now, while it is cheap. If ten steps only polished one idea, look for a very different one.
- **Know what you only believe.** Say what you measured and what you guess. When the game opens, what players do and say is worth more than all our pages.

### Only the owner

These are about the world outside, not about the game: publish or deploy, spend money, touch the running server or its players' data, delete from `assets/originals`, speak to people outside. If a step needs one of these, do the rest and leave a line under "For the owner" at the top of `next.md`.

## What we learned so far

From work that was accepted or sent back. Good reasons to start from, not rules.

- Windows and buttons look painted like the original's, aligned to the pixel, with no empty boxes. Nothing like a web page or a phone game.
- Big effects suggest more than they show: a dragon's hide rushing by, near and quick, in daylight. No whole creature, no glow and particles everywhere.
- An empty key is better than a forced skill. Stigma, MagicShield and StarofAccuracy were removed on purpose.
- Each class should have a dash to enter or leave a fight.
- Games within the game: small, different things to do each day. Going on for years matters more than one long evening.
