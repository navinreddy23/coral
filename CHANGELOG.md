# Changelog

## 2.0.2

### Changed

- serde_json 1.0.157, for RUSTSEC-2026-0649 and RUSTSEC-2026-0650.

### Fixed

- **`coral submodule-add` keeps the spaces a URL ends in**, as git does: `'/x/lib '` added the
  repository at `/x/lib` beside it.
- **A repository made from the start page opens only under the profile it was made under.**
  Made while another profile was taken up, it opened in that profile's tabs and recent list with
  the first one's identity and key; it now says where it was made, as a clone does.
- **A merge, rebase, pull or reset that follows a checkout is not run once its repository is put
  away during the checkout**, by closing its last tab or taking up another profile.
- **A branch or tag name git refuses is asked for again with git's reason**, and removing a
  working tree that has changes in it offers to remove it anyway. Both showed only the refusal.
- **A branch made from a commit starts at that commit** when another branch is named exactly as
  the commit's full id; it started at that branch's commit, in the window, the CLI and a new
  working tree's branch.
- **On Windows, the diff tool is handed the file named**, not another that a name holding `[`
  matches as a pattern.

## 2.0.1

### Changed

- **Force after a refused push forces only what was read, and leads only for your own work.**
  The window forced a branch with git's bare `--force-with-lease`, which trusts the
  remote-tracking ref as it is when the push runs. Any fetch while the question was open (the
  window's own timer, the terminal beside the graph, an editor) moved that ref, so a teammate's
  commit that arrived meanwhile was replaced. Force now reads the remote commit and the branch's
  tip once, when the push is refused, and sends exactly that: a fetch in between leaves the
  remote alone and says it moved, and a branch moved here since is refused before git is asked.
  It goes only where git's own push of the branch goes, never to another branch that
  `push.default=upstream`, a `remote.<name>.push` mapping or a fork's settings would name; the
  push menu's Force plans nothing under a remote's own push mapping, which a personal namespace
  fetched back under `origin/` made look like the branch's own name, nor where the fetch files
  another branch under the branch's tracking name, or the remote pushes to any URL it does not
  fetch from, one of several included, or with a URL emptied in its list; a URL
  `url.<base>.pushInsteadOf` rewrites for pushing, https to fetch and ssh to push, is the same
  repository. Where the remote pushes, or what it fetches into, is read again before the force,
  and a push URL added, or the remote pointed somewhere else, while the question was open
  refuses it, even between a path that is not UTF-8 and one spelled with its escapes. Nothing is
  planned where another remote's fetch files into the branch's tracking ref, as a fork's writing
  under `origin/` does, whether the fork is in the configuration or a file of its own in
  `.git/remotes` and however its destination is spelled, nor through a fetch refspec filing
  outside `refs/`, which git's fetch and `@{push}` read as two different refs, nor for a branch
  following two upstreams, an empty one among them, which git's own push refuses. Force is
  offered first, and Enter answers nothing, only when every commit it would replace was pushed
  from this clone, by you, and replaced since (an amend, a rebase, a reset); otherwise Pull
  comes first, as before.
- **`coral push --force-with-lease` plans and pins its lease the same way**, and refuses
  `--tags`, `--delete` and `--set-upstream` beside it. A forced tag is unchanged. A remote or
  branch named after `--` is never read as an option: `coral push origin -- --force` forced the
  remote's branch with no lease at all.
- **A `core.sshCommand` written by hand is a choice of its own in Settings → SSH.** One that
  named no key read as "the ssh agent": the key test ran a bare `ssh` instead, and saving the
  pane for any reason wrote plain `ssh` over it. It is now shown as written, tested as written,
  and kept by every save unless another choice is picked, at the app level and in a repository.
  Set to nothing, it says git cannot run it. A save over a setting given twice at its level
  replaces both, where git had turned the save away and kept the old ones.
- **Undo no longer offers to take back a push.** It moved only the remote-tracking ref here,
  said "undid push", and the remote kept every commit.
- Tauri 2.13; the toolchain is Rust 1.100.1.

### Fixed

- **A refused push asks only about what was refused, and about the branch that was sent.** A
  branch dragged onto its own remote branch pushed whatever was checked out instead; a branch
  pushed while another was checked out was offered a pull into the other; a tag turned away
  beside a branch that went through got the branch's question, and so did another branch a
  matching push sent, or a branch a server hook declined. A branch following another name than
  the one it is pushed to pulls from where it was pushed, not onto its upstream, and where the
  window cannot tell where the push went, or the remote pushes to any URL it does not pull from,
  as configured when the push is refused, it offers no pull: a fork's branch was pulled from
  `upstream` and the rejection taken down, and so was a branch pushed to a fork and to origin
  both, or to a push URL set in the terminal after the window opened. A partial clone, whose
  remote git lists with its filter after the URL, read as pushing somewhere else and was asked
  nothing at all, and could never force. A pull chosen after another branch was checked out in
  the terminal pulls nothing, where it rebased that branch, even before the window has seen the
  checkout, and so does a remote branch dropped onto its own branch, where it fast-forwarded the
  branch checked out instead. Enter on Cancel is Cancel. The rejection stays up through a pull
  that stops on conflicts, a force or a tag's Replace git turns away (with this tab in front or
  another), and a burst of later toasts, even when the newest goes by itself. A question asked
  over a menu or another question starts afresh, where Enter answered the old one, and a key
  meant for a menu still open over it, or the palette's Enter that ran the command asking it, no
  longer answers it: Enter on a tab menu's row pulled. A branch with a slash dropped onto its
  own remote branch is pushed, and one dropped onto a remote branch of its last part,
  `wip/login` onto `origin/login`, is no longer pushed beside it as `origin/wip/login`.
- **The pull a refused push offers pulls from where the push went**, even when the branch
  follows that very branch: an upstream changed in the terminal since was pulled instead, and
  the refusal taken down while the push was still turned away.
- **A branch pushed by name goes to the remote's branch of that name.** Dragged onto a remote,
  pushed from the remote's menu, or pushed to open a request, it was named at one end and git
  chose the other: under `push.default=upstream` a branch following `origin/main` went to main,
  and a `remote.<name>.push` mapping with a `+` forced it with no lease.
- **A branch named like a tag is pulled and pushed as the branch.** A pull of `v1.0` from a
  named remote brought down the release tag, and the toolbar's push to a chosen remote was
  refused as matching more than one.
- **A name or revision given to `coral` is never read as an option.** A branch or tag named `-f`
  moved the one named as where it goes, a rename from `-M` took another branch's name, `coral
  checkout -- -f` and a soft reset to `--hard` threw an edit away, a fetch from `--prune-tags`
  deleted tags only here, `coral rebase -- --skip` while a rebase was stopped dropped the commit
  and its staged resolution, as did `coral apply-patch --file=--skip` while a series waited, a
  log, line history or comparison from `--output=FILE` wrote over the file, undoing a checkout
  from a branch named `-f` moved the branch checked out to its commit, a patch from
  `--rev=--output=FILE`, or from a range starting there, emptied the file, as did the list of an
  interactive rebase onto it, a working tree added at `--no-checkout` was made with no files,
  and a code search in `--open-files-in-pager=…` or a tag asked of a remote named
  `--upload-pack=…` ran the command. `coral apply-patch --file=-` applies the file named `-`,
  which git read as its input and reported as already applied. Undo and redo refuse to go back
  to a branch named `@` or `-`, which git's checkout reads as HEAD and as the branch checked out
  before, where the reset after it moved the branch checked out to the other's commit. Blame and
  pull refuse a name starting with `-`, which git cannot be told is not an option there, and so,
  on a git before 2.43.1 such as Ubuntu 24.04's, do checkout, reset, search, cherry-pick and
  revert. `coral cherry-pick -` and `coral revert -` still mean the branch checked out before.
- **A request is opened only from a branch the remote has as it is here.** A push refused and
  answered with a pull left the remote's own branch of that name, and the request opened from it
  without the commits it was meant to carry, at once or on the next Create, which sent no push.
  Where the remote pushes is read again as the request is opened: a push URL added in a terminal
  since, which took the push the host turned away, left the branch looking pushed. A request
  opens once its push lands, and after a refusal that was answered, once the remote has the
  branch as it is here. A branch only behind its remote branch opens one at once, and a request
  whose push answers with another tab in front is not opened there. Where the remote pushes to
  several URLs, not all of them where it fetches, the push is made every time and the request
  opens only once it lands: git files the branch as pushed once any of them takes it, and the
  request opened from the host's own, which had turned it away.
- **Undo and Redo do a whole step or refuse and change nothing.** A step that cannot finish, on a
  lock another git holds or a branch another working tree has, leaves everything as it was and can
  be tried again. Nothing is undone while a merge, rebase, cherry-pick, revert or bisect is under
  way, nor while the rest of a cherry-pick or revert of several commits waits after its stop was
  finished with a plain commit, or once HEAD has moved in a way the step would undo under you, or
  while a `HEAD.lock` another git holds or one left behind stands, where the files were switched
  and HEAD was not. A step that moved a branch and checked it out, as checking out a request whose
  branch is here does, is undone, where git refused it every time and no step before it could be
  undone either. Undoing or redoing a checkout no longer moves the branch it goes back to when that
  branch has moved since, from a fetch or a commit in another working tree, which left what it
  gained on no branch; one deleted since is no longer taken for a folder of that name, which moved
  the branch checked out instead. A file git ignores where the undo puts a tracked one back refuses
  the undo, as an untracked one does, where it was written over, whatever bytes its name is made
  of, and so does an edit to a file marked `--assume-unchanged`. A step whose checkout hook fails
  after the switch, as git-lfs's does where it is not installed, is done, and one that fails after
  it can be redone. Undoing a stash no longer deletes every stash. A branch another working tree
  has checked out, is rebasing or will update is left alone, even once that tree has been moved
  with `mv`, and undoing a new working tree no longer deletes its branch. Checking out a remote's
  branch as a new one, or any branch made at another commit and checked out, can be undone, where
  it was refused every time over changes nobody had; and a tracked folder that a step made a file,
  or the other way about, is put back rather than refused over a file git did not track. A `coral`
  step that fails after switching branches can be undone, and one that fails after its checkout
  still deletes the branch it left, or leaves it for the redo. A submodule checked out where the
  undo puts a file back, at its path, above it or inside it, refuses the undo whatever its own
  status says, where git took its folder and everything in it; with `submodule.recurse` set, Undo
  no longer forced every submodule's files back over their edits, and a file or link standing where
  the index has a submodule refuses it too. A deleted branch comes back with all its settings, and
  one made again by hand since is not taken for it; a step that brings one back or deletes it is
  refused under a `config.lock`, where the settings were lost. In a reftable repository a stale
  lock refuses the step as a `HEAD.lock` does. A branch made since where the undo needs its name or
  its folder, `foo/x` beside a `foo` coming back, is refused before anything moves, where the
  branch the undo would have moved lost its reflog; and should putting back fail on a lock, the
  error names each branch gone with its commit. An ignored file standing where a skip-worktree
  folder was is no longer deleted. `coral pull`, `coral apply-patch` and `coral rewrite` are
  journaled, where `coral undo` after a pull took back the step before it. A stale
  `packed-refs.lock`, a branch's own lock, a linked working tree's reftable lock or the index's
  refuses the step before anything moves, where the files switched and the branch stayed, or a
  renamed branch lost its reflog. A rebase stopped and aborted in a terminal no longer blocks every
  undo after it, and a patch series stopped and aborted comes to nothing, however often it stopped.
  A stale lock on the branch the undo goes back to refuses it before anything moves, where the step
  was done and said it failed. Undoing a pull into a new repository, or a checkout from an orphan
  branch, takes away what it brought rather than leaving it staged, and keeps what was staged there
  before it, where every file `git checkout --orphan` kept staged was deleted; such an undo, and a
  commit redone, refuse over an ignored file or a checked-out submodule where they put files back,
  as every other undo does, where the file was written over. A file staged and in no commit where
  an undo or redo puts a file at its folder, takes away a file named as that folder, or puts one
  beneath it once it is gone from the disk refuses the step, where it was lost without a word,
  unless it is just what the step puts there, and a link to a file holding what the step puts there
  is no longer taken for that file and written over. A branch named `refs/heads/...` checked out in
  another working tree is no longer deleted under it. Undo works before the first commit and on a
  detached HEAD; a commit or merge undone beside other edits keeps them, and a commit redone brings
  its files back rather than staging the change in reverse. `coral undo` after `coral commit` keeps
  the commit's change staged, as Undo in the window does, where it put the files back as they were
  before the commit. A continue that commits and then stops on the next commit is recorded, where
  Undo stepped past the commit it made.
- **A submodule or file whose name holds `[`, `*` or `?` is named literally.** Removing `lib[1]`
  also removed `lib1`, the diff tool opened on `pages/[id].tsx` also opened `pages/d.tsx`, and a
  deleted `lib[1]` stayed declared in `.gitmodules`. The merge tool, whose own script expands
  such names, is not handed them.
- **The ssh key test stops when nothing answers**, after a minute, and says whether a key was
  offered and left unanswered, ssh was still signing with a key the server would take (a
  security key waiting for a touch, a token waiting for its PIN, or the agent asking to
  confirm), the server stalled after signing in, or nothing connected; a key from a file the
  server took and then left waiting is the server not answering, and a key that failed to sign
  before ssh went on to ask for a password is said to have failed. A remote URL beginning with a
  dash is no longer read as an option.
- **A key a dialog takes is the dialog's alone.** Ctrl+Enter that ran a command from the palette
  or picked a tab from the tab search also committed the staged files, and Ctrl+Shift+Enter
  staged everything first; Escape in the palette or the code search also closed the find bar
  beneath.
- **Keys reach only the dialog on top.** Ctrl+Z under a question undid the operation behind it,
  and arrows and letters moved and staged under the scrim; Escape in the palette closed
  Preferences beneath it too, and so did Escape in a menu, the tab search, the icon picker or a
  profile's name being edited, losing what was typed in the sheet; the palette, Preferences and
  the shortcuts sheet could open beneath a question and take the keys there. Escape closes the
  interactive rebase list and the palette wherever the focus is in them, and leaving a profile's
  rename no longer renames it. Ctrl+/ over a dialog no longer selects the whole page. Enter
  answers no question that loses something. Over the request form, a review or Preferences, the
  palette and menus offer nothing that would open beneath it, and under any dialog the gear's
  Settings, Manage profiles, the status bar's logs and update and the new-tab button open
  nothing; the new tab took the place of a half-written request. A question puts away every menu
  open, the tab bar's and a diff's too, and the tab search and the icon picker, where Escape
  there cancelled it; it is drawn above a sheet that was open when it came, where the branch
  clean-up sheet covered it and took its keys. A question that comes when a push, pull or switch
  ends, while you are typing in the terminal or a field, takes no Enter or Space until it has
  been up half a second with no key pressed, and starts on none of its buttons, where the next
  space pressed "Pull and rebase" and an Enter ending a terminal command trusted an unknown host
  key. The same goes for the offer to stash around work in the way of a pull, deleting a tag
  from a remote, forcing a working tree's removal and folding a fixup in, and the name of a
  branch for an issue, asked once the host answers. Such a question starts on itself rather than
  in its field, keeps a space or a newline typed there, and keeps Shift+Tab inside it, where the
  focus went to the sheet behind. On Linux, Shift+Tab stays inside every dialog, where it went
  to whatever was behind it. Every key counts toward the half second, a Tab going round inside
  it, and an arrow walking a list behind it that a staging finished meanwhile had put the focus
  on, where the Enter after it answered Pull and rebase; a staging that finishes under a
  question leaves the focus where it is. Clean up branches and the host account no longer open
  beneath a question, the tab search or another sheet that came while they were being read.
  Closing a question asked over another, or one that put a menu away, gives the keys back to
  what had them, where they fell to the window and Ctrl+Z undid the last operation.
- **Keys act only where you are looking.** Committing and staging or unstaging everything answer
  a field only in the commit box, where Ctrl+Enter in the code search committed the half-written
  message. Over the start page, the new tab's or the one left when the last tab closes, no key
  acts on a repository behind it, where Ctrl+Z undid there out of sight and Ctrl+Shift+S staged
  everything; the palette offers only what acts on the window there, where Recover checked out
  in the repository behind, and no shell starts for the repository whose tab closed last. That
  page has no toolbar or status bar of the closed repository, whose Undo was a click away, and
  Preferences there leaves its ssh, signing and repository panes out. A submodule's key read
  landing under a question no longer takes the focus behind it. Closing the last tab puts its
  repository away, as taking up another profile does: Recover left open closes with it, and a
  question about a pull or a refused push, a host never seen before, or a clean-up sheet, still
  on its way no longer comes up over the start page to act in the closed repository, which is no
  longer watched behind it. Nor over the same repository opened again by then, where a refused
  push was forced or a request opened with the other profile's token. Closing a repository's
  only tab while other tabs stay open puts it away the same way. Telling the window what kind of
  server a repository is on opens its sign-in only over that repository's tab, where over
  another the token typed was checked against that tab's host, and a sign-in or sign-out that
  answers after another tab came to the front lands in its own; a key test begun before taking
  up another profile on the same repository asks nothing once it has. Nor does one whose
  repository's only tab closed beside others. A sign-in, sign-out or server kind begun under one
  profile lands only under it, a merge step answered after another tab came to the front acts
  only in its own, and a commit refused there says so and keeps its message, where the message
  was cleared as if committed. Ctrl+Shift+Enter with another tab brought to the front while it
  staged commits nothing more and says so, where it committed, or amended with, the first
  repository's message in the other. A fixup refused after another tab came to the front says
  so, a request opened in one repository no longer closes the form open in another, nor a new
  one opened since in its own, and a repository opened through a link or by its `.git` is put
  away as by its own path, and not while a tab not yet shown holds it. A name given after a
  refused commit or merge step goes only into the repository it was asked for, while it is in
  front, where it went into the one chosen meanwhile and the commit was made there. A submodule
  added no longer closes another repository's form, and an interactive rebase stopping no
  longer closes another's picker, and is named as its own repository's; refused, it is said in
  a toast naming its repository, not in the picker in front. A host question for a repository
  closed beside tabs not yet shown waits to learn whether one of them holds it. A sign-in closes
  only the account sheet it was typed in, a submodule deleted or added only its own panel or
  form and only once done, and an interactive rebase's picker stays up while its list runs,
  its fold box, Cancel and backdrop doing nothing, where it was left up after the run offering
  the list again; another repository's picker is not held by it. A remote renamed and given a
  new URL in one save is changed in its own repository, where a tab switch while the rename ran
  wrote the URL into the other repository's remote. A key file chosen for a profile goes into
  that profile's form alone. The start
  page coming up beneath Preferences leaves the keys in Preferences. An item chosen from a menu
  after a sheet came up beneath it runs nothing, where Settings… or Compare… opened under the
  sheet and took its keys.
- **The branch clean-up sheet deletes only in the repository it listed.** Finished after another
  tab came to the front, it deleted the same names there. The commit file menu opens only on the
  tab it was asked from. In the rebase list S picks squash rather than staging a file, and S
  down a tree of changes stages each file in turn, where it skipped every other one.
- - **An answer lands only where it was asked.** A key file chosen in the clone form goes only to
  the profile it was chosen for, and a clone begun under one profile and done once another was
  taken up is not opened there, where it joined that one's tabs with the first's identity and key.
  A commit that lands after another tab came to the front leaves the message being typed there, and
  so does a merge step. A submodule panel shows only its own submodule's commit and key. The pull
  offered after one that diverged, or had work in the way, goes only into the branch it was for,
  where a checkout in a terminal while the question was open had that branch rebased. A key browsed
  to while the keys are being listed stays listed, and is offered after a restart.
- **The terminal keeps what it showed** when it is hidden or its tab is left, shows its first
  prompt without a key being pressed, types into one shell after a restart, and shows a
  character that arrived in two pieces whole. Start the shell again pressed twice shows the new
  shell's prompt, where the first press wiped it. A restart shows nothing the shell it replaced
  wrote, however much of it was still being drawn and whatever it left half-written, and keys
  typed after a shell exits go nowhere, even when it exits before the window has started
  listening. A tab closed while its shell was starting or restarting no longer leaves that shell
  running, a tab back meanwhile gets a shell, a repository opened through a link keeps its shell
  across tab changes, and a tab coming up no longer takes the keys from an open menu. A key
  typed in the terminal runs none of the repository's actions, where Ctrl+Shift+S staged every
  file and Ctrl+Shift+U threw away a staging built hunk by hunk, and Ctrl with a digit changes
  tab there as everywhere else, where the shell got an Escape or a Delete. Clean up branches
  from the palette over Preferences opens again.
- **Settings read each level as git does, the files it includes and all.** An `includeIf
  "gitdir:..."` for one repository in your own config is no longer shown as every repository's
  setting, nor written there for all of them by a save, however deep in included files it is. A
  save no longer writes over every credential helper but the last, and a save that would change
  a key kept in an included file is refused, naming the file, where it was half written and left
  signing broken. The openpgp program is whichever of `gpg.program` and `gpg.openpgp.program`
  git reads last, is changed and cleared under that name, and the include rules weigh the two
  names as one. Changing only the signing format leaves every program as it was, where it wrote
  the old format's program under the new one's name or cleared the new one's. A format picked in
  the form shows that format's own program, where the old format's program listed keys for the
  new one and made a key with it. A profile naming only a signing key keeps the repository's
  other signing settings. Applying a profile that names no ssh key keeps the repository's own
  command, one with an email alone keeps the repository's name, and a profile is applied whole
  or not at all, and writes everything ahead of an include where the repository's name had been
  emptied, where it wrote past it and was refused half way.
- **The ssh and signing panes save only what you changed.** A setting changed in a terminal
  since the pane was read is left as it is now: a command written since was unset by a save of
  the credential helper, and saving the signing pane for every repository wrote `commit.gpgsign
  = false` after an `includeIf` that turned signing on for work repositories, and they stopped
  signing. A key that git would read from an include instead of where the save writes it, or
  that an include would bring back once cleared, is refused with the file's name, as is a
  repository setting this working tree's own `config.worktree` overrides. A repository's signing
  form shows what applies there, where it showed the app level's settings and a save of the tags
  box turned off signing an include had turned on. "Follow every repository's settings" drops
  every credential helper the repository lists, and so does emptying the helper in a
  repository's form, which is refused, naming the file, where the helper the form showed is one
  an included file lists, which git would go on asking, or where git asks another last since,
  which the form never showed; a helper changed there replaces the one the form showed, not one
  added in a terminal since. A helper typed into the empty field goes after git's empty reset
  entry, where it replaced it and the helpers it turned away answered first, and following the
  app level again is refused where it would bring an included helper back. A helper typed where
  the form showed none goes after one added in a terminal since, where it replaced that one.
  Following the app level leaves a helper, key or signing setting only an included file sets,
  where it was refused whole, and is refused, naming the file, over a command only an included
  file sets, which git would go on signing in with; drops the repository's own helpers ahead of
  an include that lists one, and says where a setting the working tree's own `config.worktree`
  holds is, where the command there went on being used. With both `~/.config/git/config` and
  `~/.gitconfig`, a save for every repository is refused where the first sets the key, itself or
  through an `includeIf`, where git reads it: written to `~/.gitconfig`, it took over every work
  repository, which signed in with the personal key; a `~/.gitconfig` that is a link to the
  other file is one file, not refused against itself. It drops every format's signing program
  too, where another format's came back with the next change of format. `coral signing-set`
  changes only what it names, where it unset the rest and commits stopped being signed.
- **Opening a submodule keeps the shell of the repository its tab belongs to**, with whatever
  was running in it, where it was closed.
- **The ssh and signing settings save nothing before the repository is read**, so a tab change
  no longer wrote one repository's form into the next, nor does an ssh save still checking its
  key when another tab comes to the front. A signing key generated for every repository is set
  on the app level as it is, and as an openpgp key with the program that made it, never the
  program kept for ssh signing; the keys listed after are openpgp's, even in a repository that
  signs with ssh itself, and only in the repository the key was made in. The signing pane lists
  the keys of the level and format it shows, where All repositories offered the repository's ssh
  keys under its own OpenPGP format. An ssh key generated or browsed to is chosen only in the
  repository whose form asked for it.
- **A branch dropped onto another merges or rebases into that branch.** One checked out in the
  terminal while the question was open took the merge instead; it is refused now.
- **The window names a ref so git cannot read it as another.** A tag's Checkout switched to a
  branch of the same name, Merge and Rebase onto a branch `v1` took the tag `v1`, and resetting a
  branch to `origin/foo` took a local branch called `origin/foo`. A branch named `@` or `-` is not
  checked out from the window: git reads them as HEAD and the branch checked out before, and the
  reset to its remote that followed moved the branch HEAD was on. The same goes for a branch
  dragged onto another, fast-forwarded or made to track a remote branch, and for a commit with no
  branch, merged or rebased onto by its whole id. A branch only on the remote is checked out as a
  branch of its own, where a tag of its name was checked out detached, and a branch is dropped only
  onto a branch. A branch dropped onto a remote branch brings nothing in and says why: only a push
  moves a remote branch, where it was checked out detached and the merge refused, or a local branch
  named like it took the merge. A tag or remote branch whose full name a branch or tag also answers
  to is refused, where git checked out a branch called `refs/tags/v1` in place of the tag, or wrote
  a tag's files into the index and then failed.
- **A name is a name, and a path typed in a folder is that folder's.** `coral checkout docs`,
  with no branch of that name, put the folder back as committed over its edits. `coral apply-patch
  --file fix.patch` run in a subfolder applied the top level's `fix.patch`, and `patch --out`,
  `worktree-add` and `worktree-remove` read their paths at the top level too. `coral reset docs`
  with no branch of that name unstaged the folder; `coral checkout` given a full commit id went to
  a branch named for it; `--` is refused as a name. Every command that takes a path reads it from
  the folder it was typed in, where `discard`, `stage` and `take` in a subfolder acted on the top
  level's file of the same name; so do `stage --edited` for its file, and `clone`, `submodule-add`
  and `ssh-test` for a key. An empty path is refused: `coral discard ''`, or a shell variable left
  unset, threw away every edit. `foo/`, and `.` typed in `foo`, name the folder alone, as git reads
  them, where a file `foo` the index still held was written back over the folder that replaced it,
  with the new work in it. An undo back to a detached HEAD lands on the commit, not on a branch
  named for it, and one that carries files back no longer stops part way beside a file named for
  its commit.
- **A repository's signing program is saved for the format the form showed.** A format set in a
  terminal after the settings were read had the program filed under that format's name, over a
  program the form never showed. Keys listed again by hand in one repository's pane no longer
  appear in the next one's, and a key chosen with Browse lands in the form it was chosen for. A
  program emptied after switching formats, or typed as the old format's, is saved, where it
  passed for one left alone, and a key generated after a switch no longer pins the program the
  repository inherited. A switch of format alone saves no program where `config.worktree` names
  another than the repository's own file, where that one was saved as the new format's. Where
  `config.worktree` sets the format or program, the form shows the one git signs with, and a key
  for another format is refused, where it was saved as no change and every signed commit
  failed. `coral signing-set --key` there sets the key for the format git signs with. A
  failed key listing no longer stays once the keys are read.
- **A repository watch ends when another takes over.** Every tab switch left the old one holding
  its inotify watches until its repository next changed; enough switches used up the user's
  budget and the window stopped following the terminal.
- **A repository whose remote renamed its default branch draws again.** After a `fetch --prune`,
  `origin/HEAD` was left naming the pruned `origin/master`, and the graph refused to draw
  anything at all.
- A signing program that cannot be started says so, where it read as malformed git output.
- **A submodule's own `core.sshCommand` stays** when the superproject chooses no key, where
  every update unset it, and so does a key or the agent chosen in the submodule's own settings;
  a command Coral handed down is still cleared once it is dropped. A key the superproject sets
  in its working tree's `config.worktree` is handed down, and a submodule whose `.git` git does
  not take for a repository is handed nothing, where its key replaced the superproject's own
  command; nor is one reached through a link, which git will not use, where the clone it led
  to, one of the user's own, had its command replaced, nor a repository at a path `.gitmodules`
  names that is not a submodule in the index.
- **Deleting a submodule takes its own clone**, found by its name, where the clone under its path
  went: after a `git mv`, or one added with `--name`, that was another submodule's, with its
  unpushed commits. The key pinned to it stays, for another working tree or branch that still has
  the submodule, where deleting it in a linked working tree took the main one's pin; a submodule
  added by that name with no key chosen drops it, where it was handed the deleted one's, unless
  another working tree still has one by the name. One `.gitmodules` no longer declares takes the
  clone its folder points into, where another undeclared one's could go, a copy of such a folder
  takes none, where the clone the first works in went, and a name like `.` takes none, where
  every submodule's clone went.
- **Leave it deleted keeps a conflicted submodule that has work in it**, as git does, where its
  folder went with uncommitted edits and files of its own in it; so does one your side dropped,
  as after a rebase onto an upstream that dropped it, and one holding its own repository, even
  in an ignored folder, a bare repository, or an edit marked `--assume-unchanged` or
  `--skip-worktree`. A submodule folder that is a link, or is reached through one, is refused,
  where git emptied the folder
  it pointed at, and so is taking a side there, which moved the repository it led to. Ours or
  Theirs on a submodule takes the side's commit, where a branch named like its id was taken. A
  submodule deleted on one side is said to be, where both sides were said to have moved it.
- **A clone of `x/.git` is named `x`, as git names it**, where it was named nothing and went to
  the folder chosen for it; a bundle file's clone loses `.bundle`, a run of spaces in the name is
  one, only git's own spaces come off its end, a name of other spaces is kept as git keeps it, and
  `.git` alone, or a source ending in `:`, is refused. `coral clone --into` a relative folder, and
  `coral init` or `clone` with `--repo` naming a `.git`, land in the folder named, where the clone
  went a second time further down and the new repository inside `.git`.
- **`coral stage`, `unstage` and `discard` with `--file` and no `--hunk` are refused.** They acted
  on every change in the repository. `coral clone ../x.git --into projects` reads the source from
  the folder it was typed in, `spell -F` reads its file from the folder `--repo` names, a search in
  a subfolder reads `:!` and the other magic from there, and `submodule-add` with a URL like
  `../lib` is refused outside the top level, as git refuses it, however it is spaced. `coral op
  skip` during a merge says a merge has nothing to skip, where git's refusal came back as a stop.
  `coral conflict-resolve` refuses a path with no conflict, where `--delete` removed a mistyped
  path's file, and `--how edited` staged one's working copy over what was staged; `coral take`
  writes none of its paths when one is not there; and `submodule-init lib/` initialises `lib`, as
  `conflict-resolve sub/` resolves the conflicted submodule `sub`. `coral take --stash` refuses a
  path the stash never had, where a file committed since was deleted with its edits, and takes a
  folder, the top included, from both the stash's tracked and untracked files, where its new files
  were deleted. `coral signing-set --format` refuses a format git does not have, where a misspelt
  one replaced the repository's with openpgp, and `submodule-add` keeps the spaces a path ends in,
  where a repository already at the trimmed path was taken in.
- `coral op abort` and `continue` end a cherry-pick of several commits that stopped with only
  the rest of its commits waiting, where they said nothing was in progress; skip and abort are
  refused there while anything is staged, which git would unstage.
- An interactive rebase opened on one range and then another no longer lists the first range's
  commits. A renamed word is marked however far its line is indented. The key form no longer
  says a passphrase cannot be added later.

### Known issues

- `coral submodule-add` drops spaces at the end of a URL, so `'/x/lib '` adds `/x/lib`, as the
  path did before this release.
- A repository made from the start page while another profile is taken up opens under that
  profile. It keeps the identity and key of the profile it was made under.
- A branch dropped onto another and merged into it is still merged if its repository is put
  away while the checkout before the merge runs.
- A branch or tag name git refuses is not asked for again with git's reason, and removing a
  working tree that has changes in it does not offer to remove it anyway: both only show the
  refusal.
- A branch made from a commit starts at another branch's commit when a branch is named exactly
  as the first commit's full id.
- On Windows, the diff tool opened on a file whose name holds a `[` can be handed another file
  that the name matches as a pattern.

## 2.0.0

### Changed

- **Commits are listed by date, newest first across every branch, as GitKraken lists them.**
  A branch worked on this week is near the top however long the branch merged before it was.
  On a Raspberry Pi kernel tree, rpi-7.4.y and rpi-7.3.y were 1,074 and 25,588 rows down, under
  a stable release merged into rpi-6.18.y, and are now the 4th and 14th rows. Each branch's
  commits in one run, as before, is the other choice under Settings → Appearance → Commit order.
  Changing it walks the open repository again.
- **`coral graph` lists by date too.** `--topo-order` gives the order it used before, and
  scripts that relied on it need the flag.
- **A branch's line runs on to its commit while the column has room.** By date a branch's
  commits can be thousands of rows apart, and its line used to stop 500 rows after it was last
  drawn to. Lines are now given up only where more than eight are open, the furthest from their
  commit first, and never within a hundred rows of the commit they lead to. Where a history is
  that crowded, as the Linux kernel's is everywhere by date, the column still holds 31 lanes,
  drawn tighter; GitKraken draws about a hundred there and scrolls sideways.

## 1.9.5

### Added

- **The activity log names the keys each ssh connection offered, and which one signed in.**
  A fetch, pull, push, clone or submodule update now writes a line per connection: who it
  signed in as and where, the keys ssh offered in order with their fingerprints and whether
  each came from the agent, and how it ended: signed in with one, every key refused, or the
  server would take a key ssh could not sign with. This is read from ssh's own log rather than
  from the settings, so it says what really happened even when `~/.ssh/config`, the agent or a
  `GIT_SSH_COMMAND` decided. A background fetch writes it the first time and then only when the
  key changes or the connection fails. A clone's lines are in the log of the repository it made,
  and a failed clone's in the application log. `coral fetch`, `pull` and `push` print the same
  lines, a failed one included. When ssh is set to log only errors (`LogLevel ERROR`), Coral
  leaves it untouched and says why no key is named. On Windows the log names the configured key
  instead.
- **Test this key, in Settings → SSH.** Tries the key the form holds, saved or not, against
  every ssh remote of the open repository, and says for each whether it signed in and can read
  the repository, signed in as an account that cannot, or was refused, with the keys offered.
  A host not seen before asks first, as a fetch does. `coral ssh-test [REMOTE] [--key PATH |
  --agent]` does the same from the command line.
- **A repository can use the ssh agent when every other repository is pinned to a key.**
  "This repository signs in with" now offers what every repository uses, the local ssh agent,
  or a key of its own. Choosing the agent cleared the override before, so the repository went
  on using the app-level key. Its submodules are handed the same choice.

### Fixed

- **Another repository's tags, branches or remotes can no longer appear in the one in front.**
  Switching profile, or tab, while a large repository was still being read showed the other
  repository with the first one's tags in its sidebar, and remotes, the merge tool, the bisect
  bar and the repository's tools could be left pointing at the repository that had been left,
  so acting from them acted on the wrong one. Nothing was written into the other repository's
  git, but deleting a tag from a remote during a profile switch could have deleted the
  same-named tag from the other repository's remote. Every panel now loads and acts only for
  the repository in front.
- **Each profile keeps its own tabs.** A tab opened just as the profile changed was added to the
  profile switched to, and deleting the profile in use brought its folder back with its tabs.
- **A folder that is no longer a repository does not open the one around it.** A submodule
  taken out with `deinit`, or a folder whose `.git` was deleted, showed the enclosing
  repository's graph, tags and actions under the folder's name.
- **The view follows HEAD after a reset.** "Reset master to origin/master", and the commit
  menu's resets, left the selection on the commit the branch had been on.
- **Coral says when `GIT_SSH_COMMAND` or `GIT_SSH` in its own environment overrides both ssh
  levels**, rather than showing a key git does not use.
- **A key whose path holds "-i" reads back whole.** A key such as `~/.ssh/work-id` or
  `deploy-infra`, pinned at either level, read back cut short at the second "-i", so Settings →
  SSH named a key that does not exist and a submodule was handed that path and could not sign
  in.
- **"No key chosen" says what it comes to.** The clone form, a profile and the submodule panel
  offered "Whatever the agent offers", while a clone with nothing chosen used the key every
  repository is pinned to. They now name it: "What every repository uses: work".
- **A save that finishes after another repository is opened stays with the one it was for.**
  Saving SSH or signing settings and switching repository before it came back showed the first
  repository's settings in the second's form, where saving again would have written them there.
- **A clone's lines in the activity log can be read.** "Clone …: started" and "finished" were
  filed under the folder the repository was cloned into, which no tab shows; they are now in
  the new repository's own log.

## 1.9.4

### Fixed

- **Rebasing a branch moves that branch and no other.** Every rebase started from the commit
  menu, the palette, a branch dropped on another, or "Move the commits above this onto…" also
  moved every other branch on the commits it replayed. With A and A-rebase on one commit,
  rebasing A-rebase onto main rebased A as well, so the copy kept to compare against was gone,
  and a branch on an older commit of A went with it. Other branches now stay where they are,
  as they do when git rebases in a terminal. To have a stack of branches carried along by these
  rebases, set `rebase.updateRefs`, as in a terminal; one undo still puts every branch back.

## 1.9.3

### Changed

- **Every toolbar action is named under its icon, and the row sits on the window's centre.**
  The toolbar was a run of bare icons against the breadcrumb, named only in their tooltips.
  Each action now carries its word under the icon, the whole stack is the button, and the
  terminal joins the row as a group of its own; the two panel toggles stay at the right edge.
  Pull's and Push's choices hug their buttons as one control. Neither a branch name nor
  stepping into a submodule moves a button. On a narrower window the words close up, and below
  1080 pixels they go, leaving the icons and their tooltips; inside a submodule the breadcrumb
  shows its names without the small labels over them rather than cutting all three.
- **The toolbar's icons are redrawn as one set**, in the shapes other git clients use: pull and
  push an arrow into and out of a tray, fetch an arrow leaving the cloud, stash and pop an arrow
  into and out of the stash box, patch a page with a plus over a minus, the terminal a prompt
  in a window.
- **A dialog opens below the toolbar**, so the rebase list and the folder picker no longer cut
  across the words under its icons, and on a short window nor do the palette, clean-up or
  account dialogs.

## 1.9.2

### Fixed

- **Undoing a rebase that stopped takes it back in one step.** A rebase that stopped on a
  conflict or at an `edit`, perhaps amended there, and was then continued took three undos, and
  the first left HEAD detached on the rewritten commit with no rebase in progress. One undo now
  puts the branch back where it was, with any branches the rebase carried along, and an aborted
  rebase leaves nothing of itself to undo. Anything else done at the stop, such as a stash or a
  new branch, stays an undo of its own.
- **Choosing another tab leaves the caret where it was.** Once `/` had been used to filter the
  branch list, every tab chosen afterwards put the caret back in the filter; once Ctrl+Shift+M
  had been used, every return to the working copy put it in the commit message. The arrows, S
  or U typed next went into the text field. Each is now answered once, and `/` and
  Ctrl+Shift+M show their panel when it is away rather than waiting for it to come back, and
  do nothing while a dialog or the start page is in front.
- **Each stop of a cherry-pick or revert of several commits puts its own message in the box.**
  The second stop kept the first commit's message, and an edit made there was committed as the
  second commit's.
- **A branch made in a bare repository is made.** New branch and "Create branch here" asked git
  to check the branch out, which a bare repository cannot, and failed with "this operation must
  be run in a work tree", leaving no branch at all.
- **A tab whose folder was moved, renamed or deleted says so**, with Try again and a way to
  close it, rather than git's "not a git repository" across an empty page. Put back and tried
  again, the repository opens and the tab is no longer struck through.
- **The clone form no longer says a key is pinned when none is chosen.**
- **Naming a branch or a tag from a commit's menu shows an example** of what to type.
- **A file the working copy cannot read is named plainly**, rather than with git's two lines
  about `open()` and hashing run together.
- **"Move commit up" and "Move commit down" say why they are greyed out**, and Move up is greyed
  out on the newest commit rather than offered and then refused.

## 1.9.1

### Changed

- **Every stash on the stack is drawn in the graph**, beside the commit it was taken on, so any
  of them opens there and its changes can be read. Only the newest was drawn; the older ones sat
  in the sidebar greyed out, "not in the loaded graph". A stash git can no longer read whole is
  left out rather than stopping the graph.
- **LFS locks are read again after each fetch**, yours or the timer's, so a file somebody else
  locked shows as locked without reopening the repository.
- **A notice about another tab's repository names it.** A push left running in one tab can fail
  after another is in front, and the failure waits to be dismissed; it now says which repository
  it is about whenever the window is showing a different one, the Start page included.

### Fixed

- **What is started in one tab stays in that tab.** An action left running in one tab — a push,
  a fetch, a checkout — that finished after another was chosen read its repository into the
  window showing the other one; the steps of something larger, such as taking changes along to
  another branch (stash, check out, put back), ran their later steps in whichever repository was
  in front; and a question or a panel left open over another tab, chosen from the keyboard or
  beside a sheet, deleted, reset or checked out there what had been asked about in the first.
  Each now finishes where it began, the toast naming its repository, and choosing another tab
  puts away a question and the panels about the one being left.
- **Undo no longer refuses over a file git does not track**, such as a scratch note, unless
  putting the files back would write over it: the commit it lands on has something at the same
  place, a file where an untracked folder now is or the reverse included.
- **A pull can be undone straight after it.** In a clone, `origin/HEAD` names `origin/main`, and
  putting both back failed with git's "cannot lock ref"; it worked only once a later fetch had
  moved `origin/main` again. A local branch kept as another name for one is passed over too.
- **Undoing a commit leaves the remote's branches where a fetch during it put them.** A fetch on
  the timer that landed while a commit was made, or a merge or rebase continued, was undone with
  it.
- **A patch that does not apply says it stopped, and why**, rather than "complete" over an empty
  list, and Continue with nothing staged says so instead of git's hints, on a branch with no
  commits yet as well.
- **A refused Continue, Skip or Abort says why.** The message was set and then cleared by the
  read that followed.
- **A cherry-pick of a change already on the branch says there is nothing left to record**, with
  Continue held back, rather than "Nothing is conflicted. Continue when you are ready." The
  notice says it the same way, without git's commands to type.
- **An interactive rebase that stops at an `edit` says where it stopped and what comes next**,
  rather than "Every file is resolved", and the window reloads for it — with work put aside by
  autostash, and after a change made at the stop before, as well.
- **During a bisect, a cherry-pick, merge or pull that lands has finished.** It was reported as
  not completed, and a merge git refused there was shown as stopped rather than failed.
- **Deleting a submodule after giving it a new URL deletes it.** The URL change left
  `.gitmodules` unstaged, so the delete emptied the submodule and then refused to remove it.
- **A submodule update that partly failed says which were updated** and which were not, rather
  than "update 2 submodules failed" when one of them was; a host nobody has trusted yet is still
  asked about.
- **A rebase still runs after Coral is upgraded in place.** The sequence editor was named after
  the replaced binary, "coral-app (deleted)", until a restart.
- **A tab after a tab group stays after it** across a restart, rather than moving in front of it.
- **"Add a remote…" opens the form that adds one**, not the first remote's details.
- **A new folder's menu and its delete question say folder**, and that everything in it goes.
- **A diff with no lines says why**: only whitespace changed while ¶ leaves it out, or an empty
  file was deleted, rather than "No line changes."
- **The clone form follows a profile's key** when it changes with the Start page open.
- **The spell-checker leaves the branch name in git's own merge summary alone**, as it does the
  quoted one: `into rr-two` underlined "rr".
- **A branch tip right under a root commit starts in a lane of its own**, so an orphan branch
  and the branch above it no longer read as one line.
- **`coral --version` and `coral --help` succeed.** They exited 2 and answered `"ok": false`
  under `--json`, as though they had been typed wrong.

## 1.9.0

### Changed

- **Branches turn one way.** A branch's line runs straight down its own lane to the commit it
  left from and turns into that commit on that commit's row, as GitKraken draws it, so a branch
  is seen to start where it did. A merge still leaves its commit sideways and turns down into
  the branch it brings in. A branch's oldest commit used to hook left into the main line between
  two of its commits, so corners turned both ways and a branch seemed to grow out of the middle
  of the line.
- **A commit several lines lead to sits in the leftmost of them**, so every branch turns into it
  from the right and the line it is on keeps its lane.
- **The line you are on keeps lane 0**: HEAD and its first parents, and above HEAD its branch's
  upstream when a fetch has left that ahead, or else the commits HEAD's line runs straight on
  into, a team's main line of merges included. The newest tip used to take lane 0, so an old
  unmerged branch could push `main` into lane 1 for the whole graph. A detached HEAD, from a
  checked-out tag or an old commit, keeps `main` straight above it, and during a bisect lane 0
  stays with the branch the bisect started from, so the lanes keep still as HEAD moves.
- **A branch that left its line far below** — more than 100 rows down, as every subsystem
  branch in the kernel does — runs eight rows on down its own lane and stops, rather than
  turning sideways into the line to its fork. Held all the way down, such lines filled every
  lane of the kernel's column; as eight-row tails the graph is no wider than before.
- **`coral graph` draws the graph** in box characters with the same corners, and `--json` gives
  each row the lanes entering it and the lanes turning into it.

### Fixed

- **In a crowded graph a line could stop short of its commit or run on into another one.** A
  line a merge had joined was given up as though nothing had used it since it was first drawn,
  so a merge's line could stop with its parent right under it; a lane taken back from a full
  column carried its old line on into the new one's commit; and the kernel's 66-parent octopus
  handed seven lanes it had joined to seven more of its parents. Every row of the kernel's
  graph, 1.5 million of them, now has each line ending at its own commit or stopping above it.
- **The first screen of a large repository is laid out as the full walk lays it out.** Below row
  76 it filled every lane, and every line there moved when the full walk landed.
- **A bisect no longer says good and bad were swapped when they were not.** A good commit beside
  the bad one rather than under it, like the other merge of a criss-cross, is a verdict git
  takes, and git had found the first bad commit while the window refused it.

## 1.8.0

### Changed

- **The arrow keys walk the list that has the focus.** A file clicked in a commit's list, in the
  working copy's lists, in the merge tool or in a file's history, or a branch clicked in the
  branch list, takes the arrows: ↑ and ↓ (and j, k, Home and End) move between its rows and open
  the file or show the branch they land on, and → and ← open, shut and step through folders. The
  arrows used to move the selected commit in the graph whatever had been clicked. The row the
  keys are on is outlined, and the graph's selected commit drops its tint while a list has them.
- **Escape closes an open file and gives the keys back to the graph**, and closes a code search
  or a new tab's start page the same way. Whatever is open over the window — a menu, the
  palette, Preferences, a sheet — still takes Escape first.
- **Enter or → on the graph goes into the selected commit's files**, opening the first, so a
  commit, its files and their diffs can be read without the pointer.
- **S and U move on down the list.** On a working-copy file they stage or unstage it and land on
  the next file, so a list can be staged file by file; on a folder they act on everything in it.
- **F6 and Shift+F6 move between the panes** — the branch list, the graph or the open file, the
  files, the terminal — which is also the way out of the terminal, whose shell takes Tab.
- **Every close control is the same red ×.** There were twenty-one, at five sizes, most in the
  grey of the buttons beside them. The one that closes a file, a sheet, the terminal, a search or
  the current tab is red at rest; one repeated down a list is grey until pointed at. Each says
  what it closes, and where Escape does it too.
- **A click in an open file gives it the keys**: the arrows, Page Up and Down, Home and End
  scroll it and j and k step a line. ↓ pressed there used to walk the commits and close the file.

### Fixed

- **A dialog takes the focus when it opens and keeps Tab inside.** The focus stayed on the button
  behind it, Tab walked the toolbar under the scrim, and on a question with no default answer
  Enter pressed that button.
- **Closing the palette, Preferences or a sheet hands the focus back** to where it was, rather
  than to the page, where the next arrow moved the graph hidden under an open file.
- **Tab reaches every control.** Stage and unstage beside a file, the eye and menu beside a
  branch, and the × of an inactive tab showed only under the pointer and could not be reached
  from the keyboard. The focus ring shows on the selected file, the checked-out branch and the
  working copy's row, where a shadow of their own had hidden it.
- **The header over an open file wraps** rather than cutting off its × when zoomed in or narrow.
- **A commit's open file has its name on the row's tint**, not in a white box.
- **The open file carries a bar in every list**, so it is not told from a hovered row by hue alone.
- **From an accessibility audit of every surface**: accent words on the accent tint read at 4.2:1
  in the light theme and now 5.4:1; the pull and push menu buttons and the copy buttons beside a
  commit's id are 24-pixel targets; the terminal lifts a colour a program asks for when it would
  be unreadable on its ground; the diff is no longer announced as a table cell by cell.

## 1.7.0

### Changed

- **Building Coral needs Rust 1.95 or newer**, and the toolchain the gate runs on is 1.100.0.
- **Tauri is 2.12 and gix 0.91.** The graph's walk was timed against the kernel before and after
  the move and is unchanged, as are the updater, link opening and the window itself under
  WebKitGTK. dirs is 7 and sha2 0.11, and the interface's build takes svelte 5.59, vite 8.4 and
  vitest 5.

### Fixed

- **A file the window names is that file, not a pattern.** git read every path Coral handed it as
  a glob, so `pages/[id].tsx` also meant `pages/d.tsx`: discarding the route file threw away
  changes to its sibling, deleting it as new deleted an untracked file beside it, and marking it
  resolved staged a sibling still full of conflict markers. Staging, stopping tracking, taking a
  version, the diff and the file's history reached the sibling too.
- **A keyboard menu shows which row has focus.** Opened with the Menu key or Shift+F10, or
  stepped through with the arrows, the focused row had no mark in WebKitGTK, and Enter ran an
  item nobody could see was chosen.
- **The window keeps noticing files changed outside it.** Edits from a terminal could stop
  showing until the tab was opened again: a read still answering when its tab closed left the
  window ignoring the watcher, and a change that came during a read was dropped.
- **"Read it anyway" on a huge file no longer freezes the window.** A 900,000-line diff held it
  for minutes; it draws in under two seconds.
- **A click during a fetch on the timer goes ahead.** It waited for the fetch, which has no
  timeout, so a host that never answered held every click; the fetch is stopped instead. Undoing a
  pull no longer refuses because a later fetch moved `origin/main`.
- **Stopping a fetch, pull or push is not reported as a failure**, and closing the window stops
  one still running, where a fetch to a host that never answered outlived the window with its ssh
  connected.
- **A rebasing pull over uncommitted work offers to stash around it**, as a merging pull already
  did. git refuses a rebase over any uncommitted change, in words that name no file, and the
  pull ended in git's message.
- **"Fetching…" in the status bar keeps its mark beside the word.** The mark took a line of its
  own and pushed the word half off the bottom of the window.
- **Clean up branches deletes a branch merged here even when its upstream lacks it**, rather than
  stopping on it with the rest undone, and one undo brings back what each branch followed as
  well as the branch. A merged branch named like a tag is listed by its own name.
- **Updating every submodule keeps to the ones git would update.** A clone made with
  `--recurse-submodules` for one had the others cloned and switched on as well, one switched off
  with `submodule.<name>.active = false` was moved and switched back on, and a `.gitmodules`
  entry whose submodule was gone failed the whole update.
- **A submodule added where `.gitmodules` still names one is added**, with its key and the
  submodules inside it, rather than reported as nothing new.
- **Fetching more of a shallow clone works with two remotes.** git passed neither the depth nor
  `--unshallow` on to the fetch of each remote, so both succeeded and fetched nothing.
- **A moved tag stays annotated, with its message.** Fast-forwarding a tag made it lightweight,
  and under `tag.gpgSign` sent a plain tag to be signed.
- **Undoing a mixed reset over a commit that added a file works**, rather than being refused for
  changes that were the commit's own.
- **One short id in `.git-blame-ignore-revs` no longer stops every blame** with "invalid object
  name".
- **Before the first commit, amend is off and discarding a staged file deletes it.** Amend ended
  in git's "You have nothing to amend", and discarding stopped with "could not resolve HEAD".
  The file menu offers no stash there, as the toolbar already did not.
- **A tab on a linked working tree lists the main one, not itself**, so its own tab no longer
  offers to remove the folder it is showing.
- **"Whole file" in a file's history brings back the history it opened with**, not the commits
  older than one picked from the lines' history.
- **A file past the size guard leaves the files beside it whole.** One generated file in a commit
  or a range made every file in it "too large" with nothing shown, in `coral diff`.
- **Ctrl+Shift+Tab goes to the previous tab on Linux**, where WebKitGTK reports the key as
  "Unidentified".
- **"Viewing N refs" leaves out the refs hidden from the graph**, and says "1 ref".
- **A tab whose remote is on no host says so plainly** on the Start page, rather than "remote URL
  could not be parsed".
- **Skipping 1 listed** stays on one line in the blame header beside a long "Before …".
- **Spelling keeps every word added at once**, and a word list with a stray non-UTF-8 byte no
  longer fails every check.
- **A long failed transfer with non-ASCII in its output no longer crashes**, and two transfers of
  one repository, one stopped as the next began, no longer stop each other.
- **`coral --help` says what take and discard do.** Take carried discard's description, which
  said the opposite of what take does.

## 1.6.3

### Fixed

- **A host ssh has never connected to is asked about, not refused.** Coral runs ssh with no
  terminal, so the question ssh asks the first time it meets a host, "Are you sure you want to
  continue connecting?", could not be asked. A clone, fetch, pull or push to a new host failed
  with only "Could not read from remote repository", whichever key was chosen. It showed as a
  clone that failed and a later pull with the same key that worked, once something else had
  connected to the host. Coral now names the host and the fingerprint of the key it presented,
  and asks whether to trust it. On Trust, ssh itself checks that fingerprint against the key the
  host presents and records it in its own `known_hosts`, and the operation goes ahead. A host
  whose key has *changed* is never offered: ssh refuses it, as before, and now says why. A fetch
  the window starts on its own never asks. From the command line, `unknown_host_key` names the
  host and the fingerprint, and `coral --trust-host-key 'HOST=FINGERPRINT' <command>` trusts it.
- **ssh's own reason reaches the message.** git reports every ssh failure as "Could not read
  from remote repository", and the line ssh wrote before it was dropped: "Host key verification
  failed", "Permission denied (publickey)", a host name that does not resolve, a key file that
  will not load, a host key that has changed. It is now shown above git's.

### Security

- **url is 2.5.9**, for RUSTSEC-2026-0592: `Url::origin()` on a deeply nested `blob:` URL
  overflowed the stack.
- **cookie is 0.18.3**, for RUSTSEC-2026-0594: private cookie nonces could repeat across
  processes that fork. It comes in with tauri.

## 1.6.2

### Added

- **Add a submodule.** The Submodules section is now in every repository with a working tree,
  not only in one that has submodules already, and its dots — or "Add one" when it is empty, or
  the palette — open a form for the URL, the path, a branch and the ssh key to reach it with.
  The path fills itself in from the URL as git would choose it, until one is typed. The
  submodule is cloned, any submodules inside it are cloned too, and `.gitmodules` and the
  submodule are staged for the commit that records them. A path on this machine is warned about
  before git refuses it: git keeps the file transport from submodules unless
  `protocol.file.allow` says otherwise, and Coral leaves that as git sets it.
  `coral submodule-add <url> [path] [--branch] [--ssh-key]`.
- **Initialise submodules, and the ones inside them.** A repository cloned without its
  submodules says so in the status bar — "2 submodules not initialised" — and one click clones
  them. The section, a row's menu, the submodule's own panel and the palette offer the same,
  named "Initialise" rather than "Fetch a working copy". Initialising takes nested submodules
  with it, as `git clone --recurse-submodules` does, and touches only the submodules it names:
  one already cloned and moved on purpose is left where it is. "Update every submodule" is
  still there for moving them all back to the commits this repository records.
  `coral submodule-init [paths…] [--remote]`.

### Fixed

- **A submodule that cannot be cloned no longer leaves the others empty.** git clones every
  submodule it is asked to update before it checks any out, and one failed clone abandoned the
  rest: a submodule that only needed checking out was left with nothing in it and every file
  staged as deleted, and no later update put the files back. Each is now updated on its own,
  and the one that failed is reported once the rest are done.
- A submodule cloned or emptied from a terminal shows as such without reopening the repository.
- The submodule panel says why git refused a change in the panel itself, as well as in the
  toast; the line was cleared by the reload that followed the failure before it could be read.
- Choosing another tab while a repository was still opening could leave the new tab blank,
  saying only "Cannot read properties of null".

## 1.6.1

### Added

- **Spelling in the commit message.** Words the dictionary does not know are underlined in the
  summary and the description as you write, once typing pauses, and never the word still being
  typed. A right-click on one, or the Menu key with the caret in it, offers what it might have
  been, Add to dictionary and Ignore. Code in backticks, indented and fenced blocks, paths, file
  names, identifiers, mixed case, the `core:` prefix and the trailers at the end are left alone,
  and so are git's own words — rebase, worktree, reflog, fixup. US English unless Preferences →
  General says British English, or off. Nothing is ever refused for its spelling. The
  dictionaries are built in, so it works the same on every platform, and added words are kept in
  `words.txt` beside Coral's settings. On the command line, `coral spell` checks a message from an
  argument, a file or stdin — a commit-msg hook can hand it `.git/COMMIT_EDITMSG` as it is — and
  `coral spell --add` adds a word to the same list.
- **Code in colour.** A diff, a blame and a file are coloured by what the code is — keywords,
  strings, comments, numbers and constants, names and types, markup — in six muted colours, so a
  diff's own tints are still what the eye goes to. Each holds 4.5:1 on every background code is
  drawn on, in both themes. The language comes from the file's name, among twenty-five, and the
  colours from the whole file rather than the lines a hunk shows, so three lines from inside a
  block comment read as a comment. A file over a megabyte or twenty thousand lines stays plain,
  and Appearance → Syntax colours turns them off.
- **The whole file.** A File tab beside Diff, Blame and History shows the file as the commit has
  it, as the index has it for a staged change, and as it is on disk for an unstaged one, read
  again when it changes there. A file the commit did not touch offers "Show the file" where it
  used to stop. "Save as…" there, and on a file in a commit's list, writes it out byte for byte
  as git has it.
- **Search the code at a commit.** Ctrl+Shift+F, the palette, or "Search code at this commit…" on
  a commit's menu: as text or as an expression, with case or without, under the paths given. The
  lines found are listed under their files with the match marked, and one opens the file at that
  line, with closing it going back to the list. A search stops at five thousand lines and says
  there were more. `coral grep <pattern> [--rev] [-E] [-i] [-- paths]`.
- **The lines between hunks.** Each gap in a diff — before the first change, between two, after
  the last — opens twenty lines at a time from either end, or all at once, numbered and coloured
  like the rest.
- **Blame goes back.** A commit's chip in Blame shows it in the graph, blames the file as it was
  before that commit, or copies its id. Before it is where git says the lines came from, under
  the name the file had there, with your line kept in view and Back to return. A repository's
  `.git-blame-ignore-revs` is looked past without any setting, and the header says how many
  commits that skips and names them on a click. `coral blame --every-commit`.

### Changed

- Blame builds only the lines on screen, as side by side does, rather than a table row for every
  line of the file. The kernel's MAINTAINERS, 31,031 lines, is drawn a third of a second after
  git's own blame finishes.

### Fixed

- **Ctrl+Z in a text field no longer undoes the last commit.** Undo, redo and Ctrl+↑/↓ are left to
  the field being typed in.
- **The summary's character count shows while the summary is being typed in** on Linux, where
  WebKitGTK painted the focused field over it.
- Next and previous change in the inline diff never stopped at a change that only removed lines,
  and could stay on one added line for good.
- Switching a diff to side by side opened it away from its change: a file changed only at line
  6,000 opened at 4,500.
- Going to a commit from a branch in the sidebar, from a ref's "Show it in the graph" or from a
  blame left the staging panel up when the working copy had been selected.
- A blame of a file of a few hundred megabytes read it whole into memory, twice, before drawing
  anything. A file past 32 MB is refused first, as the image view already did.
- A `blame.ignoreRevsFile` configured but missing failed the whole blame with "could not open
  object name list". The blame goes ahead and the header says the list is missing.

## 1.6.0

### Added

- **Fetch on a timer.** The repository in front of you is fetched every ten minutes while the
  window has focus, and straight away when it gets focus back after longer than that. Preferences
  → General sets Never, 5, 10 or 30 minutes, and a repository can ask for its own interval, or for
  none, under Repository (`coral.autoFetch`). A fetch on the timer is not added to undo, never
  makes a click wait, and says nothing unless it fails, once, on the status line. While it runs
  the status bar says "Fetching…", and a click there stops it.
- **Open a commit on its host.** "Open on GitHub", or whichever host it is, sits beside "Copy link
  to this commit" in a commit's menu, and as a button beside the commit's id in the details panel.
- **Compare with the working tree, or one ref with another.** "Compare with working tree" on a
  commit's menu lists every tracked file that differs between that commit and what is on disk,
  staged or not. "Compare <ref> with…" on a branch or tag's menu picks the other end from the
  palette and measures from where the two parted, with the tips instead and Swap a click away.
  The panel names both ends, and each file opens its diff between the same two. On the command
  line, `coral diff --since <rev>` and `coral compare <a> <b> [--merge-base]`.
- **Fetch more of a shallow clone.** A shallow clone says so in the status bar, beside its commit
  count, and the chip fetches a hundred more commits of history or all of it; both are in the
  palette too. `coral fetch --deepen <n>` and `--unshallow`.
- **Take a file back.** In a commit's file list, "Take this version" and "Take the version before
  this commit" put that file in the working copy, unstaged, so it reads as an ordinary change. A
  file in a stash can be taken the same way, untracked ones included. Replacing changes of your
  own asks first, since it cannot be undone. `coral take`.
- **Make a branch from a stash.** For a stash that no longer applies where you are: a new branch
  at the commit it was taken from, with it applied there and dropped. If changes of your own are
  in the way, the window says so before doing anything. `coral stash branch`.
- **Sign-off and co-authors.** The commit panel has a "Sign off" box the repository remembers
  (`coral.signOff`), and co-authors as chips, typed as `Name <email>` or picked from who has
  written here lately. Each becomes a `Co-authored-by` trailer. `coral commit --co-author`,
  `coral authors`.
- **Clean up branches.** From the palette or a local branch's menu: a sheet of the branches merged
  into the current one, ticked, and of those whose upstream is gone but which hold commits of
  their own, unticked under a warning. They are deleted as one step, and one undo brings them all
  back. main, master, develop and trunk are never offered. "Stop tracking" on a branch's menu
  forgets its upstream. `coral merged`, `coral unset-upstream`.

### Changed

- Four pixels of page part each commit row from the next, rather than two.

### Fixed

- No web link opened in the installed app: a pull request's page, the release page in About,
  everything else that leads to a browser. The window was allowed to call the opener but given
  no addresses it could open.
- "Make one at …" in the sign-in dialog did nothing when clicked. It opens the host's token page.
- An action that failed partway through left what it had already done out of undo, and the
  window showed things as they were before it. It is journaled whether or not it finished, and
  the window reads the repository again after a failure.
- Two transfers of one repository stopped each other. A second one is refused while the first
  runs, and an action of your own started during a fetch on the timer waits for it.

## 1.5.0

### A quieter window

The window showed more than anyone reads at a glance. This release takes things out of the
commit list and the side panels rather than adding to them. Nothing behaves differently: every
click, key, menu and drag does what it did.

- **One line per commit.** A row in the commit list shows the commit's summary, its age and its
  id. The body used to run on after the summary as a dimmed `a | b | c` to the edge of the row;
  it is one click away in the details panel.
- **Commits stand apart.** Two pixels of page part each commit's row from the next, so a run of
  commits on one branch reads as a stack of rows rather than one block of colour. The branch
  lines run on through the gaps, and every row keeps its height.
- **One typeface per row.** The `smb/client:` or `ui:` a summary leads with is dimmed in the
  row's own face, no longer set in the code face.
- **Larger type.** Every text size is a pixel larger. The right panel now opens at 360 pixels
  rather than 340, so the staging panel's heading still fits on one line; a width you dragged
  is kept.
- **The branch panel.** A rule divides each section from the next. The count beside each
  heading is a plain number, no longer in a grey pill. Every branch, tag and stash is marked
  with its kind, and the branch checked out keeps its tick. An empty stash list shows its 0
  rather than "Nothing stashed."
- **The commit details.** The summary and the message share one bordered box. The message is
  set in the interface face, with its line breaks kept, instead of the code face. Below the box
  are who wrote the commit and when, "authored" and the date; the address is in the name's
  tooltip. A long message scrolls inside the box, so the author and the file list stay in view,
  and the box grows when the divider under it is dragged.

## 1.4.1

### Added

- **Choose an SSH key from anywhere.** The clone form, Settings → SSH and a profile each have a
  button that opens a file picker for the private key, for a key kept outside `~/.ssh`: in
  Documents, on a USB stick, wherever Windows put it. A key chosen this way is offered in every
  key list afterwards, across restarts, until its file is gone. A profile's SSH key can now be
  set in the profile itself; until now nothing on screen could change it.
- A chosen file is checked before git is pointed at it. The public half, a PuTTY `.ppk` (with
  how to export it from PuTTYgen), a missing file or anything that is not a private key is
  refused with the reason, and a key other users can read is flagged, since ssh refuses those.
  A path typed into Settings → SSH is checked the same way when it is saved.

### Fixed

- On Windows the key list was empty: it looked in `$HOME/.ssh`, and Windows does not set `HOME`.
  It now reads `%USERPROFILE%\.ssh`. The same went for SSH signing keys.
- A key path typed as `~/.ssh/...` in Settings → SSH was written into the command with the `~`
  inside quotes, where no shell expands it. It is expanded when the command is written.
- An editor or a custom action opened from a file on Windows was handed `C:\repo\src/a.rs`, half
  in each separator. It now gets the platform's own.
- A line picked in a diff to stage on its own was drawn as a short box over the line numbers.
  The bar for picking lines in Blame, new in 1.4.0, had the same class name as a picked line, so
  its layout applied to the line as well.

## 1.4.0

### Added

- **In changes**, a button in the find box that searches what each commit added or removed
  rather than what it says about itself. It writes the `code:` qualifier the box already read,
  warns that it reads every diff, counts the seconds while it runs and can be stopped without
  losing the query.
- `coral find`, the find box from the command line, qualifiers included.
- **History of some lines.** In Blame, click a line number and Shift-click another, and
  "History of these lines" lists only the commits that changed them, followed back across
  renames and moves the way `git log -L` follows them. "Whole file" goes back.
  `coral log --path F --lines 12,20` is the same from the command line.
- **Fixups.** A commit's menu has "Fix up with the staged changes", which records them as
  `fixup! <its subject>` and offers to fold the fixup in there and then. The interactive rebase
  picker folds every `fixup!` and `squash!` commit under the commit it names, as
  `git rebase --autosquash` does, with a switch to lay them out as plain picks instead.
  `coral commit --fixup REV` and `--squash REV` are the same from the command line.
- **Move commits onto another base.** "Move the commits above this onto…" on a commit below
  the tip replays only the commits above it onto the branch, tag or commit you name, leaving
  it and everything below it behind: `git rebase --onto`, the way a branch cut from a feature
  branch moves to main without the feature. `coral rebase ONTO --from REV` from the command
  line.
- **Edit a hunk before staging it.** "Edit…" on an unstaged hunk opens its new side as text;
  what you leave there is what is staged, and the file on disk keeps its own lines — take a
  debugging line out of the commit without taking it out of the file. The old side is never
  edited, so an index that has moved since is refused rather than written to.
  `coral stage --file F --hunk N --edited PATH` from the command line.
- **Reuse recorded resolutions (rerere).** Preferences has a Repository pane, and its first
  switch is `rerere.enabled`: git records how each conflict was resolved and resolves it the
  same way when it comes back. The conflict tool marks a file resolved that way, says the file
  on disk already holds the answer, and keeps it with one button instead of rebuilding the
  conflict from the index. `coral rerere --on` / `--off` from the command line.
- **Status caches.** The Repository pane switches git's untracked cache
  (`core.untrackedCache`), which on the kernel's working tree takes a full status from about
  215 ms to about 80 ms, and git's own filesystem monitor (`core.fsmonitor`) where git was
  built with one; the usual Linux builds are not, and the pane says so rather than offering a
  switch that would make every status fail. `coral status-cache --untracked on` from the
  command line.
- **Sparse checkout.** The Repository pane shows which folders a sparse working tree holds and
  picks them from the repository's own tree, read a level at a time; a ticked folder brings
  everything inside it, as git's cone mode does. "Check out everything" undoes it. The clone
  form can start with only the files at the top, which with file contents on demand is the
  cheapest way into a repository the size of the kernel's. `coral sparse --set …`,
  `coral sparse --off`, `coral folders` and `coral clone --sparse` from the command line.
- **Open a file outside Coral.** Every file's menu has "Open in editor" — the command line set
  in Preferences, Tools, with `{path}` and `{line}` filled in, or the desktop's own choice
  when none is set — and "Open in diff tool", which starts git's configured `diff.tool`. A
  conflicted file can be handed to git's `merge.tool` from the conflict tool, and is staged
  when the tool says it was resolved. Both run beside the window rather than under it, so a
  merge tool left open for an hour holds nothing up. `coral difftool`, `coral mergetool` and
  `coral tools` from the command line.
- The diff tool and your own actions are read when a repository opens, so the menus offer
  them straight away rather than after Preferences has been visited.
- **Your own actions.** Preferences, Tools keeps command lines of your own, each about the
  repository, a commit or a file, with `{commit}`, `{short}`, `{branch}`, `{file}`, `{path}`
  and `{repo}` filled in as single arguments. Repository actions are in the command palette;
  commit and file actions are under Run in those menus, and commit ones in the palette for the
  commit selected. They run by id, never as a command line the window sends, and never through
  a shell; what they print goes to the activity log and the end of it to a notice.
- **Zoom.** `Ctrl =`, `Ctrl -` and `Ctrl 0` scale the whole window, text and lanes together,
  in steps from 80% to 200% that keep the rows on whole pixels; Preferences, Appearance has the
  same, remembered. The terminal's text size is set there on its own and changes in place,
  keeping the scrollback.
- `.mailmap` is honoured in the graph, the commit details and file history, as it already was
  in blame: someone who committed under several names and addresses reads as one person, with
  one picture. On the kernel that is the 989-line map its maintainers keep.

- **Gitea and Forgejo, Bitbucket Cloud and Azure DevOps**, beside GitHub and GitLab: their
  pull requests in the sidebar with their checks, opened, reviewed, commented on, approved or
  sent back for changes, and checked out as `pr/N` — from `refs/pull/N/head` on Gitea, and
  from the request's source branch on Bitbucket and Azure DevOps, which publish no ref for one.
  Pushing over https with the token works for each, under the user name each one wants.
  Azure DevOps remotes in all three spellings are understood, and its requests are quoted
  `!12`, as it writes them. A self-hosted server Coral cannot place by its name — a Gitea or
  Forgejo can be called anything — shows its name in the status bar with "what is this?",
  and saying what it runs is remembered for that server (`coral host-kind HOST gitea` from the
  command line). Bitbucket takes a repository access token, or an Atlassian API token pasted
  as `email:token`.

- **Issues.** A commit's message links the issues and requests it names, written the way its
  host writes them — `#12`, `!7` on GitLab and Azure DevOps, `AB#12` for an Azure work item —
  and lists the issues it names with their titles and whether they are still open; what the
  summary line names is listed under it, since the summary is what folds the message. `ABC-123`
  links to an issue tracker kept elsewhere once its address is set in Preferences, Repository
  (`coral.issueUrl`). "Create a branch from an issue…" in the command palette names the branch
  for the issue's number and title. `coral issue N` from the command line.

- **Open requests across your tabs.** The Start page lists the pull and merge requests still
  open in every repository open in a tab, each asked of its own host at once, drafts marked,
  and says which repositories have no host or no sign-in rather than leaving them out.

- **Draft a commit message with Claude**, off until turned on in Preferences, Experimental,
  and only on your own Anthropic API key, kept in the keyring. A Draft button beside the
  message box sends the staged diff and the last few commit subjects, and puts the answer in
  the box to read and change; a message already being written is not replaced without asking.
  A staged change too large to send is refused with a sentence rather than cut short. It asks
  `claude-opus-5-5` by default, with Anthropic's own fallback if that model declines.
  `coral draft-message` from the command line.

- **Languages, begun.** Preferences, Appearance has a language choice — as the desktop is set,
  English, or German — and the toolbar, the Preferences navigation, the commit box and the
  status bar follow it, plurals included. The rest of the window is still English, and says
  so beside the choice; the German was machine-written and wants a native speaker's reading.

### Fixed

- Applying a patch that is already there says so, instead of reporting a change it never made.
- A GitLab merge request is written `!42`, as GitLab writes it, rather than `#42`, which there
  names an issue.

## 1.3.0

### Resizing and folding the right panel

The right panel's sections can be resized and folded, and are remembered across restarts.

- **Working copy:** the unstaged list, the staged list and the commit message box each fold
  to their heading by clicking it. The dividers between them can be dragged, nudged with
  the arrow keys, and reset with a double-click.
- **Folded message box:** it keeps its commit button. The shortcut that puts the caret in
  the message opens the box first.
- **Commit view:** the message and its files scroll separately, with a divider between
  them. A long kernel merge message no longer pushes the file list a screen down. Either
  part folds away.
- **Spacing:** the dividers inside the panel carry a visible grip. File rows follow the
  density setting rather than sitting twenty pixels apart.

### Dependencies

1.2.11 was tagged with these and never published, so they arrive here.

Every Rust crate is at its newest version compatible with the Rust 1.88 floor, among them tokio,
reqwest, rustls, serde_json and clap; Tauri moves to 2.11.6. Tauri 2.12 needs Rust 1.90 and
waits for a release that raises the floor. The interface's build and test tools are updated,
and happy-dom, which only runs under the interface's tests, goes to 21 for two security
advisories.

## 1.2.10

From a working day with a teammate: one clone driven in the window, the other from the shell,
sharing a remote and an LFS server.

### Pulling with uncommitted work in the way

A pull that git refuses because it would overwrite uncommitted changes asks whether to stash
them, pull, and put them back, rather than ending in git's message. If they clash with what
came in, the clash is marked in the files and the changes stay in the stash. The merge tool
names that side "your stashed changes"; it was "the incoming change", beside the branch name
on the side that had just been pulled.

### A rejected push with a merge on the branch

When a push is refused, or a pull finds that both sides have moved, and the branch has a merge
the remote has not seen, the way past it offered first is to pull and merge. Rebasing, which was the only pull on offer, replays what
the merge brought in as new commits and asks its conflicts again. Both are offered either way.

### Checking out with uncommitted work in the way

A checkout that git refuses because it would overwrite uncommitted changes asks what they are
for: taken along to the branch being checked out (stashed, checked out and put back, with any
clash marked in the files and the stash kept), or left in a stash. It ended in git's message.

### Pushing with the token you signed in with

Signing in to GitHub or GitLab in the status bar now also lets git push and fetch over https
with that token. It was used for the host's API alone, so a push to an https remote found no
credential and failed asking for a user name on a terminal it could not use. Coral's
credential helper answers with it when git has nothing stored for the host, and does not keep a
second copy, so signing out still signs git out.

### Opening a request from a branch the host does not have

A pull or merge request opened from a branch that has never been pushed says so, and its
button pushes the branch first. The host refused it with a validation error in its own words.

### Picking lines and folders

- Shift-click picks every changed line between it and the last one clicked, and a picked line
  is drawn in a deeper shade of its own green or red. Telling a picked line from an unpicked
  one was a matter of a slightly thicker stripe, the same green as an added line.
- A folder in a commit's files has a menu: copy its path, or, at the checked-out commit, stop
  tracking everything in it and ignore it. A `build/` folder committed by mistake could only be
  stopped file by file.

### Fixed along the way

- A commit picked from a file's history no longer offers "Stage hunk", "Discard hunk" or line
  picking. The buttons counted hunks in the working copy's diff, not the one on screen, so
  "Discard hunk" over an old commit threw away a different, uncommitted hunk for good.
- Leaving a file's history for the Diff or Blame tab goes back to the change the panel was
  opened on. The Diff tab went on showing the last commit picked in the history.
- Staging or discarding part of a file shown whole, or by picked lines in it, acts on what is
  on screen. The engine counted hunks in the file's usual diff, so it staged a different part.
  While whitespace is ignored, partial staging is not offered at all and the hunk says why:
  "Stage hunk" there staged every change in the file, the hidden whitespace ones included.
- Discarding a file that also has something staged says that the staged part goes too.
  Discarding goes back to the last commit, and the question said only that.
- Redoing a soft or mixed reset leaves the changes staged or unstaged, as the reset did.
  Redo matched the files to the commit whatever the reset had been, so a soft reset came back
  as a hard one, and on a branch of its own the work it had kept was left only in the reflog.
- Ctrl+W on a new tab closes the new tab. It closed the repository tab the new one had been
  opened from. Ctrl+Tab and Ctrl+Shift+Tab step off a new tab to the first or last tab, where
  they changed the repository underneath and left the start page showing over it.
- The README and the website no longer say the keyboard shortcuts can be rebound. They are
  GitKraken's, and Ctrl+/ lists them.
- A branch that is only behind what it follows offers "Fast-forward main to origin/main" in
  its menu, without checking it out. The panel showed it behind, and the only way to bring it
  up to date was to check it out and pull.
- Merging `origin/main` named the incoming side "origin/HEAD" in the merge tool, in every
  clone, because `origin/HEAD` points at the same commit.
- Several commits cherry picked without committing leave every one of their messages in the
  commit box, oldest first. Only the last one's was there.
- A commit the branch already holds no longer offers to be merged or rebased onto. Merging it
  did nothing, and a plain rebase onto it flattened any merge made since.

## 1.2.9

### Stop tracking a committed file

A tracked file's menu in the staging panel, and a file's menu in the checked-out commit's
files, offer "Stop tracking and ignore it": the file leaves the repository, stays on disk and
goes into `.gitignore`. It asks first, and says what nobody expects: the next commit records
the file as deleted, and everyone who pulls it has the file deleted from their copy.

### Cherry pick or revert several commits at once

Ctrl-click picks commits one by one and Shift-click a run of them. Two are compared, as
before; three or more are listed, and right-clicking any of them cherry picks them all oldest
first or reverts them all newest first. A set with a merge in it says why it cannot.

### Notes on commits

A commit's note, from `refs/notes/commits`, shows in its details, and a commit's menu adds,
changes or removes one. The dialog says that `git push` sends notes only when asked. Notes no
longer appear in the graph: `refs/notes/commits` was drawn as a branch over a row reading
"Notes added by 'git notes add'", and commit search looked through them.

### Git LFS: tracking and locks

A file's menu has an LFS submenu. It puts the file, or every file of its kind, into LFS,
setting LFS up in the repository first when it is not; a file already in LFS is not offered
it. Where the repository keeps something in LFS, the same submenu locks a file for editing,
unlocks it, or forces somebody else's lock off after saying that their work may be lost.
Locked files carry a lock in the staging list and in a commit's files, in the accent colour
when the lock is yours. Locks are read from the LFS server with a time limit and only for a
repository that uses LFS.

### Pull request reviews

A pull or merge request's menu opens its review: the conversation, comments on lines of the
diff with their file and line, and every approval and request for changes, in the order they
were made. From there a comment can be left, the request approved, or, on GitHub, changes
requested. On GitLab an approval is recorded where GitLab counts approvals.

### Fixed along the way

- A question with a box for several lines no longer covers its own explanation with it.
- A message edited in the commit box while a merge, cherry-pick or rebase waits is the one
  the commit gets when it continues. Continuing used git's prepared message whatever had been
  typed over it, so renaming a squash there was silently undone.
- A commit that is not on the checked-out branch no longer offers to be reworded, dropped,
  moved or rebased from. Each was refused, and rewording only after a new message had been
  typed for it.
- Cherry picking several commits at once says it records one commit for each.

## 1.2.8

### Ignore a file from the staging panel

An untracked file's menu has an Ignore submenu: the file itself, or every file with its
extension. A wholly untracked folder can be ignored as a folder. Each choice shows the line it
adds to the repository's `.gitignore`, which is only ever appended to, in the file's own line
endings. A file's own folder is not offered, since ignoring a folder that holds tracked files
would quietly ignore every new file put beside them.

### Signatures in the commit details

A signed commit's details say what git makes of its signature: good, from whom, and whether
the key is trusted; bad; expired; revoked; or signed but impossible to check here, with git's
reason, such as an SSH signature with no allowed signers file. git's own verdict letter calls
that last case "no signature", and a signing program that cannot run "bad"; Coral reads git's
message beside the letter so neither is misreported.

The check runs beside the rest of the details, not before them, and gives up after five
seconds: gpg can be set to fetch unknown keys from a key server, and a click on a commit should
never wait on that.

### Security

tokio 1.53.3, for RUSTSEC-2026-0386 (`AsyncFd` constructors that broke I/O safety).

### Commit templates

A repository's `commit.template` is where the message box starts, and where it returns after
each commit. As at git's own editor, a template left exactly as it was is not a message: the
commit button asks for it to be filled in.

## 1.2.7

### Checkboxes that fit the theme

Checkboxes are drawn in the window's own colours. In the dark theme an unticked one was a
bright white square, and a ticked one took the desktop's orange rather than the window's
accent.

### Starting out, smoothed

- The clone and create forms, and the form for adding a remote, put the cursor in their first
  empty field and submit on Enter. A repository's first remote is filled in as `origin`.
- "Add remote" waits for a URL as well as a name.
- Fetch, pull and push are off, with a tooltip saying why, until the repository has a remote.
  Fetching used to do nothing and say nothing, and pushing answered with git's "No configured
  push destination".
- A name git refuses, for a branch or a tag, is asked for again with git's reason in the
  dialog. The reason used to be in a notice hidden behind it.
- Making a working tree suggests a new folder beside the repository, which git creates. It
  opened a folder picker at the repository's parent, which git then refused for not being
  empty. The branch can be left empty for a detached checkout, as the dialog says.
- A new working tree appears in the side panel at once, and removing one closes its tab and
  takes away the failure notice from the first attempt once it is gone. Removal asks about
  throwing changes away only when changes are what stopped it.
- Continuing or skipping in a merge, rebase or cherry-pick asks who you are when git has not
  been told, as committing already did, and then carries on. It stopped on git's "unable to
  auto-detect email address".
- During a rebase, the two sides of a conflict say what they hold: the commit being replayed,
  and, past the first commit, that the target already carries the ones replayed before it.
  The buttons that take a whole side use the pane's letter when its name is too long.
- In a repository without a commit-graph, the graph column no longer keeps the width of the
  quick first screen once the real one replaces it, which could leave the messages far from
  the lanes.
- Menu items no longer show a tooltip repeating their own label, which covered the item
  beneath. One appears only when an item's text is cut short.
- Deleting a tag from a remote that never had it says so, rather than asking to confirm a
  deletion git would refuse.
- Right-clicking a branch or tag label in the graph opens that ref's own menu, with push and
  delete for a tag. It opened the commit's, which had neither.
- Stash is off until the first commit, and says why. It used to fail with "git stash exited
  with 1" and nothing after it, because the one line git gives was silenced.

### Menus from the keyboard

The Menu key, or Shift+F10, opens the selected commit's menu, and every menu can be worked
with the keys: the arrows move through it, Right and Left open and close a submenu, Enter
chooses and Escape closes. On a file or a branch that has the focus, the key opens that
item's menu instead. A commit's actions were reachable only with the mouse, and the arrow keys
moved the graph's selection beneath an open menu.

### Two remotes

A remote branch's menu can make the local branch of the same name track it instead: "Make main
track upstream/main". Pull and push follow it from then on. That menu no longer offers to
check out `main` when `main` is the branch already out, which did nothing while claiming it
would track the other remote.

### Small things found in a day's work

- Double-clicking a branch in the side panel checks it out, as double-clicking its label in
  the graph already did. It only selected it.
- After "Pull and rebase" from a refused push, the notice saying the push was refused goes
  away. It stayed up beside the pull that had dealt with it.
- Dropping a stash no longer claims its changes are nowhere else. After a pop that stopped on
  conflicts the stash is kept and its changes are in the working copy too.
- The staging panel's header stays on one line with a long branch name, which is shortened
  instead. The discard button used to drop onto a line of its own.
- Staging a whole file moves its diff to the staged side, and discarding it closes the diff.
  The panel stayed on a side the file had left, saying it had no changes there.
- Choosing SSH, or another program, on the commit signing page lists the keys it can use at
  once. The list stayed on the saved format's keys until Save, so SSH keys looked missing.
- The checkboxes on the commit signing and SSH pages, and the draft box on a new pull request,
  are drawn like every other checkbox. They were empty bars without a tick.

### The palette finds the command you named

A command whose name contains what you typed now comes before one that only has the same
letters scattered through it. Typing "theme" offered "Move the terminal to the right" ahead of
the theme commands.

## 1.2.6

### Fixes

- With uncommitted work, End and the mouse wheel stopped a row short of the oldest commit,
  which could then only be reached by dragging the scrollbar. The pinned WIP row is now
  taken out of the space the rows have.
- A short history with uncommitted work could scroll a few pixels for no reason, which the
  graph's steady scrollbar showed as a bar.

### Settings and the theme under one gear

The gear in the title bar now opens a menu: **Settings…**, then **Light theme**, **Dark theme**
and **Follow the desktop**, with the one in force ticked. The separate sun-and-moon button
beside it is gone; two glyphs of the same size side by side were easy to mistake for each
other, and neither said what it did.

### A large repository's first screen is its final one

With a commit-graph, the first screen is drawn in the order the full graph will have, and it
already knows how many commits there are. Before, it was drawn by commit time and rearranged
a few seconds later, when the full walk landed. On the Linux kernel the rows, lanes and
messages are final within two seconds, nothing on the graph moves when the full walk lands,
and that walk is ready in about 3.5 s instead of 6. The graph's scrollbar now stays put
rather than appearing and fading on its own a few seconds after opening. Commit
messages on the first screen no longer wait for the full walk, and the working tree's status
is read alongside the walk rather than after it.

### Sharper authors' pictures

Pictures are fetched at twice the size, so they are no longer enlarged on a high-density
screen, and they are shrunk to the node in halving steps rather than in one, which left them
jagged.

### Recover lost work

**Recover lost work** in the command palette lists every commit HEAD has been on, newest
first, from git's reflog. The ones no branch, tag or stash reaches any more are marked
**lost**: these are what a hard reset, a rebase or a deleted branch left behind. Each row has
**Branch here…** to keep the commit without leaving the branch you are on, or **Check out**
to look at it first. **Only lost**
hides the rest.

### Check out a pull or merge request

Right-click a request in the sidebar and choose **Check out #N locally**. Coral fetches the
request's tip by the name the host keeps it under, so a request from a fork works as well as
one from a branch here. It then checks it out as `pr/N`, or `mr/N` on GitLab. Doing it again
after the request has moved on brings the branch up to date. A branch that would lose commits
is left alone and the reason is shown, because that means the request was force-pushed or
something was committed to it here.

## 1.2.5

### Authors' pictures

Commits in the graph and the details panel show their author's picture in place of their
initials, where one can be found. A GitHub noreply address is looked up on GitHub; any other
address is looked up on Gravatar, which is sent a SHA-256 hash of it and nothing else. Each
author is asked about once and kept on disk, and an author with no picture keeps their
initials. **Appearance → Authors** turns it off.

## 1.2.4

### Lanes read as ribbons

Each row's lane colour now starts at its commit's node and runs across the message, with the
lines drawn over it, as GitKraken does. Before, it began after whichever lane line ran furthest
right on that row and stopped at a white message cell, so its edge jumped about and looked cut
off. The selected row is shown in a much deeper shade of its own lane.

### Find commits by what they changed, and when

The find box (`Ctrl+F`) reads three qualifiers beside the words it already matched:

- **`code:render_row`** finds the commits that added or removed the text, whatever their
  messages say. **`code:"/fn [a-z_]+_row/"`** takes a regular expression instead.
- **`after:2024-05-01`** and **`before:2.weeks`** bound the search by date. A rebased commit
  carrying an old date does not hide the newer ones beneath it.

A qualifier on its own lists every commit it lets through. A date Coral cannot read is said
under the field, rather than looking like a search that found nothing.

Typing a new search now stops the one still running, and closing the box stops it too. Before,
a phrase typed with pauses in it on a large repository queued a walk of the whole history per
pause.

### Bisect

Find the commit that broke something without leaving the window. Right-click a commit and
choose **Bisect: this commit is bad**, then mark one that was good; Coral checks out the commit
halfway between, and a strip over the list asks whether it is **Good** or **Bad** (or **Skip**,
for one that will not build). Each verdict narrows the suspects until the strip names the first
bad commit. **End bisect** puts you back where you started.

Every judged commit is tagged in the list. A bisect started in a terminal is picked up and can
be carried on here, in its own terms if it was started with `--term-new`/`--term-old`.

- **A bisect in progress no longer hides the graph.** It was taken for a stopped merge, and the
  empty merge tool replaced the list the commits are judged from.

### Stash part of your changes

Right-click a file in the working copy and choose **Stash this file** to put that one away and
keep working on the rest; a new file goes too. **Stash the staged changes** (in the same menu
and the palette) stashes exactly what is staged and leaves everything unstaged where it is,
even in the same file. A file whose name has `*` or `?` in it is that file, never a pattern.

### See an image change

A changed image now shows before and after side by side, with each side's size in pixels and
bytes, instead of "Binary file — no textual diff". PNG, JPEG, GIF, WebP, BMP, ICO and AVIF are
drawn, for a commit, a comparison, and staged or unstaged changes alike. An added or deleted
image says which side it is missing from, and transparency shows against a checkerboard.

### See whether a pull request passes its checks

Each open pull or merge request in the sidebar carries a mark for its latest commit's checks: a
tick when they passed, a cross when one failed, a clock while they run. Hover it for the count
("1 of 3 checks failed"); click it to open the failing check. GitHub's check runs and commit
statuses are read together, and GitLab's newest pipeline for the commit. The proposals list
appears first, and the marks follow as the host answers.

### Coral can update itself

About has an **Install and restart** button once a newer release is found, and the palette has
**Check for updates** and, after a check finds one, **Install Coral … and restart**. The
download is verified against Coral's signing key before anything is replaced. An AppImage
replaces itself; a .deb asks for your password and installs with dpkg; the macOS app and the
Windows installer update in place. A build from source is offered the release page.

Coral still asks GitHub nothing until you press the button. **Check for updates when Coral
starts**, in About, does it at launch, and a newer release then shows in the status bar.

## 1.2.3

### The window looked older than it is

The interface has been redrawn without moving anything: every pane, control, shortcut and
gesture is where it was.

- **Cards.** The commit list, a diff or the merge tool, the right panel, the terminal and a
  Preferences pane are rounded cards on the window's ground, instead of panes meeting at
  full-height rules. The sidebar sits on the ground, and the splitters are the gaps between
  cards.
- **The right panel is white**, like the list beside it. Its sections, and the sidebar's, are
  headed by small uppercase labels, and Path/Tree is a segmented switch.
- **Branch pills** are tinted in their lane's colour with a coloured edge, rather than carrying
  a solid block of it. The checked-out branch is still filled.
- **A subject's prefix**, such as `ui:` or `smb/client:`, is set back in dim mono so the sentence
  after it leads.
- **Floating panels** (menus, the palette, prompts and toasts) are rounder, with rows of one
  height.
- **Preferences** panes share one padding. Appearance had none, so its heading touched the list.
- **Merge tool:** the conflict being resolved was outlined line by line. It now carries a wider
  bar down the gutter.

The lanes keep the elbows and the initialled disc on every commit. Their initials are now set in
the interface's own face.

### Double-clicking the title bar did nothing

It maximises and restores the window again, as a desktop's own title bar does. It had been
turned off because the strip also carries the tabs, and a tab is somewhere people click twice
by accident; a double click on a tab or a button is still left alone.

### Security

- **rustls is 0.23.46**, for RUSTSEC-2026-0346, -0347, -0348 and -0349: session secrets in
  `Debug` output, data sent after an ECH rejection, a Brotli allocation before authentication,
  and a downgrade to classical key exchange.
- **rustls-webpki is 0.103.16** and **webpki-root-certs 1.0.10**, for RUSTSEC-2026-0382 and
  -0383: distrusted intermediates could still be accepted.

## 1.2.2

### A new repository under a profile was left on the ssh agent

A profile carries an identity, signing settings and an ssh key, and a repository created under
one was given the first two. So a repository started under a work profile that pins a key went
out on whatever the agent offered first — the failure pinning a key exists to prevent, arriving
at a repository nobody had had the chance to configure yet. It carries all three now.

A clone was never wrong about which key it used, but stamping it with the profile's settings
put the profile's *public* half into a repository the form had chosen a different key for. git
never reads that half; it is the one the settings pane offers for pasting into a host, so the
pane named a key the repository does not sign in with. The key a clone used now decides both
halves.

### Security

- **rustls is 0.23.45**, for RUSTSEC-2026-0285: TLS 1.3 handshake messages were accepted across
  encryption level boundaries. It reaches every build twice, through the client that talks to
  GitHub and GitLab and through tauri.

## 1.2.1

### A submodule was cloned with whatever key the agent offered

A repository cloned over ssh with a chosen key records that key in its own config, and a
submodule reads none of it. git clones and fetches each submodule in a child process running in
that submodule's configuration, which is a different repository; the superproject's is not part
of it, and a `-c` does not survive the way in either. So the first "Fetch a working copy" on a
private submodule authenticated perfectly well as whoever the agent happened to offer first,
and the host answered that the repository does not exist — which reads as a wrong URL or a
missing grant, never as the wrong key.

The key is handed to the update in the environment now, which is what git does carry into a
submodule, and is written into each submodule's own clone so that a fetch from inside one finds
it too. It is cleared there as well as written: a submodule left holding a key the repository
has moved off is the same silent failure again.

A submodule that really does live on another host can be given a key of its own, from the dots
beside it or from its panel, which now says which key reaches it and what a pinned key costs.

## 1.2.0

Ninety-four fixes, most of them found by driving the real window rather than by running the
tests. The ones worth reading about first are the handful that were quietly losing work.

### Resolving a conflict could destroy what it touched

- **Taking a side of a conflicted symlink wrote into the file it pointed at.** What the index
  holds for a link is the path it points at, and those bytes were written into the worktree
  with an ordinary write while the old link was still there: the new target landed inside
  whatever the old link pointed at, and that file's contents were gone. The link itself never
  moved, so the index was then resolved to the side nobody asked for, and Coral said the file
  was settled.
- **A merge that conflicted in a submodule could not be finished at all.** Its index stages are
  commits, and reading them as content came back empty, so the pane put "not conflicted" in red
  over a view that never stopped loading and offered deletion as the only way out — which would
  have taken the submodule out of the superproject.
- **Git LFS, three ways.** A conflicted asset was laid out as the three lines of its pointer
  with a checkbox on each, so taking the object from one side and the size from the other made
  a pointer naming nothing: it commits, it pushes, and the next clone has no file there. The
  same pointer could be part-staged from the diff view. And resolving any conflict left the
  pointer on disk where the asset should be.
- **A resolved file came out in the repository's form rather than the worktree's.** In a
  `core.autocrlf` checkout, which is what git for Windows gives every clone by default, the
  file came out with Unix line endings among Windows ones. Nothing reported it, because
  cleaning those bytes again gives back exactly what the index holds.
- A side is taken through the index now and the file laid down from it, so the mode survives
  and nothing is written through anything. That also settles a conflict on an executable, whose
  bit used to depend on what the merge happened to leave on disk.

### An apostrophe in a path broke three things

git runs a `!`-prefixed credential helper, `GIT_SEQUENCE_EDITOR` and `core.sshCommand` through
a shell, so what Coral puts in them is shell syntax. Paths went in between single quotes with
nothing done about the apostrophe that might be in one.

- **Nobody called O'Brien could sign in.** Every fetch, push and clone needing a credential
  failed, and the message named the remote rather than the helper.
- **A repository under `Bob's game` could not have its history edited.** Every drop, reword and
  reorder died on "There was a problem with the editor".
- **A key under such a home directory could not be used**, because pinning it produced an ssh
  command the shell could not parse.

### Signing

- **A repository that signs its tags could not be given a plain one.** `tag.gpgSign` turns
  every tag into a signed one needing a message git opens an editor for, and the window pins
  the editor to a no-op so nothing can hang, so "Create tag here" answered "fatal: no tag
  message?" and made nothing.
- **An empty signing override was written rather than cleared.** git runs what
  `gpg.ssh.program` names without looking at it first, so an empty value is a program whose
  name is the empty string, and every signed commit then fails with `cannot run :`.

### Large repositories

- **Opening a merge read every conflicted file whole to look at 8000 bytes of it.** One
  conflicted 120 MB asset made the window hold 358 MB to decide the file had no lines worth
  showing. Sizes are asked for first now, and anything past the size a patch is shown at is
  taken whole without being read: 7 MB and under ten milliseconds for the same file.
- **Opening a large new file read the whole of it to say it was too large.** An untracked file
  is diffed against nothing, so its patch is as long as the file, and it was held in full
  before the guard looked at it. A 300 MB log dropped into a repository took the window from
  192 MB to 485 MB on one click.
- **Only the first edit of a file reached the window.** File events are narrowed against a
  fingerprint taken from `git status`, which names which paths differ and never what they now
  hold, so a file already listed as modified hashed the same however many times it was saved.
  A diff left open showed the first edit for as long as it stayed open, and staging a hunk from
  it built a patch against content that had moved on.

### Everything else

Sixty more, nearly all of them things the window said that were not so: a conflict in a CRLF
file that hid the incoming side entirely, a token standing alone in a remote URL reaching the
logs, Enter answering the two questions nothing can undo, rewording a commit throwing its body
away, a dropped stash staying in the list, undo naming one operation and undoing another, and a
long run of labels cut off mid-word. The command line gained `--mainline`, without which a
merge could not be reverted from it, and the hunk and line selection for discarding that the
window already had.

## 1.1.2

Two faults found by driving the window, and the last of the workflows that had never run.

- **The change map sat on top of blame, pointing at the wrong rows.** The strip down the right
  of a side-by-side diff maps where the changes are and jumps to them. Its marks, its position
  band and its jump target are all measured against the diff's rows, and blame puts the whole
  file in the same scroller instead, so on anything long enough for the diff to be windowed the
  strip said the reader was somewhere they were not. Whether it appeared at all followed the
  inline-or-side-by-side toggle, which blame does not show, so it turned up according to a
  setting that was not on screen.
- **A commit button that could not work would not say why.** With nothing staged it says "Stage
  something to commit". With files staged and the summary box empty it stayed disabled and read
  "Commit 2 files", naming what it would have done rather than what was missing.
- **The nightly kernel scenarios had never once started.** That workflow never built the command
  line binary, and the scenario script looks for it and exits before the first scenario when it
  is not there.
- A watcher test assumed the first notification after a commit carries the ref and index move.
  The watcher may deliver more than one, and on Windows the file write arrives on its own often
  enough that the same commit passed on one branch and failed on a tag.

## 1.1.1

Forty-six fixes and the pipeline that builds them. Coral now ships for five platforms rather
than for whichever one the release was cut on, and almost every fault below came from driving
the window or from watching the build run somewhere nobody develops.

### It builds for five platforms now

- **Linux on x86-64 and ARM64, macOS as one universal bundle, Windows on x86-64 and ARM64.**
  Every one of them on hardware GitHub gives away, so the set costs nothing to keep.
- **The Linux bundles ask less of the machine they land on.** They are built on the oldest
  distribution still supported rather than the newest available, which takes the glibc floor
  from 2.39 to 2.34: the difference between refusing to start on Debian 12, Ubuntu 22.04 and
  RHEL 9, and running on all three.
- **A release could not have been published at all.** The workflow built bundles and then
  uploaded them somewhere that expires and gives nobody a link, because it never named a tag.
  Publishing is one job now, holding the only permission that can write, and a tag that does
  not name the version the binaries carry is refused before anything is built.
- **The command line ships everywhere.** It reached `/usr/bin/coral` through the Debian
  package alone, so every other platform had no way to get it.

### What building elsewhere found

- **The test suite did not compile on Windows**, in three places, so that half of the promise
  had never been checked at all.
- **Cancelling a clone leaves its half-cloned repository behind on Windows.** Not fixed:
  killing a process group is implemented for unix only, so git's own children outlive the
  cancel and hold the directory open. It is written down where the next person will find it.
- **The licence check had never once run.** Its tool installs no binary unless a feature is
  named, says so in a warning, and exits successfully, so the failure only appeared much later
  as a missing command. The same line in the README told everyone else to install it that way.

### The window

- **Clicking a tag on the kernel did nothing.** The ref was found, the scroll went to it, and
  the selection was thrown away by the frame that arrived next. Selecting by object id rather
  than by row number survives the paging.
- **A reword lost its message when that commit also conflicted.** git finishes the rebase in
  one continue after a conflicted edit, so a message amended afterwards was amended onto
  nothing. It is written before the continue now.
- **A tab that failed to open left the previous repository on screen**, under the new tab's
  name, which is the worst way to be wrong about which repository you are looking at.
- **Clicking the title strip maximised the window.** The pointer went to the window manager on
  the press, so a click was a drag of no distance, and a drag at the top of the screen snaps.
- **A merge left its message in the commit box after it was committed**, so the next commit
  started with the last one's words.
- **Twelve things the window said that were not true**, from a status line describing a
  repository the tab was not showing, to a crumb that cut all three words of a submodule's
  name, to failures that were all called "Something went wrong".
- **Six controls that could not work were offered anyway**, including pushing a branch that
  was not checked out and two buttons with nothing behind them.
- **A repository can go while its tab is open**, which used to be a window that never
  recovered.

## 1.1.0

The window is redrawn from the tokens up. Colour, type, spacing, shape and motion come from
one measured set rather than from literals in thirty-two components; every control is a drawn
shape rather than a typeface glyph; and the theme follows the desktop. As with the releases
before it, nearly all of it came from driving the window rather than from reading the code —
including six faults that only the real WebKitGTK window would show.

### The look of it

- **A design system with numbers behind it.** Aqua does every functional job — what is
  selected, what has focus, what a primary button is — and coral carries the identity: the
  mark, the active tab's edge, the ring on the commit you are on, and the working copy's
  marker. They are kept apart by role rather than by hue, because a warm red cannot mean
  "brand" in one place and "this deletes something" in another. Every pair a reader has to
  tell apart is asserted in `contrast.test.ts` rather than judged by eye.
- **An icon set drawn in the graph's own vocabulary.** The controls were typeface glyphs —
  `↶`, `⤓`, a literal `P` for patch, four emoji in the sidebar — which came out differently on
  every machine and had no bold cut to ask for. Sixty-two shapes on one grid now, in the
  vocabulary the canvas already draws a million times over: stroke the structure, fill the
  subject. Weight is derived from the size asked for, so a glyph on an eleven-pixel pill and
  one in a twenty-pixel button land on the same optical weight.
- **A mark that is a commit graph and a piece of coral.** The old one was a Y, which is the
  branch glyph every client already uses, this one included. Four nodes now, with the trunk
  carrying on past the two that leave it.
- **The type ships with the application.** Inter and JetBrains Mono are bundled rather than
  asked of the machine, and the monospace face has its ligatures off: drawing `!==` as one
  glyph is taste in an editor and a lie in a diff.
- **Menus, dialogs and the palette lift off the page.** Fourteen places wrote their own wash
  of black or their own shadow, at four different strengths, all of them plain black over a
  page that is nearly black already.

### The graph and the lists

- **The commit you are on is ringed**, in the brand colour, clear of the node's own. The
  specification has said so since its first draft and it was never drawn.
- **The commit list loses its column headers.** Three words in uppercase over a list whose
  columns are a pill, a drawing and a sentence, costing twenty-six pixels of every screen.
  The handles that size the columns move outside the scroller and run its full height.
- **The sidebar reads as a list of branches, not a table.** Sentence case at the body size,
  drawn icons in place of the emoji, and one left edge for every section: the tick that marks
  the branch you are on used to be added only to that row, so the one name anybody is looking
  for started fourteen pixels further right than the rest.
- **The lane ribbons stop shouting.** The tint that labels a run of commits with its branch
  was a seventh of the lane's stroke strength, which is right for a thirty-pixel pill and
  wrong for a two-hundred-pixel ribbon beside a message.
- **Density is a choice** — compact, default or comfortable — and it reaches the lanes as well
  as the rows, which are laid out by two systems that cannot read each other.

### Reading a change

- **The words that changed inside a replaced line are marked.** A one-word edit and a
  rewritten line used to look identical. The comparison is over words rather than characters,
  so a renamed method reads as one changed name instead of confetti; a line where most of the
  words changed is left alone, because marking nine tenths of it only repeats what the line's
  colour said.
- **The commit panel leads with who wrote it**, on the same disc the canvas fills a node with,
  from the same eight colours by the same hash — so the row that was clicked and the panel
  that answers wear one mark between them.
- **The conflict tool, the staging panel and the diff header** are on the one set of shapes.
  The diff header carried six controls in four outlines and three corner radii across
  thirty-four pixels.

### Room on a small screen

- **The toolbar is one row of icons**, starting at the breadcrumb rather than floating on the
  window's centre line, in about half the width it took. The words move into the tooltip:
  the name, then what the action does, then the keystroke, read from the same table the help
  overlay is built from.
- **Both side panels fold away from the toolbar**, and the left one has a third state between
  showing and gone: a thirty-six pixel rail of its section icons, each opening the panel at
  its own section. The two panels take three hundred pixels between them, which on a laptop
  is most of a diff.

### Correctness

- **Coral opened light on a dark desktop** and stayed there. The stored value is a choice now
  rather than a theme — follow the desktop, always light, or always dark — and a `matchMedia`
  listener means a desktop that goes dark in the evening takes the window with it.
- **The lanes drifted off the rows they belong to** at any density but the default. The canvas
  fitted its metrics from the shipped row height rather than the caller's, so every node sat a
  little further from its own commit than the last.
- **The working copy row sat on top of the first commit**, held twenty-two pixels below the
  top of the list to clear a column header that no longer exists.
- **The working copy row and a row the search had matched** were nearly the same colour in the
  dark theme, where both tints are dark browns. They are told apart by shape now: the search
  tints a row, the working copy is ruled.
- **Text went soft on eleven surfaces.** WebKit antialiases with subpixel precision only where
  it knows what is behind the text, so a surface with no background of its own drops to
  grayscale. `style.test.ts` holds the rule that every one of them paints its own.
- **Hiding the left panel was permanent in the dev gallery**, because the fixture engine
  answered `null` for a command it had never heard of and the sidebar threw on it. It throws
  instead, which is why five missing fixtures were found at all.

### Underneath

- **Every surface of the window is photographed in a real browser.** `just window-test` drives
  Chrome over the real application on the fixture engine and takes twenty-six pictures in both
  themes, with no repository, no Rust and no network. It adds nothing to `package.json`: Node
  has a global `WebSocket`, so speaking the DevTools protocol needs no package.
- **The tests are type-checked.** A suite of eight hundred was the only TypeScript in the
  repository that nothing checked.
- **`App.svelte` is four hundred lines smaller**, across six modules that are each about one
  thing: what to call a ref, which labels a row shows, what the lane column costs the row it
  sits in, what a revision offers, what discarding promises, and the window's own top line.

## 1.0.2

Two lives on one machine, a repository taken without all of it, and a menu that offers what
can actually happen. As with 1.0.0, nearly all of it came from driving the window rather than
from reading the code.

### The window

- **Profiles.** Work and personal on one machine: each keeps its own tabs, groups and recent
  repositories, and its own identity for repositories cloned under it. Switching points the
  workspace at another directory rather than teaching the tabs about profiles.
- **A work account and a personal one on the same host.** Hosting tokens were filed under the
  host's origin alone, so github.com held exactly one. They now carry the profile, and a
  profile that has never signed in falls back to the one the command line writes. The status
  bar's host chip opens the sign-in, which the window had no way to reach at all.
- **Watch a fetch, a push or a clone, and stop it.** Progress reaches the window, cancelling
  reaches the git it started, and a cancelled operation is recorded as cancelled rather than
  as a failure.
- **Choose the shell the terminal opens**, and whether it reads the login files. A shell
  already running keeps what it started with, so the pane has a button that starts it again.
- **Take a repository without all of it.** The clone form and `coral clone` offer recent
  history only, which is a depth, and history now with file contents on demand, which is a
  blobless filter. They are different economies and are one choice rather than two switches.

### Correctness

- **Undo reaches a commit**, which is the commonest thing anyone wants back. It behaves as a
  soft reset: the branch moves, the work returns to the index.
- **A pinned ssh key lost to one named in the user's own config.** `-i` and a `Host` block's
  `IdentityFile` accumulate and the agent reorders them, so the wrong account authenticated.
  Only `-F none` makes the choice authoritative.
- **A stash that will not apply has stopped, not failed.** git exits 1 for a conflict and for
  a real failure alike; the repository, not the exit code, tells them apart. The merge tool
  opens on it, and hides Continue and Abort where git has no operation to continue.
- **A moved tag could not be published.** `--force-with-lease` is compared against the
  remote-tracking ref and git keeps none for a tag, so every forced tag push was refused. The
  lease now names what the remote holds.
- **A ref the branch has passed offered every way back to it.** Right-clicking a release tag
  on an up-to-date branch offered a fast-forward git refuses. The menu asks where the ref
  stands and turns the fast-forward around; a branch is taken along without being checked out,
  a tag is replaced, and where neither can happen the line says which way round they are.
- **The graph went stale after a pull**, and blank after a tag was fast-forwarded from far
  down the history. Both were the reload deciding whether to keep the rows on screen.

### Saying what happened

- A rejected push said it stopped on conflicts, in a status line that phrased outcomes itself
  rather than asking the module that owns the wording. Both now say the same thing.
- The rejection dialog explained a tag as though it were a branch, and offered to pull, which
  does nothing about a name the remote already has.
- A modified run in the diff overview strip was drawn in a graph lane colour. It is now the
  two colours the diff itself uses.
- `coral clone` and `coral init`, so the command line can do everything the window can.

## 1.0.0

Coral draws its own title bar, renames a branch, deletes a tag on its remote, and takes back a
reset. Most of what follows it, though, came from driving the window as a user rather than as
a test: scenarios on real repositories, on the kernel, on shapes nobody sets out to build, and
on two developers sharing one remote.

### The window

- **One row where there were three.** The desktop's title bar, Coral's own header and the tab
  strip each took a row to say the window was called Coral. The tabs are the title bar now, at
  forty pixels, carrying the mark, the tabs, the log, preferences and theme buttons, and
  minimise, maximise and close. Dragging is handled in the page so a stray double click does
  not throw the window to full screen, and right-clicking the strip hands the bar back to the
  desktop for a window manager that handles an undecorated window badly.
- **Rename a branch.** The engine and the CLI have always been able to; the window could not.
- **Delete a tag on its remote**, which was the missing half of pushing one.
- **Undo a reset.** A soft or mixed reset leaves the worktree dirty by construction, and undo
  refused on a dirty worktree, so the action people most want back was the one they could never
  have. The guard now asks whether the restore would overwrite anything rather than whether
  anything is dirty — including whatever is staged, which is a place work can exist in only one
  copy.
- **A repository with nothing in it says so**, instead of an empty pane beside a panel offering
  to show the details of a commit that could be selected.
- The start page is a column with a measure in the middle of the window, rather than a strip in
  one corner of a large empty rectangle.

### Correctness

- **A generated patch quotes a path the way git quotes it.** Staging or discarding a hunk in a
  file whose name holds a newline or a tab built a header git could not read, so it staged
  nothing — or, worse, silently lost half the name.
- **A conflicted path is read rather than refused.** Opening a conflicted file showed
  "malformed git diff output" where the conflict should have been.
- **Finishing a conflicted merge or rebase is journalled**, so undo can take it back instead of
  reaching past it to an older entry and failing in git's words under a button marked Undo.
- **A write waits out an index lock another git holds for a moment.** The file watcher runs a
  status on every change, and a status beside a commit made the commit fail.
- **A password in a remote URL never reaches a message.** The argv was always redacted; git's
  own output was not.
- The last row of the graph can be scrolled to — on the kernel that is its first commit — and
  the commit message column can no longer be squeezed out of existence in a narrow window.

### Saying what happened

- An operation that stopped is no longer logged as finished, so a rejected force push does not
  read like one that went through.
- A failure explains itself when git explains itself on stdout rather than stderr, which is
  what a conflicting stash pop does.
- Object ids in labels are short everywhere, conflicted files are listed once rather than twice,
  a waiting toast no longer sits on the commit button, and the fast-forward menu hint no longer
  reads as a refusal of the thing it is about to do.

## 0.2.0

The release that made the graph somebody else's repository rather than only a well-behaved one,
and gave the window the operations that were still only in the engine.

### The graph

- **Solo and hide.** A branch or tag can be walked on its own, or taken out of the walk
  entirely; either choice is remembered per repository. The panel says which, with a banner
  naming the soloed branch and an eye on every row that stays showing once a ref is hidden.
- **Shallow clones open.** A clone with no history past its boundary used to fail outright,
  which is every module in a `west` workspace. The boundary is grafted the way git grafts it.
- **Drag and drop between pills.** A branch onto its tracking branch pushes, the other way
  round pulls, and anything else asks whether to merge, rebase, or open a request.
- **Delete a branch from a remote** from its own row, behind a dialog that says the deletion
  is for everyone and that nothing local is touched.
- **A rejected push offers a way out.** The window had no force at all, so a non-fast-forward
  rejection could only be resolved in a terminal. It now shows git's reason and offers to pull
  and rebase or to force, and the push menu carries a deliberate force as well. Always
  `--force-with-lease`.
- **Search by path.** The filter now also finds commits by the files they touched, alongside
  the message, the author and the object id, and the four passes run together.
- **Tags newest first**, by version rather than by name, so a repository with a thousand of
  them opens on the ones somebody wants.
- The lane colour runs from a commit's node to its message rather than tinting the message
  itself, so the selected row is findable again on a coloured graph.

### Working with changes

- **Patches.** Two commits picked write out the series between them; the same button takes a
  series back in, either as commits keeping their authors or as changes left in the working
  copy. A patch that no longer applies stops in the conflict tool.
- **Amending starts from the message it replaces** instead of an empty box.
- **A unified diff widens to the whole file**, and steps change by change in both layouts.
- **An embedded terminal**, opening in the repository, on Ctrl+`.

### Hosting

- **Open a pull or merge request** from a branch, on a form that names where it would land,
  with a title, a description and a draft switch.

### The window

- **Tabs look like a browser's**: rounded above, flared at the base, the current one merging
  into the toolbar. Each carries a picture — a branch unless another of twelve is picked from
  its menu — coloured from the repository's path so a strip of tabs is scannable.
- **Every keyboard shortcut the panel lists now does something.** It listed several that did
  not.
- **About** says which build this is: version, commit and whether it is a debug build.
- Commit signing configured per repository and inherited from the app.

### Fixed

- Clicking a commit's message did nothing; only the author's initials selected the row.
- A collapsed tab group's count was invisible, painted in the strip's grey on the strip's grey.
- The breadcrumb cut the tails off `g`, `p` and `y` and the foot off a slash.
- One repository's commit could appear under another repository's name.
- Transfer progress overwrote rebase progress.
- A long line pushed the other pane off the side in side-by-side.

## 0.1.0

The first version: the graph, the operations, conflicts, remotes, hosting, tabs and the CLI.
