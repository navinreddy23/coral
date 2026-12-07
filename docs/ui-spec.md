# Interface

Coral's design, and the reasons for it. This is a description of what the window is, not a
target to be measured against something else — an earlier version of this file asked for
parity with another client, and the interface has since been designed on its own terms.

## What it is trying to be

A precision instrument. The window is read for hours at a time on repositories with a million
commits in them, so the chrome is quiet and the data is loud: near-monochrome surfaces, hairline
separation, one accent spent only where something is selected or focused, and colour reserved
for the places it means something.

Three rules follow from that and are enforced by tests rather than by intention.

**One accent, one brand.** Aqua does every functional job — what is selected, what has focus,
what a primary button is. Coral carries the identity, and appears in exactly four places: the
mark, the line along the top of the current tab, the working copy's row, and the boot screen.
They are kept apart by role rather than by hue, because a warm red cannot mean "brand" in one
place and "this ends something" in another. Red (`--danger`) ends things: it deletes, and it
closes. Every × is one control, `Close.svelte`, red at rest where it closes a view, a sheet, the
terminal, a search or the current tab, and grey until pointed at or focused where it repeats
down a list — inactive tabs, toasts, chips, recent repositories, a filter.

**Nothing is written in pixels.** Colour, type, spacing, shape and motion come from
`ui/src/styles/tokens.css` and nowhere else. `ui/tests/style.test.ts` fails a component that
writes a literal colour, a type size, a shadow outside an overlay, or a transition timed by
hand.

**Every ratio is measured.** `ui/tests/contrast.test.ts` asserts the contrast of every token
pair the window actually renders, in both themes, against the panel rather than the page —
most of the dim text in this window is on `bg-1`, where a ratio computed against white
flatters itself by half a point.

## Layout

```
┌─────────────────────────────────────────────────────────────────────────┐
│ ⌘ Coral ⟨Personal⟩ ⟦coral⟧ ⟦linux⟧ ⟦notes⟧ +      ⌄ ⚙ ☾ │ ─ □ ✕         │
├─────────────────────────────────────────────────────────────────────────┤
│ repo › branch │ ↶ ↷ │ ⟳ ↓▾ ↑▾ │ ⑂ ⤓ ⤒ ▤                              >_ │
├──────────────┬──────────────────────────────────────────┬───────────────┤
│ ⌕ filter…    │  ⟦main⟧ ●  a summary            2h  ab12c │ Commit detail │
│ ⌄ Local    3 │        │╲                                 │      or       │
│   ✓ main     │        │ ●  another summary     3h  9f1e2 │ Staging panel │
│   feature/x  │        ● │                                │               │
│ › Remote   2 │                                           │               │
│ ⌄ Stashes  1 │                                           │               │
│ › Tags   944 │                                           │               │
└──────────────┴──────────────────────────────────────────┴───────────────┘
```

Left and right panels fold away and come back, from the two buttons at the trailing end of the
toolbar, from `Ctrl+\` and `Ctrl+K`, or from the command palette. The choice is remembered, and
each panel keeps the width it had. Both together are three hundred pixels, which on a small
screen is most of a diff — the buttons sit beside the terminal's for that reason, since all
three act on the window rather than on the repository. Their glyph carries the state: a filled
strip is a panel that is showing and a ruled edge is one that is not. Widths persist per
repository. The theme follows the desktop
unless it is told not to. Panel splitters are draggable, and the two that size the commit
list's columns are invisible until the pointer is on them — there is no line to draw between
the branch pills and the nodes they point at without cutting the one thing that ties them
together.

## Title bar

Coral draws its own, and the window opens without the desktop's. The tab strip is the title
bar: the mark and the wordmark at the leading edge, the tabs, then the log, preferences and
theme buttons, then minimise, maximise and close. Forty pixels, where the desktop's bar,
Coral's own header row and a separate tab strip took a hundred and twenty between them.

- Empty strip moves the window. Double-clicking it does nothing: a tab strip is somewhere
  people click twice by accident, and a window that jumps to full screen for it is worse than
  a gesture nobody has.
- The window's three buttons are full height and the last one ends at the corner, so the
  pointer cannot overshoot them.
- Four pixels along each edge and twelve at each corner resize the window, which is what the
  desktop's border used to do.
- The path is not in the strip. It is on the toolbar's `repository` crumb as a tooltip, and on
  each tab's own tooltip.
- Right-clicking the strip offers the desktop's title bar back, for a window manager that
  handles an undecorated window badly. The choice persists.
- Preferences and the activity log fill the window under the strip, never over it: with no
  desktop title bar, covering it would leave no way to move or close the window. The log is
  reached from the corner of the status bar, beside the work it reports on rather than beside
  the buttons that close the window.
- A profile chip sits between the wordmark and the tabs, named and on one of the eight lane
  colours. Clicking it lists the profiles and offers the Preferences pane that manages them.

## Transfers

Fetch, push and clone show a strip above the panes, never over them: waiting is long enough
without the window covering what somebody was reading to say so. It carries the phase, a bar,
the counts, and a Stop.

The bar is determinate only once git has counted something. Before that it is a moving stripe,
because a bar at nought per cent claims progress it has no basis for, and that is exactly the
state a host which never answers stays in. Stop is offered from the first moment for the same
reason.

A fetch the window starts on its own is left off the strip, which takes its height from the panes:
every row moving down a line and back again every ten minutes put the graph under the pointer of
somebody about to click it. The status bar says "Fetching…" instead, and a click on it stops the
fetch. It fetches the repository in front of you while the window has focus, every ten minutes by
default: Never, 5, 10 or 30 under Preferences → General, and a repository can ask for its own
interval or for none under Repository (`coral.autoFetch`). It is not added to undo, it holds
nothing a click would wait on, a user's own action that starts meanwhile waits for it rather than
racing it, and it says nothing unless it fails — once, on the status line, until a fetch gets
through.

## Toolbar

Fifty-two pixels, with the palette centred on the window and each action named under its icon.
Undo and Redo, disabled when the journal is empty; Fetch, Pull with a caret for how it
integrates, Push with a caret for what it sends; Branch, Stash, Pop, and Patch, which writes the
commits between two picked ones out as a series or takes a patch file in; then the terminal in a
group of its own. A rule parts the groups. The breadcrumb holds the left edge at a fixed width,
and the two panel toggles, which are window controls, sit icon-only at the right.

Each caret hugs its button as one split control, with a gap after it so it cannot be read as
the next button's: the two light together under the pointer, with a rule between them and the
caret a step darker on its own. The terminal stays lit under the pointer. The outer columns are
equal whatever they hold, so nothing beside the palette moves it, not a branch name and not a
submodule's third step; the breadcrumb elides instead, and inside a submodule below 1320px it
shows the names without the small labels over them rather than cutting all three, with the
sidebar's folder glyph saying which step is the submodule. Below 1240px
the captions lose their side padding, and below 1080px they go, leaving glyphs alone.

The tooltip says the name first, then what the action does, then its keystroke where it has one
— read from the same binding table the shortcut sheet is built from, so a shortcut is written
down once. Every button carries an accessible name, which is the only name a panel toggle has,
and the only one any button has on a narrow window.

The graph filter is not here. It is opened over the list it searches with `Ctrl+F`, with a
result count and up and down through the matches. Words match the message, author, path or
object id; `code:text` (or `code:/regex/`) narrows to commits that added or removed it, and
`after:`/`before:` take `2024-05-01` or `2.weeks`. A qualifier it cannot read is said on a line
under the field, and a `code:` search says it is reading changes while it runs. **In changes**
beside the field writes and removes the `code:` for you; past two seconds the tally counts
them and a Stop button lets the walk go without clearing the query.

## Sidebar

Sections are named with a drawn icon and a count in the accent, collapse, remember their state,
and are parted by a rule; a search field at the top filters all of them, with the magnifier
inside the box rather than beside it — a field labelled only by its placeholder loses that label
the moment somebody types in it. Every row keeps a gutter for the tick that marks the branch you
are on, whether it is ticked or not, so four sections share one left edge; on every other
branch, tag and stash the gutter holds its kind, dimmed. An empty section says so with its count
of 0, not a sentence. Rows have hover actions. The current branch is bold with a check mark.
Remote rows show a host icon and the signed-in avatar when a hosting provider matches, with
branches nested beneath. Pull requests group by remote showing number, title, author avatar and
state, and an open one carries a mark for its tip commit's checks (tick, cross or clock, the
count on hover, the failing check a click away), asked for after the list so a slow host never
holds it back; a local branch's menu offers to open one on a form naming the branch it would
land on, with a title, a description and a draft switch. That entry appears only where a host is
signed in to talk to, and the branches it offers are the remote's: a branch this machine has
never pushed is not one the host can be asked to merge into. Tags sort by version. Stashes show
message and age, and every one on the stack is drawn in the graph beside the commit it was
taken on, so any of them opens there. A submodule's dots open a panel: where it is cloned
from, the commit the repository records, and which ssh key reaches it — its own, or whatever
this repository uses, since a submodule inherits none of that. The Submodules section is there
in every repository with a working tree, empty or not, because its dots are where one is added;
one not cloned yet is offered "Initialise", here, on its row and in the status bar, and takes
its nested submodules with it.

The panel has three states rather than two, and one control cycles them: open, minimised to a
thirty-six pixel rail of its section icons, and gone. The rail is a way back rather than a
second copy of the panel — each icon opens the panel at its own section, expanded and scrolled
to — and the count each section holds is in the icon's tooltip, which is what the width costs
it. The right panel has two states and no rail: it holds one thing, the commit under the
cursor, so there is nothing there to minimise it to.

Every branch and tag row carries an eye on its right, beside the dots, taking that ref out of
the walk and putting it back. It stays showing on a hidden row rather than waiting for a hover,
since otherwise nothing on screen says a branch is missing from the graph. A soloed repository
shows a banner above the filter box naming the branch with a Leave button, the soloed row
marked and every other row dimmed; a repository with refs merely hidden shows a quieter count
and a Show all. A row outside the current walk stays clickable, and clicking it widens the view
rather than doing nothing.

The push button's caret offers an ordinary push, a force push, and a push that carries the
tags. A push git refuses is not the end of the road: the rejection is shown with git's own
reason and the ways out of it, pulling (rebasing or merging) or forcing. Forcing always asks
first, says how much of the remote it replaces, and stands on what was read when it asked: it
refuses if the remote has moved since, even by a fetch while the question was open. Force is
offered only for a branch refused for being behind. It leads, for the toolbar's push, when
every commit it would replace was pushed from this clone by this identity and replaced since,
the branch rebased, amended or reset after pushing; even then Enter answers nothing. Otherwise
pulling leads. A branch that is not checked out is offered no pull, which would go into the one
that is, and a tag turned away beside a branch that went through asks nothing. Nor does another
branch git's push sent and had turned away, or one a hook declined. A pull answers only the
branch it brings in: one following another name than it was pushed to pulls from where it was
pushed, and none is offered where the window cannot tell where the push went, or from a remote
that pushes to any URL it does not pull from, as read when the push is refused. A pull chosen
after another branch was checked out pulls nothing, even one the window has yet to see: the pull
names its branch, and is refused with another checked out when it runs. The rejection stays up
until what it names has landed, through a pull that stops on conflicts and a force or a tag's
Replace git turns away, with this tab in front or another, and a burst of later toasts drops
those that go by themselves first, the newest included. Past five that wait to be dismissed, the
oldest of them goes; the stack is a corner of the window, not a log. A question asked while a
menu or another question is up closes every menu open, the tab bar's and a diff's too, and the
tab search and icon picker, and starts with a dialog of its own, drawn above any sheet that was
open when it came. A key a menu still open over it takes, Escape or Enter on its row, is the
menu's, as is the Enter of the palette that ran the command asking it, and while a dialog stands
over the question its keys are that dialog's. A question that comes when an operation ends
starts on none of its buttons and takes no Enter or Space until it has been up for half a second
with no key pressed, a Tab that moves the focus inside it counted too; asking for text, it
starts on itself, not in its field, and keeps a space or a newline typed there. Escape puts it
away at once, and Shift+Tab goes round inside it. A sheet whose contents are read first, Clean
up branches or the host account after its server is placed, does not open under a question or
another dialog that came meanwhile; it is opened again from where it was. A request opened from
a branch the remote does not hold as it is here pushes it first, and opens once that push lands,
whether or not the clone files a remote branch for it; a push turned away and answered opens it
only once the remote holds the branch as it is here. A remote that pushes to several URLs, not
all of them where it fetches, is taken to hold nothing: git files the branch as pushed once any
of them takes it, and the request opened from the host's own branch, which had turned it away.
One push URL, an ssh one beside an https fetch, files it only once that URL has taken it.

Context menus — local branch: checkout, rename, delete, push, pull, set upstream, stop tracking
it, merge into current, rebase current onto, compare with another ref, create PR/MR, hide, solo,
copy name, and "Clean up branches…": a sheet of the branches merged into the current one, ticked,
and of those whose upstream is gone but which are not merged, unticked under a warning, deleted
together as one step that one undo restores (main, master, develop and trunk are never
offered). Remote branch: checkout
(creating a tracking local), delete from remote, merge, rebase, create PR/MR. Remote: fetch,
push the current branch to it, edit, remove, prune, open on web. Pushing to a remote that is
not the upstream names the branch, since git will not work it out for a remote the branch has
never been to, and leaves the upstream where it was. Tag: checkout, push, delete, copy, compare.
Stash: apply, pop, make a branch from it (where it was taken, with it applied there), drop, view
diff; a file in it can be taken into the working copy, untracked ones included.

## Patches

The toolbar's **P** does whichever of the two the selection asks for. Two commits picked means
"write out what lies between them": it says how many files that is before a directory is chosen,
since two commits far apart on a large repository is a file per commit between them. Anything
else means "take a patch in", through a file dialog that accepts a series. Applying asks whether
to record a commit per patch, keeping the author the file carries, or to leave the changes in
the working copy to read first. The same two sit on a commit's context menu.

A patch that no longer applies stops in the conflict tool like any other operation, named after
the branch and the patch rather than "ours" and "theirs", and is continued or abandoned there.

## Graph

Columns: branch and tag pills, lanes (canvas), then the summary with the relative date and
short object id at its trailing edge. The body is not shown on the row: run on after the summary
as a dimmed line it turned a screen of commits into a wall of text, and it is a click away in
the right panel. No column headers — they named three columns whose contents are a pill, a
drawing and a sentence, and cost twenty-six pixels of every screen.

Each row's band, from its node across its message, is parted from the next by four pixels of
page, as GitKraken draws it, so a run of commits on one lane reads as a stack of rows rather
than one block of colour. The gap is painted at the head and foot of the band rather than taken
out of the row, so the band stays centred on its node and the lane lines run through it.

Row height follows the density chosen in Preferences: 24, 28 or 32 pixels, with 28 shipped. The
same three numbers reach the stylesheet and the canvas metrics, which cannot read each other, so
`ui/tests/density.test.ts` reads both files and fails when they drift.

- Canvas draws only visible rows plus one screen of overscan. Edges change lane through a
  rounded corner, in the two shapes GitKraken draws. A merge leaves its node across its own row
  and turns down into the lane of the line it brought in (`●─╮`). A branch runs straight down
  its own lane to the commit it left from and turns into that commit across *its* row (`●─╯`),
  so every branch is one straight lane from its merge to its fork and is seen to start from
  the commit it did. A commit several lines lead to is drawn in the leftmost of them, so every
  branch turns into it from the right and the trunk keeps its lane; the line the user is on —
  HEAD, its first parents, and above it its branch's upstream when that is ahead, or else the
  commits its line runs straight on into, the main line's merges included — is kept in lane 0
  whatever is newer. During a bisect it is the branch the bisect started from, so the lanes keep
  still while HEAD moves about. A branch whose fork is more than 100 rows down runs eight rows
  on down its own lane and fades out, as every line stopping short of its commit does: on the
  kernel, lines held to forks thousands of rows below filled every lane, and joining the line to
  the fork across the branch's own row turned a corner either way, the right-hand ones looking
  like merges. Cut off square, a tail read as a broken line wherever a later branch took up its
  lane in the same colour. A merge into a line already running joins it where it is, which is
  the one corner that can turn left. Lanes take a stable colour from the eight-colour palette in
  `tokens.css`. Every commit, merges included, is a disc in its author's colour ringed in its
  lane's, with the author's initials on it set in the interface face. Nothing is fetched to
  draw a node. The commit HEAD is on carries a second ring in the brand colour, clear of its
  own. Curved edges with merges drawn as small dots were tried in 2026 and taken back.
- Label pills sit on the row of their target, as a label in their lane's tint with a
  lane-coloured edge and mark rather than a solid block, so the pill names the lane instead of
  competing with it. A local and remote branch of the same name collapse into one pill with a
  remote mark. The HEAD pill is filled in the accent; a branch with an open PR gets a badge.
  Click selects, double-click on a branch pill checks out, hover highlights the lane, and
  pills are draggable.
- A subject's Conventional Commits type or kernel-style subsystem (`ui:`, `fix(parser)!:`,
  `smb/client:`) is set back, dimmed in the same face, so the sentence after it leads. One word
  with no spaces, then a colon and a space, is the test; `ui/src/app/subject.ts` holds it.
- The WIP row appears at the top when the worktree is dirty, showing `+added ~modified
  -deleted` and a diff-stat sparkline. Selecting it opens the staging panel.
- Drag and drop: local pill onto local pill opens merge / rebase / create PR; local onto its
  own tracking branch pushes that branch to that remote; remote onto local pulls; another
  branch onto a remote one brings nothing in and says only a push moves it. Drop targets
  highlight. The merge, rebase or pull goes into the branch dropped on and no other: one
  checked out in a terminal while the question was open is refused, not merged into.
- Right-click a commit: checkout, create branch here, create tag here, cherry-pick, revert,
  reset current branch to here (soft/mixed/hard), rebase current onto, merge into current,
  compare with working tree, copy SHA, copy its link or open it on the host, view details,
  hide/solo this branch. A file in its list can be taken into the working copy as of the commit
  or as it was before it, unstaged, asking first when that replaces changes of your own.
- Hide/solo removes hidden tips from the walk or walks only that tip; state persists per repo.
- Keyboard: ↑↓ (j, k, Home, End) move the selection while the focus is on nothing or on the
  graph; Enter or → go into the selected commit's files; `/` focuses the branch filter.

## Right panel

**Commit details** — the summary and body together in one bordered box, the body set in the
interface face with its line breaks kept; a long body scrolls inside the box while the panel is
at its own split, and grows with it once the divider is dragged. Under it the avatar, author and
"authored" date, committer when different, full SHA with copy, parents as links, file list with
tree/flat toggle and a path filter, and `+ - ~` counts. Clicking a file opens the diff in the
centre, closed by its red × or Escape, which hands the keys back to the graph.

**Keys in a list.** A list that has the focus — a commit's files, the working copy's lists, the
branch list, a file's history — takes its own arrows rather than the graph taking them
(`app/rows.ts`): ↑↓ move between rows and show the file or branch landed on, → and ← open,
shut and step through folders, and S or U on a working-copy file stage it and move on to the
next. The row with the keys is outlined, and the graph's selected commit drops its tint while a
list has them. A click in an open file gives it the keys to scroll with. F6 and Shift+F6 move
between the panes — the branch list, the graph or file, the files, the terminal.

**Comparing** — a second commit Ctrl-clicked compares the two. From a commit's menu, "Compare
with working tree" compares it with what is on disk, staged or not (untracked files are not part
of it, and the panel says so). From a branch or tag's menu, "Compare <ref> with…" opens the
palette to choose the other ref; it measures from where the two parted, shows that commit, and
offers the tips instead and a Swap. Either way the panel names both ends, lists the files that
differ, and opens each one's diff between the same two; "Done comparing" leaves.

**Staging panel** (WIP selected) — "Unstaged Files" with "Stage all files", "Staged Files" with
"Unstage all files", each row with hover buttons to stage/unstage and to discard with
confirmation; a conflicted files section during operations. Below: summary input with character
count, description textarea, an amend checkbox that fills the message in from the commit it
would replace and takes it back if it is unticked untouched, a "Sign off" checkbox the repository
remembers (`coral.signOff`), co-authors as chips — typed as `Name <email>` or picked from who has
written here lately — each a `Co-authored-by` trailer, and "Commit changes to N files"
(Ctrl/Cmd+Enter). Misspelt words in the summary and the description get a wavy underline in the
danger colour; a right-click on one, or the Menu key or Shift+F10 with the caret in it, offers up
to five suggestions, Add to dictionary and Ignore. Preferences → General picks US or British
English, or none.
During an operation the button becomes "Commit and merge" / "Continue rebase" with an Abort
link.

## Diff view

Inline and side-by-side toggle, word-level marking inside a replaced line, hunk headers with stage/unstage/discard
hunk, line selection to stage/unstage/discard lines, whitespace toggle, file history and blame
tabs, and next/previous change in both layouts, a change being a run of added and removed
lines. The unified view can be widened from the hunks to the whole file; side by side always
shows the whole of it. Between hunks, and before the first and after the last, the unchanged
lines are a bar that opens them twenty at a time from either end or all at once, numbered on
both sides and coloured like the rest; they are rows of their own, so staging part of a hunk
names the same lines whatever is open around it. Large and binary files render as a placeholder
with an explicit load action.

In Blame, a commit's chip opens a menu: show it in the graph (asking first to show every branch
when it is only on hidden ones), blame the file as it was before it — under the name it had
there, at the reader's line, with Back in the header to return — and copy its id. Before a root
commit, or the edge of a shallow clone, there is nothing, and the item says so. A repository's
`.git-blame-ignore-revs` is looked past unless your own configuration names a list, and the
header says how many commits that skips, with a click to name them after all; a configured list
that is not there is noted in the header instead of failing the blame.

Beside Diff, Blame and History, **File** shows the whole file as the change leaves it: as the
commit has it, as the index has it for a staged change, and as it is on disk for an unstaged one,
read again when it changes there. A change that deleted the file shows it as it was, and says
so. A file the commit did not touch, which is most of "View all files", offers "Show the file"
where it says so. Blame and File draw only the lines on screen, so the kernel's MAINTAINERS opens
as quickly as a file of ten lines; both are refused past 32 MB.

Code is coloured by what it is — keywords, strings, comments, numbers and constants, names and
types, and markup — in six muted colours, each at least 4.5:1 on every ground code sits on, in
the diff, the blame and the file alike. The grammar comes from the file's name, among twenty-five
languages; anything else is drawn plain. A diff is coloured from both whole files, so the
middle of a block comment is a comment, and colours arrive after the text rather than holding
it up. A file over a megabyte or twenty thousand lines stays plain, and Appearance turns colours
off.

**Search the code** (Ctrl+Shift+F, the palette, or "Search code at this commit…" on a commit's
menu) takes the main pane: what to find, as text or as an expression and with case or without,
and the paths to look under. It searches every file as that revision has it, binary ones left
out, a moment after the typing stops, and lists the lines found under their files with the
match marked — up to five thousand, then saying to narrow it. A line opens the file view there,
with the line marked, and closing that returns to the list. "Save as…" in the file view and on a
file in a commit writes the file as it is there, from git, wherever the dialog says.

A binary file that is an image is drawn instead: before and after side by side, each captioned
with its dimensions and size, on a checkerboard so transparency shows. A side the file is
missing from says so. The bytes come over the binary IPC path, as the graph frames do.

## Merge conflict tool

Full-width centre panel replacing the graph. Two source panes on top, each with a header
checkbox to take all and a checkbox per conflict block; the output pane below with an editor;
Save becoming Mark resolved per file; the right panel listing conflicted files with resolved
ticks. When every file is resolved the right panel offers "Commit and merge" / "Continue
rebase" / "Continue cherry-pick" with a message box, and Abort as a secondary action. Blocks
are colour-coded per side and the output highlights which side each line came from.

Labels are ref names, never "ours/theirs": for a merge, the current branch and the branch being
merged; for a rebase, the `onto` ref and the summary of the commit being replayed. State once,
in the UI, that during a rebase "current" is the branch being rebased onto — this confuses
everyone.

## Bisect

Started from a commit's menu, "Bisect: this commit is bad" or "…is good", and carried on from
the same menu on any row (mark bad, mark good, skip, end). While it runs, a strip across the
top of the commit list says what is wanted next or which commit is checked out to be tested,
with Good, Bad and Skip for it and End bisect, and the palette offers the same verdicts. Every
judged commit carries its verdict at the head of its message. When one suspect is left the strip
names it and links to it. The words are the bisection's own terms, so a bisect started in a
terminal with `--term-new` reads in those. A bisect is not a stop: the graph stays on screen and
the merge tool never opens for it, and its steps stay out of undo, since ending it is the way
back.

## Cloning

URL, destination, and the name it lands under. For a URL that will be reached over ssh — a
scheme or git's scp-like `user@host:path` — the form also offers which key to authenticate
with, defaulting to the current profile's and to the agent otherwise. It is not offered for
https, which authenticates through the credential helper and never consults a key. The key is
passed to the clone and then written into the new repository, so every later fetch uses it.

Coral runs git with no terminal and no askpass, so the form says what that means: a key with a
passphrase has to be in the agent already, or the clone fails rather than asking.

How much to take is one choice rather than two switches, because the two economies are
different and nobody wants to reason about both at once. Everything is the default. Recent
history only is `--depth` on a single branch, which the graph walker grafts at its boundary.
History now, file contents on demand is `--filter=blob:none`: every commit and every tree
arrive, the graph is complete, and reading an old file needs the network.

A shallow clone says so in the status bar, beside its commit count. The chip offers to fetch a
hundred more commits of history or all of it, and the palette has both.

## Signing in to a host

The host chip at the right of the status bar names GitHub or GitLab and says when there is no
token. It is a button: it opens the account, where a token is pasted and stored for the profile
at the window, so a work account and a personal one on the same host are both signed in and
neither can see the other's token. The dialog says which of the three states it is in, because
the third one — falling back to the token the command line stored, which every profile shares —
is the one where signing out affects the other profiles.

## Terminal

The shell is whatever `$SHELL` names, started interactively so the prompt, aliases and
completions are the ones already configured. Preferences names the shell it would use and
takes another, and says whether the login files are read. That is on by default only on macOS,
where `/etc/zprofile` runs `path_helper` and a shell that skips it has half a `PATH`; a Linux
desktop has already read them for the session Coral was started in. Restarted, the pane shows
the new shell on a screen cleared after everything the old one wrote; once a shell exits, keys
typed into the pane go nowhere until it is started again. A shell lives as long as its tab,
whatever path the tab was opened by, a link included, and no longer: one whose tab closes while
it starts or restarts is ended, and a tab back meanwhile starts one of its own. None starts for
the repository whose tab closed last while no tab is open. The pane takes
the focus when its tab comes up only with no dialog or menu open over the window.

## Command palette and shortcuts

`Ctrl/Cmd+P` opens the palette with every action, fuzzy search and recent items. The shortcuts
follow the GitKraken cheat sheet and live in one table, `ui/src/state/shortcuts.ts`, which the
help sheet (`Ctrl+/`) and the toolbar's tooltips both read; the help sheet is the list.
Escape closes whatever is on top, and only that, wherever the focus is in it: a menu, a picker
or a name being edited before the sheet it is in, a sheet first, then a file open over the
graph, then a new tab's start page. The palette opens over a sheet such as Preferences; the
help sheet and Preferences open over no other dialog, and `Ctrl+/` closes the help sheet again.
Over a sheet the palette offers no command that opens a view of its own (Preferences, the code
search, Recover, the activity logs, a new submodule's form), and under any dialog, as
`Ctrl+,` opens nothing there, the gear's Settings and the profile chip's Manage profiles are
not offered, and the status bar's logs and update and the new tab's `+` open nothing: drawn
beneath it, such a view took the keys out of sight, and Escape closed it rather than the
dialog in front, and the start page took the place of a request form with what was typed.
Whatever closes hands the focus back to where it was. A key typed in the terminal runs none of
the repository's actions: Ctrl+Shift+S there is the shell's, not Stage all. Ctrl and a digit
go to the tab of that number there too, as everywhere else, not to the shell as a control
character. Committing and staging or unstaging everything answer a field only in the commit
box: Ctrl+Enter in the code search committed the half-written message. With the start page up,
no action on the repository beneath it runs from a key, Undo and Redo included. Closing the last
tab puts its repository away, as taking up another profile does: a sheet about it closes with
it, and nothing still being read or run there opens a sheet, asks a question or opens a request,
over the page or over the same repository open again by then. Nor does anything begun in a
repository whose last tab closed while others stayed open, once it is opened again; stepping
into a submodule and back in the same tab, or removing a profile not in use, puts nothing away.
A repository is put away when the last tab to have shown it closes, so a submodule a tab still
open once stepped into stays, as a tab switched away from does. A server's kind told to the
window, and a sign-in or sign-out, land only in their own tab and profile; under another
profile on the same repository the server is read again with that profile's token. A key
test's host question, and a merge step's refusal, are not asked in another tab, or over the
repository put away and opened again. A merge, rebase, pull or reset that follows a checkout is
not run once the repository was put away during the checkout. A commit refused once another tab is in front says so in
a toast and keeps its message. Stage all and commit, with another tab brought to the front while
it staged, stops there, staged, and says so in the tab it was asked in, and a fixup refused by
its hook says so there too. A request opened in one repository closes only its own form, and
not a new one opened since in the same repository; so does a submodule added, and an
interactive rebase stopping in a repository left closes no other's picker and says it stopped
under its own name; refused there, it says so in a toast naming it, not in the picker up. A
sign-in closes only the account sheet it was typed in, a submodule deleted only its own panel,
and only once it went, its refusal in a toast where another panel or the add form is up, and a
submodule added only its own form, likewise; and while a rebase list runs its picker stays up,
Cancel, the backdrop, Escape and the fold box all doing nothing. Another repository's picker is
not held by it, and one opened again in the same repository, after a tab switch closed it,
closes when the run ends, its list read from commits the run rewrote. A remote renamed and
given a new URL in one Save is edited in the repository it was saved in, both steps. Asked who the user is after a refused commit or merge step, the answer is
written into, and the step tried again in, only the repository it was asked for, while it is
still in front. A repository opened through a link, or by its `.git`, is put away by the same
rule as by its own path, and one still open in a tab not yet shown, through a link, by its
`.git` or a subfolder, is not put away until that tab turns out to show another repository,
none, or closes; opened again in a tab of its own first, it was. What such a tab holds is asked
of the engine as soon as a repository waits on it, and a host question for that repository
waits for the answer: asked at once, it went over another tab for a repository put away. The palette
offers only what acts on the window there, and Recover is not among it. That page has no
toolbar or status bar of the closed repository, and Preferences there leaves out the panes about
one repository. An item chosen from a menu once a dialog has come up beneath it runs nothing;
the menu closes.

## Profiles

Work repositories and personal ones on one machine, without either showing while the other is
being worked on. A profile owns the open tabs, the groups, the active tab and the recent list,
and carries a name, an email address, an ssh key and signing settings.

- Switching puts one workspace away and takes the other out. Everything the window is showing
  belongs to the outgoing repository and goes with it: the graph, the sidebar, the watcher, the
  terminal and the settings page.
- The identity is written into a repository's own config when one is cloned or created under
  the profile, so git and the command line see exactly what Coral does. A repository that was
  merely opened is never written to; the Profiles pane says who it commits as and offers one
  button to apply the profile there.
- Managed in Preferences: add, rename, recolour from the eight lane colours, remove. The last
  profile stays, since its tabs would have nowhere to go. Removing one forgets what it had
  open and touches no repository.
- Which branches are hidden, which git Coral runs, and every view preference stay outside a
  profile. The first belongs to the repository, the second to the installation, the third to
  whoever is at the window.

## Tabs

Shaped like a browser's: rounded above, flared at the base, and the current one wearing the
toolbar's own fill so the two read as one surface, with an accent line along its top edge.
Neighbours are parted by a hairline that fades wherever a fill already separates them.

Each tab carries a picture, which is a repository's nearest thing to a favicon. It is a branch
unless the tab's context menu was used to pick another from the twelve on offer, and it is drawn
in a colour hashed from the path, so a strip of tabs is as scannable as a browser's without
anyone having chosen anything. The choice persists per tab.

## Tab groups

Chrome's tab groups applied to repositories. Tabs stay individual; a group is a named, coloured
tray around a contiguous run of them, with its name on a chip at the leading edge.

- Create from a tab's context menu, from `Cmd+Shift+G`, or by dragging one tab onto another and
  holding. A popover asks for a name and one of the eight lane colours.
- Tabs drag into, out of, and between groups; a group moves as a unit by its header. A tab
  dropped inside a group's band joins it; dropped outside, it leaves.
- Clicking the group header collapses it to a chip; opening a repo in a collapsed group expands
  it.
- Group context menu: rename, change colour, new tab in group, fetch all in group, ungroup,
  close group, move group to new window.
- The chip shows an aggregate badge — repos with uncommitted changes, and ahead/behind totals.
  Hovering lists each repo with its branch and counts.
- Fetch-all-in-group runs one `git fetch --all --prune` per repo, concurrency capped at 3, with
  a single combined progress toast.
- The new-tab button sits after the last tab and sticks to the trailing edge once the strip
  overflows, so it is adjacent where there is room and reachable where there is not. The tab
  search stays outside the scrolling strip: it exists for the case where there are too many
  tabs to look through, so it must never be among them.
- Groups, tab order, colour, collapsed state and the active tab persist and restore on launch.
  A group whose repos are gone restores with those tabs marked missing, not dropped. Closing a
  group keeps it in "Recently closed groups".

Every open tab owns an engine, its watcher, and its graph rows. Tabs in a collapsed group keep
their engines and watchers alive so badges stay current. Graph chunks for tabs not shown in ten
minutes are dropped and rebuilt from the Rust row store on the next switch; the row store
itself is never rebuilt on a tab switch.

## The design system

`ui/src/styles/tokens.css` is the only place colour, spacing, type, shape and motion live.

**Surfaces** are a four-step ladder biased cool: the page a list sits on, the panels either
side of it, a control at rest, and one under the pointer. The window's ground is the panel
step, carried down from the toolbar. The commit list, a diff or the merge tool, the right
panel, the terminal and a Preferences pane are cards on it: the page step, a hairline edge
and the 12px radius, a space apart. The sidebar sits on the ground with no card, and the
splitters are the gaps between cards, drawing nothing until the pointer is on one. Depth is
layered surfaces and hairlines. A shadow appears only on something that floats free of the page and never scrolls —
a menu, a dialog, the palette, a toast — because a shadow on a row is a large soft fill
repainted on every scroll frame, and this window scrolls a million rows.

**Every surface carrying text paints its own opaque background.** WebKit antialiases text on a
composited layer with subpixel precision only where it knows what is behind it, so
`background: none` silently drops it to grayscale. See `docs/ARCHITECTURE.md`. The lane canvas
is the one deliberate exception.

**Shape** comes from a radius scale (3px for a mark, 6px for a control, 10px for a tab's
corner, 12px for a card or anything floating, and a pill), four named weights, one hairline
and a control height of 28px that menu and palette rows share. `ui/tests/style.test.ts`
rejects a literal radius or weight. A section in the sidebar, the right panel or a menu is
headed by a small uppercase label with tracking rather than a rule; a choice between two or
three views is a segmented control, a raised face in a sunken track.

**Type** is Inter for the interface and JetBrains Mono for anything git produced, both bundled
as latin subsets — 96 KB for three files. Ligatures are off: JetBrains Mono draws `!==` as one
glyph, and in a diff a reader checking whether a line says `!=` or `!==` should not have to know
how the face draws them. Six sizes and no more, plus one for lettering inside a disc or a badge,
which is sized to the shape holding it rather than to the reading scale.

**Icons** are one drawn set on a 24-unit grid, in `ui/src/app/icon.ts`, in the graph's own
vocabulary: a lane is stroked and a commit is filled. Generalised to the rest of the set that
reads as stroke the structure, fill the subject — a gear is stroked and its hub is solid, an eye
is stroked and its pupil is solid, a page is stroked and the line added to it is solid. The rule
is what gives a glyph somewhere for the eye to land; a set drawn entirely in hairlines of one
weight reads as grey noise at sixteen pixels, which is what the first attempt did.

The toolbar's glyphs are drawn at twenty pixels as one family, and use the metaphors other git
clients and the desktop have already taught: the caption names the action, so the glyph only
has to confirm it. They share one filled arrowhead. Pull lands an arrow in an open tray and
push lifts one out of it; fetch is the remote, a cloud, with the arrow leaving it; stash and
pop put the arrow into the lidded box the sidebar heads its stash list with, and the filled lid
is what keeps it from reading as pull's tray. Undo and redo are hook arrows, patch is a page
with a plus over a minus, which is how a diff marks its lines, and the terminal is a prompt in
a window.

Stroke weight is not stored with a glyph — `Icon.svelte` derives it from the size asked for, so
one on an eleven-pixel branch pill and one in a twenty-pixel button land on the same optical
weight.

**The mark** is one commit, the two branches leaving it, and the trunk carrying on past them:
a commit graph and a piece of coral, which is a thing that grows by branching. Four nodes, not
three, because three made a Y and a Y is the branch glyph. `Mark.svelte` is the one drawing;
the seven bundled application icons are generated from the same shape.

**The theme** follows the desktop and keeps following it, so a desktop that goes dark in the
evening takes Coral with it. The gear in the title bar opens a menu with Settings and the three
choices — light, dark, follow the desktop — with the one in force ticked; Preferences,
Appearance has the same three. There is no separate theme button: a moon beside the gear read as
its twin, and neither glyph said what it did.
