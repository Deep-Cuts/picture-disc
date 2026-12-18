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
complete and clearest. `-` if there is none.

**Gameplay**: up to four, best first. Aim for three or four: most rows have them, and stopping at two when a
different third is there is the commonest mistake. The set should show how varied the game is, so every pick must
show something the others don't:
- First, the clearest picture of the game being played.
- Then play in a visibly different place or situation: another level or mode, or the view scrolled on to new
  surroundings. The same scene with only the characters moved a little adds nothing: leave it out unless there would
  be fewer than two without it.
- Then other kinds of screen from inside the game, which are welcome: character or team select, shop, map, inventory,
  a story or dialogue panel with art, options, a high-score table, level start, game over.
- Never: the title screen again (or its animation), company logos, copyright or credit pages,
  blank or nearly empty screens, half-faded or garbled pictures.

**Needs**: yes when none of the gameplay picks shows the game really being played, else no.
