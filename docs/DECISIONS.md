# Decisions

Departures from the original design document, and choices it left open. Each entry says what
changed and why.

## Naming

**Coral, not Reef.** The repository and working directory were already `Coral`. Crates are
`coral-core`, `coral-hosting`, `coral-cli`, `coral-app`; the binary is `coral`; the benchmark
clone lives at `~/.cache/coral-bench/linux`.

## Toolchain

**TypeScript pinned to 6.0.3, not the current `latest` 7.0.2.** TS 7 is the native compiler
port. `svelte-check@4.7.6` declares `typescript: "^5.0.0 || ^6.0.0"` and `svelte2tsx@0.7.61`
declares `^4.9.4 || ^5.0.0 || ^6.0.0`; neither admits TS 7, and
[language-tools#3063](https://github.com/sveltejs/language-tools/issues/3063) (TS 7 crashes
svelte2tsx and svelte-check) is open. Since `svelte-check` is part of `just check`, TS 7 would
break the gate on day one. Revisit when TS 7.1 lands and that issue closes.

**`ts-rs` 12.0.1 for IPC types, not `tauri-specta`.** The only Tauri-2-compatible
`tauri-specta` is `2.0.0-rc.25`, and the line has been in release candidate for a long time.
More decisively,
[tauri-specta#170](https://github.com/specta-rs/tauri-specta/issues/170) — support for
`tauri::ipc::Request` / `tauri::ipc::Response` — has been open since April 2025 and is blocked
on an unscheduled Specta release. The graph rows go out as `tauri::ipc::Response`, so
`tauri-specta` cannot describe the command that matters most. `ts-rs` generates types only, has
a stable semver line, and cannot be broken by a Tauri release; the `invoke` wrappers are
hand-written in `ui/src/ipc/`, which the working rules require anyway.

**Bindings are generated from `coral-core`, not `coral-app`.** The types are defined in the
engine, and generating there means `ui/src/ipc/types.ts` can be produced without building the
Tauri crate or installing its system dependencies. Gated behind the `ts` feature;
`TS_RS_EXPORT_DIR` is set in `.cargo/config.toml`.

**Tauri CLI from cargo, not `@tauri-apps/cli`.** One CLI to keep in step with the pinned
`tauri` crate instead of two that can drift.

**No `src-tauri/` directory.** `tauri.conf.json` resolves paths relative to its own directory
and `beforeDevCommand` / `beforeBuildCommand` accept `{ script, cwd, wait }`, so `coral-app`
is a plain workspace member with `ui/` as a sibling.

**`coral-app` is not yet a workspace member.** It joins once `libwebkit2gtk-4.1-dev` is
installed; until then `members` lists the three crates that build everywhere, so the gate stays
green.

## Engine

**`--no-optional-locks` on `Read` but not on `Status`, measured.** With that flag git cannot
write the refreshed index back, so the stat cache never persists. On the kernel worktree, after
touching 25,000 files so their mtimes change but their contents do not:

| Status after a stale-mtime event | run 1 | run 2 | run 3 |
|---|---|---|---|
| `--no-optional-locks` | 2265 ms | 886 ms | 861 ms |
| default | 884 ms | **83 ms** | **84 ms** |

Every refresh would sit near the 1 s budget ceiling permanently instead of dropping to 83 ms.
The lock contention that flag avoids does not arise anyway, because the engine serializes
writes. `Read` keeps the flag: those commands never refresh the index, so they have nothing to
write back and should not fight the user's own terminal for `index.lock`.

**Minimum git 2.40**, per the design document. Ubuntu 22.04 ships 2.34, so that distribution
needs a backport; the floor is enforced at startup with a clear message rather than a parse
failure downstream.

**One filesystem watcher process-wide, not one per repository.** This machine's
`fs.inotify.max_user_instances` is 128, which a per-tab watcher would exhaust with enough open
repositories. `max_user_watches` is 524288, which is ample for the kernel tree. A watch that
is replaced ends then, not at its repository's next event: until 2.0.1 each tab switch left the
old one alive while its repository stayed quiet, instance and watches with it, and a few
switches over a tree with a build directory took the whole budget from every other program.

## Interface

**The theme follows the desktop**, and keeps following it. This reverses the earlier entry
here, which said the opposite: light was the default and the choice was deliberately explicit,
so that a preference would be stable across machines whose system settings differ. The reason
it changed is that the argument was backwards in practice. Somebody running a dark desktop got
a light Coral and had to go and fix it on every machine, which is a preference that is stable
and wrong rather than one that is stable and right; and the boot screen in `ui/index.html`
already read `prefers-color-scheme`, because there is no way to read local storage before the
bundle arrives — so the window opened dark for half a second and then turned white.

`system` is the shipped choice, and `light` and `dark` remain as explicit ones. The migration
is lossless: nothing ever wrote a bare theme into `coral.theme` except somebody pressing the
switch, so a stored value is an explicit choice and is honoured. The gear's menu in the title
bar offers all three choices (it replaced a separate theme button on 2026-10-22), as does
Preferences, Appearance. A `matchMedia` listener means a desktop that goes dark in the
evening takes Coral with it without a restart.

Dark is still `data-theme="dark"` on the root element, so the bare `:root` block holds the
whole light palette and only dark is written twice. A webview with storage disabled, or with
no `matchMedia` at all, still opens. Lane colours are computed separately for the light
palette, since the dark set is illegible on white.

**Graph rows never become JavaScript objects.** They stay inside one decoded frame as typed
arrays: 1.4M row objects would cost hundreds of megabytes in the webview before any drawing.
Measured in the app against the kernel — first paint 4,096 rows in 90 ms, the full
topological walk of 1,481,528 rows in 5.0 s, 286 MB resident for the whole application.

**The frame layout is pinned by a golden fixture** at `ui/tests/fixtures/frame.bin`, written by
the Rust tests and read by the TypeScript ones. An encoder and decoder in one language prove
only self-consistency; the shared bytes are what make a layout change fail on both sides.

**Running `target/*/coral-app` directly is not a supported configuration.** A debug build loads
`devUrl`, so without a dev server the window shows "connection refused" and no command is ever
called. Use `just dev` (`cargo tauri dev`) for development and `cargo tauri build` for a bundle.

## Environment

**`cargo` is not on the non-interactive `PATH`.** It lives in `~/.cargo/bin`. The `justfile`
prepends it; CI and any script must do the same.

## Known, deferred

## Graph architecture, measured

Benchmarked on the 1,481,528-commit kernel clone with a commit-graph present (945 commit
tips), release build, this machine.

| Walk | Rows | Wall | Peak RSS |
|---|---|---|---|
| gix topo, all tips | 1,481,528 commits / 1,601,455 edges | **2,685 ms** | 437 MB |
| `git rev-list --topo-order --parents --all` | same | **2,860 ms** | 698 MB (its own process) |
| gix first-parent from HEAD | 4,096 | **4 ms** | — |
| gix commit-time, all tips | 4,096 | **6 ms** | — |
| gix topo, all tips | 4,096 | **1,489 ms** | — |

**gix wins the full walk and is kept as the default `CommitStream`.** It is marginally faster
than the subprocess and avoids a spawn plus a parse on the hottest path. The subprocess reader
stays implemented as the oracle the differential tests compare against, and as the fallback.

**Two-phase first paint is mandatory, not optional.** The design document listed it as something
to do only if the 300 ms budget was missed. It is missed, by 5×: topological order must
prepaint indegrees across the whole graph before it can emit its first row, so the first 4,096
rows cost the same 1.5 s as the first million. The engine therefore paints a commit-time walk
first (6 ms for a screenful across all tips) and swaps in the topological rows when the full
walk lands ~2.7 s later. Commit-time order can misorder a child before its parent under clock
skew; the swap is what makes it correct, so the first paint must be visibly provisional in the
row store rather than treated as final.

**The subprocess fallback can replace gix for the full walk, but not for first paint.**
Measured through the `CommitStream` trait: a 4,096-row commit-time walk costs gix 54 ms and
`git rev-list --date-order --max-count=4096 --all` 2,424 ms, because rev-list still resolves and
orders all 945 tips before it emits anything. Both agree exactly on the full graph
(1,481,528 commits, 1,601,455 edges) at 2,733 ms and 2,991 ms respectively. So if gix ever has
to be swapped out, first paint needs its own strategy — first-parent from HEAD alone — rather
than the same query with a row limit.

**The row store costs 60.7 bytes per row; the build peak is what threatens the budget.**
Building the whole kernel graph — walk, lane assignment, parent resolution, lookup index —
takes 4.2 s consistently against the 5 s budget, so roughly 1.5 s on top of the raw walk. The
resulting store is 85.8 MB for 1,481,528 rows and 1,601,455 edges, at a maximum width of 214
lanes.

| | |
|---|---|
| Peak RSS during the build | 554 MB |
| RSS once the walk state is dropped | 248 MB |
| The store itself | 85.8 MB |

Most of the 248 MB that remains is the commit-graph and pack indexes, which are file-backed and
reclaimable, so the anonymous figure is far lower — this is why the budget has to be stated as
anonymous RSS to mean anything. The problem is the 554 MB *peak*: add WebKit's roughly 250 MB
and a first graph build transiently exceeds the 600 MB budget even for a single repository. The
walk state is transient, so steady state is comfortable; M5 has to decide whether to accept the
spike, build before the webview is heavy, or shrink the walk state.

**Parents are stored CSR, not per-row.** `SmallVec<[u32; 2]>` is 24 bytes on x86-64, so 1.48M
of them would cost 35 MB and scatter across the heap; the CSR offset/flat pair costs 12 MB and
scans linearly. `SmallVec` stays where it belongs, as the transient per-node parent list during
the walk. Object ids are stored packed at `hash_len` bytes each rather than as a fixed 20, so
SHA-256 repositories work without a second code path, and row lookup is a binary search over a
sorted index (6 MB) rather than a `HashMap<ObjectId, u32>` (about 60 MB).

**The 437 MB peak is the binding memory constraint.** That is the walk's own transient state
(indegree and flag maps plus the priority queues), not the row store, and it is freed when the
walk ends. Against a 600 MB total budget it means graph builds must be serialized across tabs:
two concurrent kernel-sized topo walks would alone exceed the budget. The tab-group requirement
that three kernel repos stay within three times the budget therefore constrains *concurrent
builds*, not open tabs.

**`gix` cannot write a commit-graph** (gitoxide `crate-status.md` lists graph writing as
unimplemented), and it has no reachability bitmap support. Repo-open therefore shells out to
`git commit-graph write --reachable` in the background when the graph is missing. The topo walk
API is `gix::traverse::commit::topo::Builder` with `Sorting::TopoOrder` — *not*
`gix::revision::walk::Sorting`, which has no topological variant. Whether it meets the 5 s
budget on the kernel is unmeasured and is the first thing M1 must benchmark against the
`git rev-list` fallback.

**Tauri's `tracing` feature must stay off in release builds.** Its IPC spans serialize the raw
request and response bodies, which would turn every binary graph chunk into a multi-megabyte
debug string.

**The IPC binary path needs a startup self-test.** If `fetch('ipc://…')` throws once, Tauri's
JS sets `customProtocolIpcFailed` permanently and falls back to `postMessage`, which serializes
`Vec<u8>` as a JSON array of numbers. That degradation is silent and roughly 100× slower, so
M5 must assert a known-size binary round trip at startup and fail loudly.

## The release binary comes from `cargo tauri build`, never `cargo build --release`

The frontend is embedded by the Tauri CLI's build step. A plain `cargo build --release -p
coral-app` compiles without complaint and produces a binary that asks `devUrl` for its page.

With no dev server running that window opens and never paints, and no IPC call is ever made, so
there is nothing in the log to explain it. **With one running it is worse**, and this is the part
that cost a day: the window fills, works, and shows whatever is in `ui/src` at that moment. It is
then a release build of source it does not contain, and every check made through it is worthless.
A fix looks confirmed while the binary a user runs still carries the bug.

It also hides everything a packaged build does differently. The page is served over the custom
protocol under the policy in `tauri.conf.json`, and the dev server applies none of it — which is
how a policy that refused every runtime stylesheet was verified as working, three times.

`just build` produces the bundles. `just app` is the same compilation without the bundling, for
looking at a change in the real window; it is the cheapest thing that is still honest. Neither
claim above is inferred: both were checked by binary size against the same freshly built
`ui/dist`, 644 KB apart, which is the bundle.

## `style-src` is exempt from Tauri's policy rewriting

Tauri appends a nonce to every CSP directive it is allowed to modify. A nonce in a directive
makes `'unsafe-inline'` inert — that is the CSP rule, not a Tauri quirk — so the configured
`style-src 'self' 'unsafe-inline'` arrived as `style-src 'self' 'unsafe-inline' 'nonce-…'` and
meant the opposite of what it says. Every stylesheet the page wrote at runtime was refused, with
`el.sheet` null and the rules never created.

xterm styles the terminal with exactly one such stylesheet, built from the theme and font it is
handed, so the terminal drew in the page's proportional face with no colour. Nothing else in the
window was affected: it is all styled from the bundled file, which `'self'` allows. The palette
was never wrong, and reading it back at runtime proved it — twenty entries, correct values, none
of them appliable.

`dangerousDisableAssetCspModification` is a list naming `style-src` alone, never `true`. A
blanket exemption would also drop the `script-src` hash, which is the directive actually holding
the window shut. `crates/coral-app/tests/csp.rs` asserts both halves, because the failure is
invisible to every test that does not run a packaged build.

## Soloing a branch walks that branch and nothing else

Including HEAD alongside the soloed tip was the other candidate. Solo exists to answer "show me
only this", and a second line of history nobody asked for makes it a two-branch graph, leaving
the reader to work out which of the two they soloed. So the soloed ref is the whole tip set,
and the branch you are standing on is off the screen until you leave. The banner names the
soloed branch and offers the way out in one click, so what is missing is both explained and
one click from returning.

The uncommitted-work row is the exception, and it stays. It is not drawn on a commit — it is a
sticky row above the list, owned by the working tree rather than by the walk — so nothing about
solo takes it away, and it names the branch it belongs to. Removing it would mean losing the
staging panel, and therefore the ability to commit at all, for as long as a different branch
was soloed. Showing it costs nothing: it reads "WIP on <branch>", which is the same sentence
whether or not that branch is in the graph beneath it.

Hiding is the opposite case and keeps HEAD: hiding a spike should not take the branch you are
standing on off the screen. HEAD is dropped there only when the branch it is on is itself the
one hidden, since otherwise the eye on your own branch would appear to do nothing.

## Hidden and soloed refs are stored per repository, in Rust

The rest of the window's preferences live in `localStorage` under the rule stated at the top of
`ui/src/state/views.svelte.ts`: they belong to the person at the window, not to the
repositories open in it. Which branches are hidden is the other kind. A dead spike is a fact
about that repository, and someone opening it on a second machine is not asking for their
spikes back. So it goes in `scope.json` beside `session.json`, keyed by repository path, and
the CLI can be given the same selection with `--solo` and `--hide`.


## The graph filter searches paths, not diff content

The interface specification asked for `-S`, git's pickaxe. It answers a different question from
the one a filter is asked. `-S` searches the *content* of every diff for a string, so searching
`sidebar` returns every commit that added or removed that word anywhere, and it walks every
commit and every diff to do it — minutes on a repository of any size, against the seconds the
other three passes take.

What somebody typing a file name into a filter means is "which commits touched this", and a
pathspec answers exactly that from the index the walk already has. `:(icase)*query*` matches any
part of any path, case-insensitively, the way the message and author passes match.

Searching diff content is its own thing, with its own affordance and its own warning about the
cost. It is the `code:` qualifier (`code:text` as `-S`, `code:/regex/` as `-G`), which the find
box's **In changes** button writes for you; the button's title says it reads every diff, the
tally counts the seconds once it passes two, and a Stop button keeps the query while letting the
walk go. `coral find` answers the same query from the command line.

## A shallow clone is grafted rather than refused or shelled out to

gix's traversal does not read `.git/shallow`, so a shallow clone's boundary commit sent the
walk after a parent that was never fetched and the graph came back as an error. Three ways out
were on the table.

Refusing to draw a shallow repository was never one worth having: `west` clones every module in
a Zephyr workspace one commit deep, so that is a whole class of real workspace where most tabs
would show nothing.

Falling back to `git rev-list` for these repositories would have worked — git grafts natively,
and a shallow clone is small by definition, so the subprocess cost would not have mattered. It
was rejected because it makes the subprocess stream a production path rather than the oracle it
is, and then two implementations have to agree about every later feature rather than one being
checked against the other.

Grafting at the point the walker reads an object is what git itself does, costs a copy of one
commit, and leaves a single implementation in production. The one thing it forces is putting
the commit-graph aside while grafting, since the graph records the parents the clone does not
have; git refuses to write a commit-graph for a shallow clone for exactly that reason, so no
real repository loses anything by it.

## A profile's identity is written into each repository, not laid over git's own configuration

The alternative was a config layer: give each profile a `gitconfig` of its own and run every
git child with `GIT_CONFIG_GLOBAL` pointing at it. It applies instantly, everywhere, and writes
to nothing the user owns, which is a real argument for it.

It was rejected because it makes Coral and the terminal disagree, which is the one thing the
engine has refused to do everywhere else. `config.rs` already says why the app level lives in
the user's own git configuration: "putting them there means the command line sees the same
settings rather than a private store git would ignore." Substituting the global would take the
user's aliases, their merge tool and everything else they have configured *out* of Coral while
leaving them in their shell, and a commit made in one would be authored differently from a
commit made in the other. Debugging that from the outside is close to impossible: `git config
user.email` in the same directory answers correctly and Coral still commits as someone else.

So the identity goes where git already looks for a per-repository answer, `.git/config`, using
the same `set_identity_local` a settings screen would. Automatically when the repository is
cloned or created under the profile, since there is nothing there to overwrite. Never on a
repository that was merely opened: the Profiles pane says who that repository commits as, says
when it differs from the profile, and offers one button. A repository is somebody's, and
changing how it records authorship because they looked at it is not a thing to do without
being asked. That button writes only what the profile sets: a profile that names no ssh key
leaves the repository's own command, and its public key, where they are, as a profile kept
from 1.9.4 with a credential helper alone did not, and a signing setting the profile leaves
unset is the repository's own, where a key alone unset its format, its program and whether
it signed. A clone, or a repository made from the start page, that ends once another profile
has been taken up is not opened under that one: it has the first's identity and key, and opened,
it joined the other's tabs and recent list.

## What a profile does not own

Three things stay outside, each because an existing rule already places them.

**Which branches are hidden** is a fact about the repository, not about who is looking — the
entry above about `scope.json` makes the case, and someone opening the same repository in
another profile is not asking for their spikes back.

**Which git Coral runs** is one process-wide setting: `Experimental::apply` calls
`use_git`, which sets it for the whole application. A per-profile answer would either need a
restart on every switch or would silently apply to the profile you had just left.

**Theme, pane widths and view preferences** stay in `localStorage` under the rule at the top of
`ui/src/state/views.svelte.ts`: they belong to the person at the window. A profile is which set
of repositories that person is working on, not a different person, and nobody wants their
window to change shape because they switched from work to personal.

## The new-tab button sticks rather than moving out of the strip

It was moved to the far end of the title strip once, because inside the strip that scrolls it
went off the end with the last tab and past a dozen repositories there was no way to open
another. That fixed the reachability and lost the place people look for it, which is
immediately after the last tab.

`position: sticky; right: 0` gives both: adjacent to the last tab while they fit, pinned to the
trailing edge once they do not. It is full height and painted in the strip's own ground because
tabs scroll underneath it. The tab search stays outside the strip, and that is not an
inconsistency — it exists for the case where there are more tabs than can be looked through, so
it is the one control that must never be among them.

## A panel's backdrop is not the title bar

Every dismissible panel in the window puts a full-viewport backdrop behind itself and closes on
a click anywhere on it. The tab drawer's did nothing, and only the tab drawer's.

The reason is where it is mounted. `TabBar` lives inside the title strip, so its backdrop is a
child of the element carrying `onmousedown={stripDrag}` — the handler that moves the window.
A backdrop is not a button, a tab or an input, so the handler treated a press on it as a press
on the bare strip and handed the pointer to the window manager. No click is delivered after
that, so the drawer stayed open however far outside it you pressed.

`stripDrag` now steps over `.scrim` as it already steps over every control. The regression test
asserts that no drag is started rather than that the panel closed: under vitest the window is a
mock that swallows nothing, so the click lands either way and only the drag shows the fault.

## A pinned ssh key also has to turn off the user's ssh config

`IdentitiesOnly=yes` was documented here and in the engine as the thing that makes a pinned key
the key. It is not, and the gap is silent.

`-i` on the command line and an `IdentityFile` inside a matching `Host` block do not compete:
they accumulate into one identity list. `IdentitiesOnly=yes` restricts ssh to that list, which
already contains both. Worse, the order the list is offered in is not the order it was built
in — ssh puts the identities the agent holds first, in the agent's own order — so which key
wins is decided by whatever `ssh-add` ran first.

Measured against a real host, with a `Host` block naming a second key for it:

```
ssh -i <chosen> -o IdentitiesOnly=yes -T git@<host>     the config's key, wrong account
ssh -F none -i <chosen> -o IdentitiesOnly=yes -T ...    the chosen key
```

The failure is the worst shape available: authentication succeeds, so there is no key error,
and the host answers about the account that did authenticate. Cloning a repository the other
account cannot see reports that the project does not exist or you have no permission, which
reads as a wrong URL or a missing grant rather than as the wrong identity.

So a pin writes `-F none` as well. The price is real and is stated on both screens that offer
the choice: a pinned repository reads no `~/.ssh/config`, so `ProxyJump`, a per-host `Port` and
a `HostName` alias do not apply to it. That is why nothing is written at all unless a key was
actually chosen — the agent remains the default, and the default still honours the file
completely. `none` rather than `/dev/null` because Windows has no such device; OpenSSH has
accepted it since 8.4.

Somebody who has already built host aliases for this — one `Host` per account, each with its
own key — should keep using them and leave Coral on the agent. Their alias in the URL does the
same job with the config intact, and it travels with the remote rather than with one client.

## A `core.sshCommand` Coral did not write is kept as it is

What a level's `core.sshCommand` says is one of four things: nothing, plain `ssh` (the agent),
Coral's own pin of one key (`ssh -F none -i <key> -o IdentitiesOnly=yes`, word for word), or
anything else. Until 2.0.1 there were only the first three: a command
written by hand that named no key, `ssh -o ServerAliveInterval=30` or `ssh -F work_config`,
read as the agent. The pane said so, its key test ran a bare `ssh`, and saving the pane for
any reason, the credential helper say, wrote plain `ssh` over it and lost what it said. A
command with a key and something more lost the something more the same way.

So anything that is not exactly one of Coral's own shapes is the user's own command. The pane
names it and offers it as a choice of its own while it is there; a test runs it as written;
and a save leaves `core.sshCommand` alone unless the choice was changed, comparing what the
value there amounts to rather than its spelling. Coral never writes such a command, only
keeps one.

A pane's save writes only what was changed in the pane, and only into the repository it was
filled from: a save waiting on its key's check while another tab came to the front wrote one
repository's key into the other. It sends back what it was filled
from with what it holds, and a setting left alone is not written, whatever is there now: one
edited or unset in a terminal since is the newer word, so a save of something else leaves it.
Sent back as read and compared with what was there, a command written since unset itself on a
save of the helper, and a key pinned since went back to the one read. The signing pane saves
the same way: the app level alone reads `commit.gpgsign` from an `includeIf` as unset, and the
`false` sent back for it, written after the include, turned signing off for every repository
the include was for. A repository's signing form shows what git uses there, its own values
where nothing reads over them, and sends its own value for each field left alone, with the
format it shows. Where the working tree's own `config.worktree` sets another format or program
than the repository's file, the form showed the file's, with the keys of the one in force: a
key generated or picked there was saved as no change, git handed it to the other program, and
every signed commit failed. A save, or a key generated, for another format than that file sets is refused, naming
it. A switch of format compares the program with the one the form was
filled with for its format: compared with the one in force, a program of the repository's own
that `config.worktree` overrides was taken for one typed, and saved as the next format's. Filled from
the app level, which cannot see an include for this repository, a save of the tags box wrote
the app level's key and `commit.gpgsign = false` into a repository the include signed.
"Follow every repository's settings" is asked for outright and clears every override,
whatever was read, every credential helper the repository lists with it, an empty one ahead of
the rest still turning the app level's away; so does applying a profile, which writes what it
sets. The helper field emptied in the repository's form drops the list the same way, and a
helper changed there replaces the entry the form showed, not one a terminal added after it
since; one typed where the form showed none goes after any added since, where it took that
one's place. Following the app level again drops the program of every format the repository sets,
not only the one in effect: another's left behind came back with the next change of format.
One a file the repository includes sets is that file's, and stays, as does a public key or
helper only an included file sets: asked to clear it too, following the app level was refused
whole, the repository's own key and command left in place. A command only an included file
sets is another matter: it is what git signs in with once the repository's own is gone, so
following the app level is refused over it, naming that file; skipped, the save said it was
done and every push went on with the include's key. A public key emptied in the form is asked
for as plainly, and refused the same way, where the include brought it back with the next
read, and so is the helper field emptied where the helper it showed, the one git reads last,
is listed by a file the repository includes: the save said it was done, wrote nothing, and git
went on asking the include's helper. One the repository's own file lists last goes, beside an
include's ahead of it that was asked all along; an include holding only git's empty entry
lists no helper, and counted as one it refused a save that did what it said. The entry weighed
is the one the form showed: where git reads another last since, from a terminal, the clear is
refused, where it dropped the helper the form never showed and kept the one emptied. Following the
app level drops the repository's own helpers even where an include after them lists one of
its own, which stays. One the working tree's own `config.worktree` sets is refused, naming
that file: left there, it went on being used under a save that said it was done.
`coral signing-set` changes only what it names; the rest, written as unset, stopped commits
being signed. A key set with no format named is for the format git signs with, the working
tree's where `config.worktree` sets one: for the repository file's, it was refused.

A pin is a key only word for word. `ssh -i <key>`, with or without `IdentitiesOnly`, lets
`~/.ssh/config` offer another key first, and a path the shell reads more into (`$HOME`, a
backquote, a `;`) is not the path it seems to name; read as the key, either was tested as
Coral's pin of it, which passed where the real fetch signed in as someone else. A value set
to nothing is a command too: git runs it and every fetch over ssh fails, so the pane says so
rather than naming the agent, at either level, and a save keeps it as it keeps any other. At
the app level, where the agent is said by saying nothing, a
plain `ssh` written there by hand is kept when the agent is saved, and a key field cleared
unpins the key rather than keeping the pin the form read.

Each level is read with the files it includes, as git reads it: without them, signing turned
on in an included file read as off, and a save of the app level wrote `false` after the
include, which won. The app level is read from a directory that is no repository, the system's
temporary one, with git kept from looking above it: git weighs an `includeIf "gitdir:..."`
against the directory it runs in, and read in the repository open, the app level showed that one
repository's command, or credential helper, as every repository's, and a save wrote it there
for all of them. From nowhere, a `gitdir:` or `onbranch:` include applies to no repository,
which is what the level is. A set replaces every value of the key at its level, since git turns
away a plain set over a key given twice and kept reading the old ones. `credential.helper` is
the exception: it is a list git asks in turn, and the pane shows its last entry, so it is
written only when that entry changed, and then in its place alone (`--fixed-value
--replace-all`); the other helpers stay, and so does an empty entry clearing the system's, as
Git Credential Manager writes one. An empty last entry is that reset, shown as no helper, and
one typed there goes after it: put in its place, the helpers it turned away answered first. A save goes to the level's own file, which git reads before
the files it includes, so a key read from one of those is not saved over: written beside the
include it changed nothing, or half a save took, a new signing format with the old key, and
every signed commit failed. A save that would change such a key is refused before anything is
written, naming the file to change it in. git runs whichever of `gpg.program` and
`gpg.openpgp.program` it reads last, at every level, so that is the program read, and a change
goes under that name; cleared, both names go, or the other is the one git runs. Every rule
below weighs the two names as one setting: an include or a working tree's file naming it the
older way lost it to a program written under the newer. The program is kept per format and the
form shows the one of the format it read, so a program left as read is no change, whatever
the format: changed alone, the format wrote the old format's program under the new one's name,
or cleared the new one's program the form had never shown. A format picked shows that format's
own program, read at both levels for each format, and the keys it lists: kept, the old one
listed gpg's keys for X.509 and made an OpenPGP key with `op-ssh-sign`. One typed before the
switch stays, as asked for, and one changed after it is weighed against the program the form
showed then: weighed against the old format's, a program emptied, or typed as the old format's,
passed for one left as read and was not saved. Whatever a save leaves the form showing is
listed again, a format picked while it answered included.

Where in its file a level's value goes decides what an include does to it, conditional or not,
and a conditional include that is not this repository's is not seen from it at all. A key new
to a level goes in the last section of its name, or a new one at the end; written after an
`includeIf "gitdir:~/work/"` that sets it, it took over every repository the include was for,
and those signed in with the personal key. A cleared key gives way to an include ahead of the
level's own value, which comes back: the agent was chosen and every repository ran the
included key. So a save that would land a key after an include that sets it, or clear one an
include ahead of it sets, is refused, naming that file; a value replaced where it stands stays
ahead of or after whatever it was. Where git adds a key is read off a copy of the level's file
git has added it to: a section holding only a comment lists nothing, and git wrote into one
after the include a key that read as landing ahead of it. An include is followed as git follows
it, ten deep, whatever its condition: the level is read for more repositories than the one
open, and an `includeIf` inside an included file, weighed against the open repository, read as
setting nothing for every other. `credential.helper` is a list git asks in turn,
so an include's helper is hidden only by an empty entry after it, and brought back only when
that goes, which the whole list going does: following the app level again is refused then. A
working tree's own `config.worktree` is read over the repository's file once
`extensions.worktreeConfig` is on, so a key set there is refused at the repository level, not
saved where it changes nothing. Applying a profile checks its ssh and signing parts against
these rules before writing any part, and writes its identity first, through the same checks:
refused half way, it left the repository committing under the profile's name with the old key.
Its ssh part is saved as an edit of what the repository's own file holds, as its signing part
is, so what it leaves is not touched: read as unset there, a command or helper the working
tree's own `config.worktree` sets was cleared to say so, and the whole profile was refused over
a file it never names. Following the app level in the signing pane refuses over a key or
format `config.worktree` sets, as the ssh pane does: read as unset by the repository's file,
they were dropped from the save as unchanged, and git went on reading them.
A half of the identity the profile leaves unset is the repository's own: unset, git dropped the
emptied `[user]`, the email went into a new one after an include, and the signing key, landing
there too, was refused with the rest already written. A name emptied, as a blanked field once
wrote it, reads as none and is unset, so a save writes every value before any removal: the
section an unset empties goes only once nothing more is to go into it.

The app level is two files where both are there: git reads `~/.config/git/config`
(`$XDG_CONFIG_HOME/git/config`) ahead of `~/.gitconfig`, and `--global` reads and writes
`~/.gitconfig` alone. A key the first sets, itself or through an include of any condition, is to
a save in the second what an include ahead of it is: written new there, it took over every
repository the first's `includeIf "gitdir:~/work/"` was for, and cleared there, the first's
came back. Both are refused, naming the file. One `~/.gitconfig` sets already has that place,
and stays the user's to change; a helper in the first is asked ahead of the rest whatever is
saved, as an included one is. Without a `~/.gitconfig`, `--global` reads and writes the first,
and these are the rules above; with `GIT_CONFIG_GLOBAL` set, that is the only file. A
`~/.gitconfig` that links to the first is one file under two names, and nothing is ahead of it:
every clear there was refused as set ahead of the file it was made in.

## A forced push stands on what was read

Until 2.0.1 the window forced a branch with a bare `--force-with-lease`, which compares the
remote with the remote-tracking ref as it is when the push runs. Anything that fetches moves
that ref: the window's own timer, the terminal beside the graph, an editor. A question left
open long enough for a teammate's commit to arrive and be fetched forced that commit away.
Two more gaps sat beside it. The branch was named, not its commit, so a reset in the terminal
while the question was open widened what was forced. And a name with no colon is mapped by
git: under `push.default=upstream` a branch following `origin/main` forced `main`, and a `+`
in `remote.<name>.push` lifts any lease.

So `lease.rs` reads a plan once, the remote-tracking value `X` and the branch's tip, and the
force is `--force-with-lease=refs/heads/<b>:X <remote> <tip>^{commit}:refs/heads/<b>`: an
explicit expectation, an explicit source, an explicit destination and no `+`. The `^{commit}`
is there because git reads a source as a ref name before an object id, and a branch may be
named with forty hex digits. A pre-push hook is told that source as the local ref, where a plain
push names `refs/heads/<b>`, so a hook that goes by the local ref's name passes the force by;
the remote ref still names the branch, and the pinned source is the point of the force. A fetch in between makes
it "stale info", and the branch having moved here is refused before git is asked. Not
`--force-if-includes`: with an explicit expectation git ignores it (git-push(1)). The cost is
that an object id cannot carry `--set-upstream`, so a force leaves the upstream as it was.
`push()` itself refuses to force anything but a named tag, and any refspec it is given with a
`+`, so neither the window nor `coral push --force-with-lease` can send a branch on a bare
lease; the CLI's flag plans and forces as the window does, at once. A mirror is refused
outright: git pushes one whole. A `+` in `remote.<name>.push` is another matter: it is the
repository's own instruction to force that branch on every push, git follows it on a plain
`git push`, and Coral's plain push is git's. Coral does not plan a force for such a remote
(`maps_pushes`), and does not second-guess the instruction on a plain push.

The same-name destination is only sure where git's own push would have gone there. After a
refusal, git's rejected line `refs/heads/<b> -> refs/heads/<b>` says so. Force from the push
menu has no such line, so it is planned only when `<b>@{push}` is `refs/remotes/<remote>/<b>`
and git's push remote for the branch (`%(push:remotename)`) is that remote: a
`remote.<name>.push` mapping to `me/*`, or a branch following another name, had it replace a
teammate's branch of this one's name, and a fork whose fetch writes under `origin/` makes
`@{push}` name origin's ref for a push that goes to the fork. `@{push}` is the destination
mapped back through the remote's fetch refspec, not the destination itself, so a push mapped to
`alice/*` and fetched back from there into `origin/*` read as pushed to its own name: nothing
is planned for a remote with any `remote.<name>.push`, whose mapping only a dry run can apply.
Nothing is planned where git cannot resolve `@{push}`, which includes a branch never fetched
from its remote. The tracking ref stands for the remote's branch only where the fetch files
`refs/heads/<b>` there and no other refspec, the remote's own or another remote's, fills it:
a fork filing into `origin/*`, with the branch following the fork under
`push.default=upstream`, had a force planned for origin that git's own push refuses. A
remote whose fetch files anywhere outside `refs/` has nothing planned, as git's fetch and
`@{push}` read such a destination as two different refs. A pattern filing there fills
nothing, as `fetch` ignores it, but `@{push}` reads it as a ref name all the same
(`get_fetch_map` in git's remote.c): `+refs/heads/revi*w:origin/featur*` had a force planned
on `feature` for a push of `review`. One that is no pattern is filed as a branch
(`get_local_ref`), while `@{push}` gives it as written: `+refs/heads/review:origin/feature`
had `@{push}` read `refs/remotes/origin/feature` until a branch `origin/feature` was there,
and the same force planned. Compared as written, a fork filing as `remotes/origin/x` had gone
unseen and the force was planned again. Under `push.default=upstream` and a
namespace fetch (`refs/heads/alice/*:refs/remotes/origin/*`) `@{push}` read as the branch's own
name while the ref held another branch, and a force planned on it replaced what the lease had
never seen. Nor is anything planned for a remote with a push URL of its own, which has no
tracking ref for where it pushes; for the same reason no pull answers a refusal from one. git
pushes to every push URL a remote has, so one of several is enough: only the last was read,
and with the fetch URL last a force was planned, and a pull offered, for a push another URL
had turned away. A remote's one URL with no push URL is pushed where it fetches, rewritten by
`url.<base>.pushInsteadOf` or not: that rewrite is the user's own word that https to fetch and
ssh to push are one repository, and compared as spelled it read as a fork and a refused push
asked nothing at all. Push URLs are compared with the fetch URL as bytes, not as shown, where
an escaped `\xff` equals a URL spelled that way, and one holding a newline, which
`git remote -v` prints across two lines, is never taken for it, nor is an empty one, which git
2.46 reads as clearing the list and earlier gits as a URL. The core says this once, as
`Remote.pushesWhereItFetches`, for the lease, the CLI and the window alike, and the lease reads
it again as the force runs: a push URL added in a terminal while the question was open took the
force to a fork the plan never read. The plan keeps the URLs it read, the fetch URL and then
where pushes go, after git's rewrites, and the force goes only while they are the same: a
`remote set-url`, an `insteadOf`, or the remote removed and added again elsewhere took the
force to another repository, wherever its branch stood as origin's had. Each URL is kept in a
spelling of its own, as it is when it is plain text and escaped whole, backslashes too,
otherwise: as shown, a URL that is not UTF-8 read the same as one spelled with its escapes,
and pointed from one to the other the force went there. What else says how git reaches the
remote, `remote.<name>.receivepack`, `core.sshCommand`, a remote helper, is not read again: it
says how to get to the place the URLs name, and a setting changed in the seconds the question
is open, to reach another repository through it, is the user's own doing in a way a fetch on
the timer is not. A branch following two upstreams has none planned: git's own push refuses
it, "multiple upstream branches", while `@{push}` still names the first. An empty
`branch.<name>.merge` counts as one of the two, as git counts it: left out, the window forced
where git's own push refused. Nor has a repository with a remote defined by a file of its own in
`.git/remotes` or `.git/branches`, which git reads where the configuration names no URL and
which no `config` lists: a fork there, filing into `origin/*`, went unseen beside origin. The
CLI has no refusal line either, and a remote and branch named on its command line went
unchecked, so `coral push origin feature --force-with-lease` replaced a teammate's `feature`
where git's push of it went to `alice/feature`. It asks git itself, with `git push --dry-run`,
where the push would send the branch, and forces only when that is its own name. The window does
not: the dry run is another connection, and another credential prompt, for an answer its refusal
line already gave.

What the user names goes after `--end-of-options`: `coral push origin -- --force` reached git as
`--force` and replaced a teammate's commit with no lease at all. So does every name the command
line hands on: a branch or tag named `-f` moved the one named as where it goes, `coral checkout
-- -f` and a soft reset to `--hard` threw an edit away, a fetch from `--prune-tags` deleted the
tags only here, and asking a remote named `--upload-pack=…` for a tag ran the command. So does a
revision handed to a rebase, cherry-pick, revert, merge, log, line history, comparison or code
search: `coral rebase -- --skip` while a rebase was stopped dropped the commit and the
resolution staged for it, `--output=<file>` wrote over the file, and the code search's
`--open-files-in-pager=<command>` ran the command. So does a revision written to patches or
listed for an interactive rebase, and a working tree's path and commit: `--output=<file>`
emptied the file there too. A patch file named `-` is applied as `./-`, since `am` and `apply`
read `-` as their input even after `--`. Two branch names are past the reach of any of this:
`git checkout` reads `@` as HEAD and `-` as the branch checked out before, wherever they stand,
so an undo or redo that would go back to a branch of either name is refused before anything
moves, and so is the window's checkout of one: a branch named `@` "checked out" left HEAD where
it was, and the reset to `origin/@` that follows moved the branch HEAD was on. The window
otherwise names a ref by its full name wherever a branch need not be switched to, since git
reads a short one as the first ref it finds: `v1` merged a tag where the branch `v1` was meant,
the tag's Checkout switched to the branch, and `origin/foo` reset to a local branch of that
name. So does a ref dragged onto a branch, which carries the ref itself rather than its name,
and the branch a tag or another branch is fast-forwarded to; a branch is dropped only onto a
branch. So does a branch's upstream, and a commit with no ref goes by its whole id: abbreviated,
a branch named like it was merged instead. A merge hands git the shortest name that still means
the ref, which git writes into the message as it would one typed: by the full name, history kept
`Merge branch 'refs/heads/x'` for good. Where git reads that short name as something else it
stays full: `@` merged HEAD into itself, a full commit id merged that commit, `-` the branch
checked out before, and `FETCH_HEAD` the file a fetch leaves. A branch dropped onto a remote
branch brings nothing in, and says why: only a push moves a remote branch, which is its own
branch dropped onto it, offered only where a branch of that name is here. Checked out first, the remote branch detached HEAD and the merge into it
was refused, and a local branch called like it, checked out, took the merge. A remote branch with no local one of its name is checked
out by making that branch from it, as git's guess does and with the tracking the guess sets: by
the name alone git guesses only where nothing else answers to it, and a tag `foo` was checked
out detached instead. A name is a name and never a path: `coral checkout docs`, with no branch
of that name, restored the folder from the index over its edits, `coral reset docs` unstaged it,
and a file named for the commit an undo resets to made the reset read the name as both, so all
three end in `--`. A detached HEAD is gone back to as `<oid>^{commit}`, and a full commit id
given to checkout goes as one, since git checks out a branch named for the commit first, at that
branch's commit; full for the repository's own hash, since a 64-digit name in a SHA-1 repository
can only be a branch. A full name another ref also answers to is refused for checkout, and as
the start of a branch made and checked out: git reads a name as a branch first even spelled as
a full ref, and checked out a branch called `refs/tags/v1` in place of the tag, and a branch
made from `refs/remotes/origin/x` beside a tag of that name had the tag's tree written into the
index before git died over which was meant. `--` itself is refused as a name to check out, reset to or go back to: git
reads it as the end of the revisions even past `--end-of-options`. Two cannot take it where the
name goes, and a name starting with `-` is refused there: past `--end-of-options`, `blame` reads
the `--` that keeps its path a path as one more revision, and `pull` hands the remote on to
`fetch` without it, where `--upload-pack=…` still ran. git before 2.43.1 does not take the
marker where a command keeps `--` for itself (RelNotes 2.43.1): `checkout`, `reset` and `grep`
read it as one more revision and died, and Ubuntu 24.04 ships 2.43.0. There those three go
without it, and a name starting with `-` is refused, since git would read it as an option; an
undo back onto a branch named like one is refused whole, what it moved besides HEAD put back.
`cherry-pick` and `revert` dropped the marker on its way to the revision walk there, which read
the name after it as an option, so a branch `--all` picked every branch's commits: on that git
they go without it too, under the same refusal.

Whether Force leads the refusal is a separate question, asked so that a branch rebased after
it was pushed is not answered with a pull, which brings the old commits back beside their
replacements. It leads only when every commit it would replace (`X ^tip`, without
`--cherry-pick`, whose patch ids ignore whitespace) is shown to be this clone's own. Four
checks, each the only one that catches some case, and every test in `tests/lease.rs` that
pins one fails without it:

1. The history is not shallow and the count is between 1 and 1000. None at all is a plan of
   its own, `Nothing`: the remote, as last fetched, has nothing this branch lacks, and a
   refusal with that plan means the lease is already stale, so Force is not offered.
2. The tracking ref's reflog last took `X`, every replaced commit is reachable from a value it
   took by `update by push`, and none from a value it took any other way (a fetch, the clone).
3. What the ref held before its oldest entry, `<ref>@{N}`, counts as taken some other way. A
   clone writes its remote-tracking refs with no reflog, and an expired or deleted oldest
   entry would otherwise hide the fetch that brought a commit in. Requiring the reflog to
   reach the ref's creation instead never let Force lead on a branch that came with the clone.
   Entries go from the middle too: `gc` expires those whose commits a forced update left
   unreachable. git warns "has gap" when an entry does not start where the next newer one
   ends, but only for the step into the entry it is asked for, so every entry is asked for
   and must be the one `log -g` read; a gap anywhere, or a reflog over 2000 entries, is not
   trusted. Logs are read with `--no-show-signature`: `log.showSignature` puts a line of its
   own before each record, which no email matches.
4. Every replaced commit's author and committer email is `user.email`. A remote-tracking ref
   pruned and pushed again has a reflog that knows only the push.

The limit is the email. Someone committing under the same address — the same person on a
second machine — whose commit reached this clone some way the tracking ref's reflog does not
record, a pull from a URL or another remote's name, and was pushed on from here, passes all
four. That is the one case where Force leads over commits this clone did not write; it is
still a lease on what was read, and still never the button Enter presses.

Anything unproven falls back to the pull-first question, which is always safe. Its pull names
the remote the push went to, even when the branch follows that very branch: a bare pull reads
the upstream as it is when the pull runs, and one set in a terminal since the window read it,
`git branch -u upstream/feature`, was pulled instead, with the refusal taken down while the push
was still turned away. Enter answers
nothing when Force leads, so a key pressed to dismiss the dialog replaces nothing.

## A branch the window pushes by name is named at both ends

The toolbar's push is git's own, and goes where the user's configuration sends it. Every other
push names a branch and a remote: the branch's menu, the remote's, a branch dropped on its
remote branch, and the request form's. Those send `refs/heads/<b>:refs/heads/<b>`, never the
branch alone. Named at one end, git picks the other: a `remote.<name>.push` mapping sends it
where the mapping says, forced with no lease where the mapping starts with `+`, and under
`push.default=upstream` it goes to the branch's upstream, so `feature` following
`origin/main`, dropped on `origin/feature`, fast-forwarded the remote's `main`. The request
form then opened a request from a `feature` the push never reached, or from a teammate's of
that name. The upstream is set as `--set-upstream` sets it, to the branch pushed to.

The toolbar's push with a remote chosen, and a pull from a named remote, name the branch in
full, `refs/heads/<b>`, still at one end so that git maps the push as it would the branch.
Short, git reads a name as a tag before a branch (gitrevisions(7), `<refname>`): a pull of a
branch with a tag's name took the tag, and its push was refused as matching more than one.

## Which key was offered is read from ssh, through a relay on PATH

What decides which key reaches a host is ssh, and only ssh says what it did: git prints nothing
about keys, and `GIT_TRACE` shows the command, not what the agent then offered. The pinned
command says which key was *meant*; a repository on the agent, a submodule with its own key, or
a config the user wrote decides the rest. So the log is ssh's own, at `DEBUG1`.

Getting that level onto every connection without changing which key any of them uses:

- `GIT_SSH_COMMAND` would have done it for one command, and that is what the key test uses,
  since `ls-remote` starts exactly one ssh. For an action it would override a submodule's own
  `core.sshCommand` and the pin a clone passes in the environment: the very choice being logged.
- A link named `ssh`, first on `PATH`, is reached by all of them, because every level's command
  (`ssh -F none -i …`, plain `ssh`, nothing at all) names ssh by name. The link is the running
  binary, which sees its `argv[0]` and runs the real ssh found further down `PATH`. It sits in a
  fresh 0700 temporary directory per action, gone when the action is.
- `-E <file>` rather than reading stderr: ssh writes everything it logs to the file, so its
  ordinary messages are picked back out of it and written to git as they come, and a
  `ControlPersist` master holds no pipe of git's open, which is what would hang a fetch.
- `-o LogLevel=DEBUG1` rather than `-v`, which logs the same lines. ssh passes its own `-v`s to
  the ssh it starts for a `ProxyJump`, named by the `argv[0]` it was given; through a wrapper that
  runs ssh by its path, that jump bypasses the relay and prints its debug lines into git's error
  output. The option is not passed on. Its price: a wrapper that puts a `LogLevel` of its own
  before Coral's wins, since ssh takes the first, and that connection is not seen.
- Only git's own transports and jumps are watched. A hook that runs ssh, a `-q`, or a command
  line that already says where ssh logs (`-E`, `-y`) gets the real ssh untouched.
- Nor anything asked to log below INFO. ssh prints a server's banner straight to stderr from
  INFO up, and in its log an error line looks like an INFO line, so at `LogLevel ERROR` the
  relay could not keep git's errors as they were. It hands ssh over untouched and the action's
  log says why no key is named. Knowing the level is an `ssh -G`, which runs a `Match exec` in
  the user's config a second time; that is the price of not guessing.
- A wrapper on `PATH` that runs "the first other ssh" finds the relay, and the relay the
  wrapper. The relay knows it has been reached through something it ran, because the `-E` it
  added is still in the arguments, which a jump's fresh ssh never carries, and then skips what
  it has already handed to.

Measured against a real sshd (`just ssh-test`): git's exit, output and errors are byte for byte
the same with and without the relay, for a key taken, a wrong account, a refusal, no answer,
`-q`, `LogLevel=ERROR` with a server banner, and such a wrapper, and every key logged matches
what sshd says it was offered.

Not on Windows. Git for Windows puts its own `usr/bin`, with its own ssh, before anything on
`PATH`, so a link there is never reached, and a relay that cannot be tested here is not shipped.
There the log names the key that is configured, and the key test, which needs no relay, still
shows what ssh offered.

## A submodule is handed the key, because it inherits nothing

A pinned key is `core.sshCommand` in the repository's own config, and a submodule reads none of
it. git clones and fetches each submodule in a child process running in *that* submodule's
configuration, which is a different repository; the superproject's local config is not part of
it. `-c` is no better, since git carries a `-c` in `GIT_CONFIG_PARAMETERS` and clears that on
the way into a submodule, along with every other variable naming the repository it came from.

Measured, with a command that records every time it is run:

```
core.sshCommand in the superproject   git submodule update --init    ran 0 times
GIT_SSH_COMMAND in the environment    git submodule update --init    ran on every attempt
```

So the key goes in the environment, which is what `clone` already does with it and for the same
reason. The failure this prevents is the silent one: ssh falls back to the agent, authenticates
perfectly well as whichever account it happens to offer first, and the host answers that the
repository does not exist. Nothing in that mentions a key, so the URL and the grant are what
get checked. `just ssh-test` stands a server up and asserts all three: that the superproject's
command does not reach the submodule, that the wrong key reports a missing repository, and that
the key in the environment arrives.

The key is then written into each submodule's own clone. A fetch from inside one — which is what
the window does once a submodule is open in a tab — is a git that reads only that configuration,
so without it the key would reach the first clone and nothing after. It is cleared there as well
as written, because a submodule left holding a key the superproject has moved off authenticates
as the wrong account, which is the whole failure again. Cleared is what was handed there and
nothing else: a command written by hand in the submodule's own clone, and a key or the agent
chosen in its own settings, which write Coral's own shapes, were unset on every update while the
superproject handed nothing. So each clone notes what it was handed, in
`coral.handedSshCommand`, and only a command equal to that note goes, read from the clone's own
file: read through a file it includes after it, a handed key passed for the user's choice and
stayed behind the include, its note gone, to sign in again once the include went. A clone handed
one before the note existed keeps it until the superproject hands something again.

What is handed is what git reads for this repository's working tree: its own
`config.worktree`, once `extensions.worktreeConfig` is on, over the repository's file, which
`--local` alone skips. Only into the submodule's own clone: a `.git` in its path that git does
not take for a repository sent the lookup up to the superproject, and the submodule's key went
over the superproject's own command. Nor through a link in its path, which git will not use as
the submodule (CVE-2024-32002): the clone it led to was another, the user's own, and its command
was replaced. Nor at a path `.gitmodules` names that the index holds no submodule at, which git
does not take for one: the repository there is the user's own, and its command was replaced too.

A submodule deleted takes its clone by its name, which a `git mv` or a `--name` given on adding
makes other than its path: by the path, another submodule's clone went, its unpushed commits
with it. One `.gitmodules` no longer declares has no name but the clone its folder's `.git`
points into, and never one another submodule goes by: named by its path, an undeclared
neighbour's clone went. Nor one whose `core.worktree` names another folder, as a copy of a
submodule's folder points into the clone the first still works in, and took it. A name that is
no folder of its own, `.` say, names no clone: `.git/modules/.` is every submodule's.

The key pinned to a submodule stays when it is deleted. It is in the configuration every working
tree shares, and another working tree, or the branch switched back to, can still have the
submodule: deleted in a linked working tree, the main one's lost its pin and signed in as
another account. A submodule added with no key chosen clears one left under its name instead,
which was the deleted one's: handed it, another repository signed in as that one's account.
Unless another working tree's `.gitmodules` still declares a submodule by the name: added again
in a linked working tree, the main one's lost its key the way deleting it there did.

A repository that chose the agent over a key every other one is pinned to hands its submodules
that choice too: a local `core.sshCommand` of plain `ssh`, which names no key. Handed nothing,
the submodule's git would read the app-level pin, and the superproject and its submodule would
sign in as different accounts. Only a repository that sets nothing hands nothing, because its
submodules read the same app level it does.

A submodule may also be given a key of its own, for the repository whose vendored dependency
lives on another host. That is recorded in the superproject, as `coral.submodule.<name>.sshKey`
— it has to be, because the clone that needs it is the one that does not exist yet — and keyed
by name rather than path, which is what git does with everything else about a submodule.

## One `git submodule update` per submodule

Updating several submodules used to be one `git submodule update --init` naming them all, split
only where two needed different keys. git clones every submodule it is given before it checks
any of them out, and one clone that fails ends the whole command:

```
git submodule update --init -- vendor/tools lib     lib's clone refused
  → "Failed to clone 'lib' a second time, aborting"
  → vendor/tools registered, its working copy empty, every file staged as deleted
git submodule update --init -- vendor/tools         HEAD is already the recorded commit
  → nothing checked out; the files stay deleted
```

The second line is what makes it worth avoiding rather than retrying: the submodule that only
needed checking out is left in a state no later update repairs. So each submodule gets a
command of its own, the rest are still tried when one fails, and the first failure is what is
reported. It is also what lets each carry its own key, since one environment cannot carry two.
The cost is a process per submodule, which against a clone or a checkout is nothing.

## Undoing a commit keeps the work; undoing anything else does not

Restoring refs is only half of an undo, and the half nobody sees is what happens to the files.
It ended in a hard reset, which is right for everything that rewrites history: a merge leaves
files on disk that belong to the merge, and taking the merge away has to take them too.

Committing was not journalled at all, so Undo answered "nothing to undo" straight after the one
thing everybody does most. Journalling it with the existing machinery would have been worse
than the gap: the hard reset would have deleted exactly the work the user pressed Undo to get
back.

So an entry says how the working copy comes back. History rewrites keep the hard sync. A commit
gets a soft one, which is what `git reset --soft HEAD~1` does and what every client that offers
this means by it: the branch steps back and the change lands in the index, where it was a
moment earlier. The dirty-worktree guard is skipped for that case alone, because a soft reset
overwrites nothing and refusing would refuse the one undo that is always safe.

Redo of a commit brings its files with it, as `git checkout` would: the two-way `read-tree`
below, from the commit the index describes, or from the empty tree for a first commit. A soft
step forward stood in for it, and a change discarded after the undo came back staged against
the commit, in reverse, for the next commit to take out again. Where the files cannot be
carried, because they hold changes of their own, the redo is refused rather than done soft.
When the files already hold the commit, as after unstaging its change, the sync is hard: that
writes no file and leaves the index matching. Every other operation's redo syncs, and a mixed
reset is not redone over a staged version of a file whose working copy has moved on from it,
which the index alone held.

The sync refused over any change anywhere in the worktree: a merge undone while another file was
being edited said "commit or stash them first", though it writes none of that file. When other
files hold work, the sync is a two-way `read-tree -m -u` from the commit the index describes to
the one coming back, which is what `git checkout` does with local changes: it writes only the
files that differ between the two, keeps the index for the rest, and refuses, writing nothing,
when a file it would write has changes of its own. Its dry run (`-n`) decides before any ref
moves. Only on the branch HEAD stays on, and never while an operation's conflicts fill the
index; everything else still refuses.

The field defaults to the old behaviour, so a journal written before this loads and behaves
exactly as it did.

Nothing is stepped while a merge, rebase, cherry-pick, revert or bisect is under way: the
operation holds HEAD and the index, and a step under it was half done, or put a branch back
while git went on rebasing it, nor while the rest of a cherry-pick or revert of several commits
waits in `sequencer/todo` after its stop was concluded with a plain commit. Such a run, or one
stopped on a merge given no mainline, is ended from the stop's continue, skip and abort, and
skip and abort are refused while anything is staged: git sets the index back to HEAD there,
with no conflict being settled to explain what went. Nor once HEAD has
moved since the step, in a terminal say, where the step would move HEAD or the branch it is on
now. Nor when the branch a step puts HEAD back on has moved or gone since and the step does not
move it itself: going back resets it to where HEAD was, and what it had gained since, from a
fetch or a commit in another working tree, was left on no branch at all. The checkout is
`--no-guess <name> --`, so a name is never taken for a folder or a remote's branch. A detached
HEAD moves as a branch does, by a reset that keeps the files the step says to keep.

A step is taken whole or not at all, so a failed one can be tried again: refs moved and then
left there made every later undo say they had moved since. The refs move in two
`update-ref --stdin` transactions, the deletions and then the rest; one would not do, since
git will not make `foo` while `foo/bar` stands even in the transaction deleting it, and undoing
a rename into its own directory has to. A `foo/x` made since, where a name coming back needs
its folder, or the other way round, is refused before either: deleted and made again, the refs
had lost their reflogs. When the second fails all the same, on a stale lock, the first is put
back, and where that fails too the error names each ref gone with its commit, as nothing else
then does. When HEAD and the files cannot follow, on
a lock or a branch another tree has checked out, the refs go back while HEAD is still where it
was; a branch HEAD would go back to that another tree has is refused before anything moves.
A branch HEAD leaves for another commit is deleted once HEAD has left it: gone first, the
checkout began from a HEAD naming nothing, where git reads every file the index holds as a
change, and a branch made at another commit and checked out could never be undone. One that
moves goes once HEAD has left it too: moved first, the checkout began from its other commit with
this one's files staged, git refused over every file the two differ in, and a branch forced to a
request's commit and checked out in one step could never be undone either. A rename
still deletes first, since its new name may stand where the old one's directory goes, and its
files are the same either way. Another tree part way through a rebase or a bisect is read from
its own git directory under `worktrees/`, not opened at the path git lists for it: a tree moved
with `mv` still works and is still listed where it was, and opened there it read as free and
had the branch it was rebasing deleted under it.
The guard against writing over an untracked file lists every one by name, whatever
`status.showUntrackedFiles` says, and a file made executable since is not the commit's copy.
An ignored file is as much the only copy, and `status` lists none: the paths the commit has and
the index does not, the only ones a hard reset can write, are looked for on disk instead of
listing every ignored file a built tree holds, by their names as bytes, which on unix need not
be UTF-8. A tracked file standing where the commit puts a folder, or a tracked folder where it
puts a file, is the step's own, which the hard reset swaps for the other; only something
untracked or ignored in the way, or inside such a folder, stops it. Every merge or checkout
turning `d/` into `d` was refused over a file git did not track, where there was none. A file
is tracked only when the index has it by that very name: a folder there, its files
skip-worktree and gone from the disk, made an ignored file of its name read as the step's own.
`status` and `diff` take a file marked `--assume-unchanged` on trust and `reset
--hard` writes over it all the same, so such files are compared on a copy of the index with
the marks taken off, and an edited one is a change like any other. A commit redone by carrying
its files is looked over for ignored ones too: `read-tree` turns away an untracked file where
the commit puts one and writes over an ignored one, and a file taken out of the commit, kept
out of commits since and edited, was written over.

A post-checkout hook's exit is checkout's, given after the switch (githooks(5)), as git-lfs's
is where git-lfs is not installed. Where HEAD stands afterwards says whether the step happened:
a step whose checkout failed with HEAD already moved is done, and one that failed later, on a
lock say, is recorded as taken and reported, so Redo puts it back rather than Undo stepping
past it. The command line journals a step that failed as the window does: a checkout whose
hook failed had switched branches, and `coral undo` said there was nothing to undo. A ref
already where a step puts it is that much of the step done, not moved since: the branch an
undo could not delete on a lock after its checkout made every redo refuse. A branch brought
back is in place only with its settings; made again by hand without them, it is refused as
moved. A `HEAD.lock` refuses the step before anything moves: `checkout` writes the other
branch's files and only then fails on it, and the refs went back over those files. So does a
reftable repository's `tables.list.lock`, which is every ref's, and a linked working tree's own,
which holds its HEAD; each ref's own lock and, for a step that deletes one, `packed-refs.lock`,
which a branch deleted after its checkout stayed behind on, with the step read as undone; the
index's for a step that moves HEAD, where a rename taken back had made its branch again, reflog
lost, before the checkout failed on it; and for a step that deletes or brings back a branch
`config.lock`: the branch's settings follow the ref, and were lost while the undo said it was
done. HEAD already where the step puts it is in place too: a rebase that stopped and was
aborted in a terminal left HEAD where the step found it, and every undo after said HEAD had
moved since. An operation that stops on its branch, as `git am` does, and is aborted there
comes to nothing in the journal, as a rebase's abort does: undoing the abort brought the first
patch's commit back with no `git am` under way. Carried on past a stop and stopped again, it
is a chain of entries each left open, and an abort that leads back to where the first began
folds the whole chain away. A hard reset made at a stop back to where the operation began is
the abort by another name, and folds the same way; what it threw away is in HEAD's reflog, as
an abort's is. The branch HEAD goes back to has its lock checked with the rest: a
stale one there failed the reset after the checkout, the step done and read as failed. The
command line journals a pull, a patch
applied and a rewrite as the window does: `coral undo` after a pull took back the tag made
before it.

Undoing a step onto a branch with no commit yet keeps a first commit's change staged, as any
commit undone does, but puts back what was staged before a pull into a new repository or a
checkout from an orphan branch brought its files: they stayed staged for the next commit to
take. The snapshot of a HEAD with no commit records the index as a tree, and the undo is a
two-way `read-tree` from the step's commit onto it, which keeps what was staged beside them and
refuses, writing nothing, over a file changed since. Onto the empty tree, as it first was, it
took off the disk every file staged there that the commit holds too, all of them after
`git checkout --orphan`, which keeps the files staged. A journal written before the record, or
a tree `gc` has taken since, keeps every file as it is. It is guarded as any undo that puts
files back is, against the staged tree: `read-tree` writes over an ignored file, and takes a
checked-out submodule's folder with everything in it, without a word.

A step that puts a file where a submodule is checked out, at its path, a folder above it or
inside it, is refused until the submodule is deinitialised; git takes the folder and
everything in it. Checked out is the test, not what the submodule's own `status` shows, which
leaves out an edit marked `--assume-unchanged`, an ignored file in a submodule of its own and
a repository cloned inside it, commits and stash with it. `git submodule deinit` refuses over
local changes itself and keeps the commits in `.git/modules`. A submodule the step only takes
out of the index keeps its folder. A file or link standing where the index has a submodule is
no file git tracks, and `read-tree` writes a gitlink's path over without a look, so it refuses
the step too. A file staged and in no commit is in neither tree a two-way `read-tree` reads,
nor is an edit staged to a file the step had, which it drops the same way,
and it is replaced without a word where the step puts a file at a folder it is in, deletes a
file named as that folder, or adds one beneath it once it is gone from the disk; an undo or
redo that carries what is staged across such a step is refused until it is committed or
stashed. One that is just what the step puts at its path is kept by `read-tree` as it stands,
and counted, the step's own file refused it: a soft reset across a commit that turned a file
into a folder could not be undone. An untracked file already holding what the step puts at its path is left as it is,
but a link to such a file is not that file: read through it, the link was written over with a
copy. Every checkout, `read-tree` and reset an undo runs is
given `submodule.recurse=false`: with it set, git forces each submodule's files to the
recorded commit over its edits.

## A push is not something undo offers

A push was journalled like any other action, and the only ref it moves here is the
remote-tracking one. Undo put that back and said "undid push" — or "undid force push main" —
while the remote kept every commit, and the graph showed them unpushed until the next fetch
said otherwise. Undo moves refs on this machine; what a push changed is on somebody else's.
So neither a push nor a forced one is journalled, as the command line never journalled one,
and Undo after one names the step before it, which it can take back. A fetch the user asked
for stays journalled: undoing it puts back what this machine knew, which is all the fetch
changed.

## Undo never moves the stash

The stash list is the reflog of `refs/stash`. Undo put that ref back where a stash had found
it — nowhere — and `update-ref -d` deleted the reflog, so undoing a stash, or a pull whose
autostash git had left behind on a conflict, lost every stashed change at once. Snapshots
therefore leave `refs/stash` out, as they leave out symbolic refs, and a step read from an
older journal is read without it. A stash on its own records nothing: it is taken back by
popping it, and Undo after one names the step before it.

A file is taken from a stash as the stash has it, the way one is from a commit: from the entry
what was tracked, from the untracked part `git stash -u` keeps in a commit of its own what was
new, and a folder from both. The untracked part is laid over what is there, since it holds only
what was new: restored as a whole folder, every tracked file beside those went. A file the stash
deleted is removed, as one a commit deleted is; one it never had is refused before anything is
written, where restored from the entry, a file committed since went with its edits. A folder,
the top included, is taken as git restores one, from a commit as from a stash: a file in it the
source did not have goes, one committed since too, as asked of the folder; named on its own, it
is the mistyped path refused above.

A conflict left deleted is removed by `git rm` without `-f`. git checks no conflicted path for
edits except a submodule checked out with work of its own in it (rm.c, `check_local_mod`), and
that one it refuses, where `-f` took the folder and the work in it. git makes that check, and
moves a repository kept in the folder into the superproject's, through our side's entry alone
(`get_ours_cache_pos`): where our side dropped the submodule, as a rebase onto an upstream that
dropped it does, the folder went with whatever was in it. Coral makes git's check there itself
(submodule.c, `bad_to_remove_submodule`) and refuses work, or a repository at any depth that
lives only in the folder. Where our side kept it, git checks with what the submodule ignores
skipped, so a repository nested in an ignored folder went with it; and git takes `status` at its
word, so did an edit marked `--assume-unchanged` or `--skip-worktree`. Coral refuses both,
whichever side kept it, comparing marked files as undo does; a skipped file only when it is on
disk, as a sparse checkout marks the files it leaves out the same way. A bare repository counts
as one, its HEAD, objects and refs at its top. What the submodule ignores is not work, as git
counts it, so a build's output goes with the folder, as it does when git removes one itself. A
folder that is a link, or is reached through one, is refused outright: `git rm` opens it through
the link and empties the folder it points at, a work tree elsewhere with its `.git`, before
failing to remove the link, and taking a side there moved the HEAD of that repository and staged
the link. A side of a conflicted submodule is checked out as `<oid>^{commit}`, as undo moves a
ref: a branch there spelled as the id is what `checkout` takes first, and its commit was
recorded for the side.

## A network operation is stopped by dropping it, not by asking it to stop

git's protocol has no polite way out, and there is nothing to poll while a connection hangs —
which is the case worth being able to stop. Both rule out a cooperative flag.

The runner already spawns children with `kill_on_drop`, so letting the future go kills git
wherever it reached. `transfer::watched` therefore races the work against a oneshot and drops
it if the switch is thrown. That also chooses the shape: a `select!` over a borrowed future
rather than a spawned task, so the operation can borrow its runner and its repository as it
always did, and nothing needs to be `'static` to be cancellable.

A clone leaves a partial directory when it is killed, and the code that would clean it up never
runs. A guard removes it on drop instead, and arms only when the destination did not exist
beforehand: a clone into a directory that is already there fails without creating anything, and
deleting it would take work that was never Coral's.

The first report is sent before git has written a word. A host that never answers produces no
progress, so a bar and a Stop that waited for the first record would never appear at all —
which is the one case the feature exists for.

Killing the child is not enough, and this was found by watching the process table rather than
by reasoning. `git fetch --all` runs a fetch per remote; stopping a wedged one killed the parent
and left its child still holding a socket to the host that was never going to answer. git is
therefore started in a process group of its own and the group is what gets signalled.

The signal goes through `kill` rather than the syscall, since the engine denies unsafe code and
one signal on a path taken only when somebody stopped something is not worth a dependency. The
form matters: `kill -KILL -<pid>` is read by procps as a second signal, does nothing, and exits
zero, so the guard looked like it worked for as long as nobody checked. It is `kill -s KILL --
-<pid>`, and the way that was caught was watching a cancelled fetch leave its child behind.

## A fetch on a timer is not one the user did

Fetching every few minutes is GitKraken's default and the window's too, on for ten minutes, but
nothing about it may look like the user acted. Run as an ordinary action it would have written an
undo entry each time and, since recording a change clears redo, emptied redo every ten minutes;
it would have held the flag that refuses a second action, so a click during it did nothing; and
it would have put a success toast in the corner over whatever somebody was reading.

So it is an action with `background: true`, which is not journaled, run through a path that holds
no `busy`. A user's own action that starts meanwhile awaits it rather than racing it for the same
refs, and the status bar says "Fetching…" and stops it on a click, so a fetch that hangs is never a
wait without a way out. It stays off the transfer strip, which takes its height from the panes and
so moved every row under the pointer while it ran. It reloads nothing itself: the watcher sees
`refs/remotes` move and does what it does for a fetch run in a terminal. It counts from opening the
repository, not from zero, because opening already walks the graph, and only while the window has
focus, because a rewalk nobody is looking at buys nothing.

It found a second fault on the way. Transfers were keyed by repository, and a second one under
the same key replaced the first's stop switch — which stopped it — and the first's clean-up then
removed the second's. Two fetches of one repository cancelled each other; the window had only
ever avoided that by running one thing at a time. A transfer under a key already held is now
refused, naming the one that is running.

## A question that arrives on its own waits a moment, and for the keyboard to rest

A refused push or tag, a host key to trust, a pull stopped by the remote's commits or by work
in the way, a switch by changes in the way, a remote tag to delete once the remote has been
asked, a working tree that would not go, a fixup made past its hooks: each is asked when an
operation ends, seconds after the click that started it, by which time the user is typing
somewhere else: the terminal pane, the commit message, the palette. The question took the
focus, on the answer Enter gives, so the next space pressed that button and the next Enter
answered it, and a pull ran that nobody had read the question for. A question asked when an
operation ends starts with the focus on itself rather than on a button, so a space presses
nothing, and takes no Enter or Space until it has been up for half a second with no key
pressed; each key pressed meanwhile starts the half second again, whatever takes it and
wherever it was typed: a list behind the question keeps its arrows to itself, so they were
never counted, and an Enter on the file row a staging had put the focus on as it landed
answered Pull and rebase. Such an Enter is no answer, and a staging that lands under a dialog
moves the focus nowhere; nor does a submodule's ssh key read landing under one, which put it
on the key picker behind the question, where an arrow changed the submodule's key. A Tab the
dialog's trap went round on was never counted, and Shift+Tab then a space a moment later
forced the branch from the refusal's last button. Escape still puts it away,
since cancelling loses nothing. Counted from the last key before it came instead, the hold
ended a few milliseconds after a question that arrived late in a pause, and one that arrived
after half a second's pause was not held at all: an Enter that ended a terminal command
trusted an unknown host key. A question asked by the key or click just made takes Enter at
once: held, the Enter typed straight after a branch's name was lost. One asked once a host has
answered, the name of a branch for an issue, is held the same way, and Enter created and
checked it out unseen. Held, a question that asks for text starts on itself too, not in its
field, which took the keys still coming for the terminal as the name; and a space typed into
the field and a newline into a box are text, so the hold keeps only the Enter that would
answer. Shift+Tab from the question itself goes round to its last button: the trap went round
only from its first, and from the question, ahead of it, the focus left for the sheet behind.
On Linux it went round from nowhere at all: WebKitGTK 2.52 reports Shift+Tab, GTK's
ISO_Left_Tab, with the key "Unidentified" on the Tab key's code, and every dialog let it out. The
trap reads a key as the shortcuts do, which already took that for Tab.

Whatever opened over the window hands the focus back, when it closes, to what had it when it
opened. A question asked over another, or one that put a menu away, is built before the first
is taken down, and noted the panel or the row on its way out: the focus fell to the page,
where the shell's shortcuts had the keys and Ctrl+Z undid the last operation. One that closes
under a newer one leaves the focus where it is and passes its place up, and the last to close
puts it back. A sheet that opens once something it waited for is done, the clean-up sheet when
the merged branches are read, the host's account when its kind is kept, stays shut when a
dialog opened meanwhile is up: opened then, it sat beneath that one and took its keys.

## Deepening a shallow clone is noticed by the file that says where history stops

`fetch --deepen` and `--unshallow` move no ref, and every check of whether the graph is stale was
keyed on refs: the window rewalked only when a ref moved, the cached walk was kept unless the
refs' fingerprint changed, and the watcher counted nothing outside refs, the index and the
operation files. The walk after a deepen was the short one, everywhere, until something else
happened.

The `shallow` file is what changes, so it is what is watched: its bytes are part of the
fingerprint, a change to it is a change to the walk for the watcher, and the window rewalks after
a deepen whatever the refs did.

## Opening a link needs a scope as well as the command

Tauri's opener checks the address against a URL scope after the capability lets the command
through, and the capability granted the command alone. With no scope every address is refused,
so every link the window offered failed in the built app with "Not allowed to open url" — and
nothing showed it, since the preview and the unit tests do not run Tauri. `allow-default-urls`
grants http, https, mailto and tel, which is every kind of address Coral links to, and a test
reads the capability and says why both entries are there.

## Code is coloured in the window, in a worker, from whole files

Highlighting could have been done in the engine, which already splits every diff into lines. It
is not, because every `Line` would then carry its tokens across the bridge and into the
generated types, for a view that can be switched off, and the CLI would carry them too. In the
window it costs one worker, a separate file the bundler emits beside the page, which the content
security policy already allows as `'self'`. A grammar compiled to WebAssembly would have needed
`wasm-unsafe-eval` added to that policy, so highlight.js, which is plain JavaScript with no
`eval`, and only its core with twenty-five grammars.

Colours are worked out from both whole files, never from the lines a hunk shows. Three lines
from inside a block comment look like code, and coloured as code they say something false about
the file. So the window reads both sides in full alongside the diff, the worker colours each
once, and a diff line takes the colours of its own line number on its own side — or none, if
the text there is not its text, as for a context line git printed from the other side under
ignored whitespace.

Six colours and no more, all muted: a diff's own tints are what a reader is looking for, and
forty scopes in forty colours drown them. No italics, since the code face ships a regular and a
bold only. The kernel's MAINTAINERS, a megabyte in thirty-one thousand lines, marks where
colouring stops being worth its memory.

## Blame looks past `.git-blame-ignore-revs` without being configured to

git reads a list of commits to look past only from `blame.ignoreRevsFile`, and almost no clone
sets it, so the list a project keeps for its reformats does nothing for most people who read
its blame. GitHub applies it by default; so does Coral, unless the user's own configuration
names a list, which then wins exactly as it would in a terminal. The header says how many
commits are being looked past and turns it off in one click, so a reformat is never silently
somebody else's line.

A configured list that does not exist is the opposite case: git refuses the whole blame with
"could not open object name list". `--no-ignore-revs-file` clears what the configuration added
before the command line gives back the files that are there, so the blame still answers and the
header says which file was missing.

## Spelling is checked in Rust, not by the webview

Each webview has a checker of its own, and none of them would do. WebKitGTK's is off unless the
application turns it on, and then needs enchant and a Hunspell dictionary installed; WebKit on
macOS and WebView2 on Windows check with the system's dictionaries. All three flag every
identifier and path in a commit message, offer suggestions only in a native menu, and cannot be
asked from a test what they flagged. So `coral-core` checks the message itself, against SCOWL's
en_US and en_GB-ise Hunspell dictionaries built into the binary and matched by spellbook, and
`spellcheck="false"` keeps the webview's own underlines out of the two fields.

Measured on a release build: each dictionary is read in about 5 ms, the first time a message is
checked, and holds 2.3 to 2.8 MB. A two-kilobyte message is checked in 62 µs, so a check runs
whenever typing pauses for a quarter of a second rather than on a word boundary. Suggestions
take 4 to 14 ms and are asked for only when a menu opens. The command-line binary grew by
1.5 MB, the two dictionaries being 1 MB of it.

spellbook seeds its hasher at random per process, and suggestions that scored the same came out
in a different order on every run. The dictionaries are built with a fixed seed: nothing is
inserted into them from user input, so there are no colliding keys to defend against.

The underlines are drawn on a copy of the field's text laid over it, raised above the field
because WebKitGTK puts a focused text field on a compositing layer of its own, which painted
over anything positioned beside it. The summary's character count had been hidden that way
whenever the summary had focus, which is the only time it was meant to show.

A key typed in the terminal is the shell's. xterm turns no Ctrl+Shift with a letter into
anything and lets it on to the window, where Ctrl+Shift+S or U, read as a field's key that
the window's shortcuts still answer, staged or unstaged every file, and a staging built hunk
by hunk was gone. None of the repository's actions answers a key typed there.

A suggestion is put in with `execCommand('insertText')` so that a field that keeps an undo
history keeps it. WebKitGTK keeps none for a text field here, so on Linux Ctrl+Z cannot take a
correction back; it at least no longer undoes the last commit, which it did before.

## Commits are listed by date, and a line runs on while the column has room

Topological order was kept on 2026-11-28 because it holds a branch's commits together. On a
Raspberry Pi kernel tree it put the branches worked on this week pages down: a stable release
merged into one branch brings thousands of commits, and the walk followed that line to its end
before anything else, so rpi-7.4.y was the 1,074th row and rpi-7.3.y the 25,588th. By date
they are the 4th and the 14th, where GitKraken shows them. From 2.0.0 date order is the
default; branch by branch is a setting, and `coral graph --topo-order`.

Both are the one walk in `graph/topo.rs`. The commits ready to emit wait in a heap keyed by
committer time, or by a constant for topological order, which then pops last-in first-out as
the stack it replaced did. git breaks a tie in committer time first-in first-out; Coral breaks
it the other way, so a series rebased or applied in one second stays together and fixtures dated
at one instant keep their order. The kernel's first 4,096 rows are the commits `git log
--date-order` lists first, in its order but for one pair committed in the same second.

Date order changes what the lanes have to do. A branch worked on now and then has thousands of
rows between its commits, and the limits that kept the kernel readable by branch (a line given
up 500 rows after it was last drawn to, a far fork's after eight) cut those lines off in a
quiet column. A line due to be given up now stops only while more than eight are open, the most
overdue first, and never within a hundred rows of its commit. Eight was measured: from six to
sixteen the date-order tops of rpi-linux, the kernel and git.git came out the same, and above
eight the topological order grew wider than 1.9.5 drew it. A first paint lays out a hundred
rows past its last for the same reason: whether a line is held depends on where its commit is,
and without them git.git's first paint differed from the full walk at row 4,068.

Where many branches are open at once, date order is wider, and that is the history: the kernel's
top rows would need 107 lines each, drawn whole, and git.git's 138, against 94 and 91 by branch,
where most of them are a branch's own run. GitKraken draws all of them, about a hundred lanes,
and the graph scrolls sideways. Coral keeps the column to 31 lanes, fitted into a third of the
pane, and gives up the lines furthest from their commits.

## A path typed at the command line is read from the folder it was typed in

`coral` runs git at the top of the work tree, so a path handed on as typed was the top level's:
`coral discard README.md` run in `docs` threw away the top level's edits to its `README.md`,
which nothing brings back, and `take`, `stage`, `blame` and the rest read or wrote the wrong
file the same way. A path in the work tree is taken from the folder the command ran in, or the
one `--repo` names, to a path from the top, `.` and `..` by their names as git takes them out of
a pathspec; one that climbs above the top is refused. A file on disk, a patch or a new working
tree's folder, is read from that folder too, and so is an ssh key, which ssh reads from the
folder it runs in; one starting with `~` is left for ssh to expand. A `--repo` naming the `.git`
folder is the repository holding it, as everywhere else, and a working tree added from one went
inside `.git`; `.git` named where there is none is the folder it was typed in. An empty path is
refused, as git refuses it: as `.`, or as a pathspec of nothing, it matched every file, and an
unset shell variable threw every edit away. An absolute path is found as git finds it, at the
first leading folder that is the top once links are followed, so one through a link to the
repository is inside it. A search runs git in the folder itself, which reads what was typed
there as `git grep` does: the folder's own names literally, where joined in as text a folder
named `[id]` matched `d` and `i` too, and magic from there, where `:!foo` left as typed ran from
the top; `:/` is the top, and no path at all is the folder. A trailing `/` is kept, as git
matches it to a folder alone: dropped, `discard foo/` threw away the file `foo`'s edit. So is
a `..` last, which climbs back out of a name: `foo/x/..` is `foo/`, and a `.` last: `.` typed in
`foo` is `foo/`, where a file `foo` the index still held was written back over the folder that
replaced it, and the new work in it went. `--file` takes `--hunk`:
alone it staged the whole tree. A clone's local source is read from the folder it was typed in
rather than the one cloned into, and so is a repository there whose name reads as `host:path`,
which git takes first: `x:y` went to an ssh host `x`. The clone is named after the source as
typed, so `.` is refused as git refuses it rather than cloned inside itself, and by git's own
rule (dir.c, `git_url_basename`): `x/.git` is `x`, where it was named nothing and cloned into
the folder it was typed in, a run of spaces or control characters is one space, and a bundle
file loses `.bundle` rather than `.git`; a source it names nothing by, `.git` alone or a name
ending in `:`, is refused as git refuses it. Only git's own spaces come off the end, ASCII
without `\v` or `\f` (ctype.c): a no-break space after `.git` is part of the name to git, and a
name of no-break spaces alone, or one given with `--name` as spaces, names a folder as git makes
it, where it was refused or dropped for the source's. The
folder cloned into, and one made by `init`, is read whole from the folder `--repo` names, a
`.git` there being the repository holding it: git runs the clone in that folder, and handed it
relative, cloned a second time further down, and a repository made from `--repo x/.git` went
inside `.git`. The window's form shows the same name before it clones, a bundle file's
aside, which only the engine can tell from the disk. A submodule URL
relative to the remote, `../lib`, is refused outside the top, as git refuses it. The URL is
checked and handed to git as typed: trimmed, `/x/lib ` added the repository at `/x/lib`, and git
refuses ` ../lib` itself, as neither absolute nor relative. A
submodule named with a trailing `/`, as a shell completes it, is that submodule. A conflict is
resolved only on a path with one: by delete, a mistyped name took a file nobody asked about
with its edits, and marked as edited, its working copy was staged over what was staged. Kept
may name a folder, as `git add` does, and a conflicted submodule named with a trailing `/` is
that submodule. `take` with several paths writes none when one is not there, as git does: one
at a time, the first was written over its edit.
`submodule-add` with no path, run in a subfolder, is refused rather than guessed at: git adds
it under that folder by a name it takes from the URL.
