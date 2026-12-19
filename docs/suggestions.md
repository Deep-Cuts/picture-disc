# Picking pictures with an agent

An agent looks at each game's pictures and fills the review page's buckets, so
the owner corrects picks instead of making them ([review.md](review.md)).

Its picks are verdict lines in the work folder's `suggestions.tsv`, read only by
`picture-disc sheet`. They are never published: only what the owner presses Done
on becomes a verdict.

The guide below was written from the owner's first 68 Game Boy games (2026-12-18).
The owner picks for variety: 61 of the 200 gameplay pictures the rules kept went out,
mostly a second look at a scene already there, and 43 the rules turned down came
back, mostly other kinds of screen. None of 99 duplicates did. Measured on 33 of
those games, against what the owner chose (a near-identical picture counts as the same):

| | One drag or none | Title right | To take out a game | To bring in a game |
|---|---|---|---|---|
| The rules | 45% | 79% | 0.94 | 0.64 |
| A small model with this guide | 76% | 97% | 0.45 | 0.52 |

A larger model did no better (tried on the other 33). A classifier on image
features, trained on the same games, helped little: choosing is about the set,
not each picture.

The agent sees contact sheets: seven games each, a row a game, pictures lettered
in the order they appeared, duplicates left out. That costs about 1,150 tokens a
game.

## The guide

Each sheet shows seven games, one row each. A row's pictures are screenshots of one game in
the order they appeared, lettered A, B, C... Choose which ones a game encyclopedia should show.

**Title**: one picture, the game's own title screen: its name is readable and fully drawn. Not a company logo, a
language menu, a copyright page or a washed-out, half-faded or distorted copy. With several, take the most
complete and clearest. When no picture shows the logo, take a page that names the game in plain words (its credits or
copyright page, a collection's menu) or its key art. `-` when there is nothing like that either.

**Gameplay**: four pictures, best first, whenever the game has four that differ. Three is right only when everything
left is on the "never" list. Fill the places in this order, each pick showing something the others don't:
1. The clearest picture of the game really being played.
2. Play in a visibly different place or situation: another level or mode, or the view scrolled on to new surroundings.
3. Other screens from inside the game: character, team or level select, shop, map, inventory, a story or dialogue panel,
   options, a high-score table, level start, game over.
4. Still short of four? Take the best of these, they are welcome in the last place: a scene from the intro with art, a
   main menu (also one under the game's logo, when it looks clearly different from the title you picked), a password or
   name entry screen, then the same scene in play once something clear has changed (pieces moved, enemies, a score).
   A language menu only when nothing else is left.
- Never: the picture you chose as title or a near copy of it, as gameplay, legal or copyright text pages, company logos, blank or
  nearly empty screens, half-faded, half-drawn or garbled pictures, two pictures you can hardly tell apart.

**Needs**: yes when none of the gameplay picks shows the game really being played, else no.

## What the owner's corrections taught (2026-12-19)

On all 542 Game Boy Color games the title picks stood on 535 and the needs flag on all but 7, but
109 of the 168 games given three gameplay pictures were raised to four. 110 of the 181 pictures the owner
added were title candidates: intro scenes, menus, select screens and high-score tables. The fourth step of the
guide comes from that. Picked again with it, 562 of 600 Game Boy games have four gameplay pictures (182 of 570 before).

Check the agents' work before it goes on the page:

- **Look at every chosen title and first gameplay pick** on numbered sheets. A title worth showing but faded, half
  drawn or scrolling gets `more` in its ref, so the game opens with Still needs a title on.
- **Look at what the sheets left out** for games short of a title or of four gameplay pictures. The sheets skip takes
  turned down as `duplicate` and stop at ten a row, and that hid three games' real titles (Boulder Dash, The Lion
  King, Tasmania Story) and two games' only play (The Amazing Spider-Man, Mickey's Ultimate Challenge).

**Measured on all 600 Game Boy games** (2026-12-19), picked with the four places and checked as above: 580 went through
untouched, the title picks stood on 591 and the gameplay picks on 587. Of 19 games left without a title the owner gave 8 a
page that names the game, or its key art; the guide says so since. In the last place they like a picture with art or a
high-score table better than a settings page or a name entry.

On the NES the sheets had hidden a usable picture of play in about 70 games short of four. With those added, 891 of 955 have
four (832 before).
