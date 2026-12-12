# fuxx-completes: design

Status: **M0, M1, M1b, M1c and M1d are done** (core, `fuxx-autosuggestions`, `fuxx-completes serve` and the zsh
adapter; the context file, ranking, coexistence, `forget` and `doctor`; project knowledge; the
suggestion list; safety and polish; the user's checks on 2026-11-21 and 2026-11-22); **M2 is
done** (bash, fish and the host channel; the user's call on test build v0.0.13, 2026-11-23); **M3
is done** (fuxx-autosuggestions `0.1.0` released on GitHub, crates.io and Homebrew, 2026-11-23);
M4 onward are design only. This document is the
source of truth for the repo; `docs/roadmap.md` tracks the milestones it defines.

Written 2026-11-09 from a brainstorm with the user, and revised the same day after a builder check
(facts corrected, gaps filled). Every decision below is the user's unless it is marked **AI's
call**. An AI's call is a reasoned default, open to change by the user.

**Changed 2026-11-13 (the user's decision, in fuxx):** fuxx no longer links these crates. fuxx
gained plugins (fuxx's note "76 - Milestones 11y-11z - Plugins", approved 2026-11-13), and
**fuxx installs fuxx-completes as a fuxx plugin** like anyone else's. §2 goal 6, §4, §8, §9 and
§15 are updated for it.

---

## 1. Intent

Two helpers for the plain shell prompt, built on one engine of our own:

- **fuxx-autosuggestions:** grey ghost text after the cursor that completes the current command
  from commands you ran before. → accepts all of it; a word key accepts part of it (§6).
- **fuxx-autocomplete:** a menu while you type: commands, subcommands, flags, arguments, git
  branches, files.

### Why

The good versions of these exist, but none is what the user wants:

- Most are tied to one shell: zsh-autosuggestions, zsh-autocomplete, fish's built-ins.
- Fig worked across shells, but as a closed app. Amazon announced its acquisition in August 2023,
  and the Fig app shut down on 1 September 2024; its line lives on as Amazon Q Developer CLI (§10).
- Multi-shell engines do exist: carapace (completions, in Go) and Microsoft's inshellisense
  (as-you-type, MIT, built on Fig's specs). inshellisense is the closest prior art; §10 says
  honestly how we differ.

The user wants one engine that:

- works the same in zsh, bash and fish, in most terminals (not Warp, whose own input editor
  replaces the shell's: §9);
- does not depend on zsh's completion system ("we dont ever rely on zsh");
- can be embedded by other apps, and by fuxx, the user's GPU terminal for AI agents
  (github.com/fitzfitz/fuxx-cli), which can draw a better menu than a shell can.

## 2. Goals, non-goals, anti-goals

### Goals

1. Ghost-text suggestions from history in zsh first, then bash and fish where the shell allows.
2. An as-you-type menu of commands, subcommands, flags, arguments and live values.
3. One Rust core that holds all the logic. Adapters only draw, forward keys and forward facts.
4. Our own command knowledge, seeded from Fig's MIT-licensed specs.
5. The core is usable from other programs (as a Rust crate, through the local protocol, or as a
   host terminal over the host channel of §5.5).
6. fuxx installs fuxx-completes as a **fuxx plugin** and can switch it on or off (§8; changed
   2026-11-13, was "fuxx uses the core directly").
7. **Project knowledge (added 2026-11-21, the user's decision).** The core knows what kind of
   project a folder is (node, uv, cargo, C++, VB.NET, flutter, android, macOS and more) from our
   own mappings, and the ghost text offers that project's usual commands when this folder's
   history has no match. Speed and size come first. §5.4; full design in
   `docs/superpowers/specs/2026-11-21-project-knowledge-design.md`.

8. **A suggestion list (added 2026-11-22, the user's decision).** After a pause (3 s by default),
   up to 5 suggestions under the command line, on an empty line too; ⌥1–⌥5, or ↑/↓ then Enter or
   Tab, put one into the line (never run it); Esc closes it. Configurable, in fuxx through Settings
   → Plugins. Milestone M1c; full design in
   `docs/superpowers/specs/2026-11-22-suggestion-list-design.md`.

### Non-goals (not planned)

- Suggestions inside AI agents (Claude Code and similar). They have their own. Plain prompt only.
- History sync, a copy of the command history, or a replacement for ⌃R search (that is atuin's
  job). The small context file of §5.7 holds no command text and is not a history database.
- AI or LLM-generated suggestions. Not in the plan.
- Windows, PowerShell, nushell, or other shells beyond zsh, bash and fish.
- Network access of any kind. See §13.
- A general shell framework, prompt theme, or plugin manager.
- Running anything in a project to learn about it (`gradle tasks`, `npm run`, `make -p`): project
  knowledge only lists folders and reads small files (§5.4). User-written or downloaded project
  mappings: only the ones we ship (added 2026-11-21).
- A second helper program in another language for speed: the Rust core is the helper (AI's call,
  2026-11-21).

### Anti-goals (must never happen)

- **Breaking zsh's own Tab completion.** If the user has `compinit` and their own completions,
  those keep working. (Changed 2026-11-13, the user's decision: Tab is taken over **only while a
  suggestion is showing**, to accept it; whenever no ghost text shows, the widget Tab was bound to
  runs exactly as before, fzf's or fzf-tab's included. §6.)
- **Breaking ⌃R** or any history search the user already has (zsh's built-in, fzf, atuin).
- **Breaking prompt themes** such as powerlevel10k (including its instant prompt) or Starship.
- **Slowing down typing.** A keystroke that types must never wait on the core. A slow core means
  a missing suggestion, never a slow prompt. One stated exception: in bash, an explicit key press
  (accept, open the menu) may wait for the core, bounded at 50 ms, and does nothing on timeout
  (§3, §6).
- **Changing the user's history, or writing a copy of it anywhere.** The one file we write is the
  context file of §5.7: per command a key, the folder, the exit code and the time. Never the
  command text.
- **Suggesting a command the shell was told not to keep** (a leading space, `HISTIGNORE`, fish's
  private mode and the like; §5.8).
- **Fighting another plugin** that already does the same job. See §9.

## 3. Constraints

### Latency budget (AI's call)

These are targets for the builder to measure against, not measurements.

| Path | Target |
| --- | --- |
| Core answers a suggestion request | under 10 ms at p95, on a history of 100,000 lines |
| Core answers a menu request without generators | under 30 ms at p95 |
| A generator (e.g. git branches) | runs off the typing path; default timeout 500 ms; cached |
| Keystroke handling in the adapter | never waits for the core at all (async), except the bash explicit keys below |

The 10 ms figure is there so the ghost text keeps up with a fast typist. **Measured in M1**
(`cli/tests/latency.rs`, release build, Apple Silicon, 2026-11-21): on a 100,000-line history
with 50,000 context records over 200 folders, 2,000 suggestion answers took p50 30 µs, p95
39 µs, max 368 µs (after the review fixes, which read the key's 32 bytes per answer); reading
and keying the whole history took 35 ms. Keying runs where a full re-read is applied, on the
serve thread (about 8 ms for 100,000 entries); moving it to the reader is a known follow-up. **M1b, measured
2026-11-22:** in a project folder (200 scripts, 200 make targets, Cargo.toml) on the same history,
the first request in the cold folder took 13 µs (history only, detection on the worker), the
folder was warm about 90 ms later, and warm answers took p50 5 µs, p95 0.26 ms (after the review
fixes, measured truly cold). The release binary grew from 502,800 to 602,496 bytes (+97 KB of the
150 KB budget; `cli/tests/size.rs` keeps it there). **M1c, measured 2026-11-22:** building the list of 5 on
the same 100,000-line history (what the core does when the pause is over; an empty line and 1–6
typed characters) took p50 4 µs, p95 26 µs, max 0.45 ms. **M1d, measured 2026-11-22** (release,
Apple Silicon, every new rule on, after the review fixes): the 100,000-line history with 50,000
records took p50 84 µs, p95 152 µs, max 3.0 ms per suggestion (the secret and danger checks per
candidate); a warm project folder p50 5 µs, p95 0.26 ms; the list of 5 p50 9 µs, p95 38 µs. The worst case for the
repo tier (the 200 folders are real folders of one repo, and every request comes from another
folder, so each merges the other 199 folders' records) took p50 0.81 ms, p95 1.4 ms, max 13.3
ms; the fix after a failure, worked out fresh each time, p50 3.3 ms, p95 5.6 ms, max 7.0 ms. All
within 10 ms at p95. **The release binary grew to 702,224 bytes** (+66,480 over M1c's 635,744:
the repo tier +33 KB, the fix +17 KB, `why` and `--report` +17 KB, the filters under 1 KB), past
`cli/tests/size.rs`'s limit of 656,400 (M1's binary + M1b's 150 KB budget, which M1c already
used part of). The user's call (2026-11-22): one limit for the whole binary, **768 KB**
(786,432 bytes), which `cli/tests/size.rs` now checks. **Raised to 800 KB** (819,200 bytes,
`cli/tests/size.rs` and `scripts/package.sh`) on 2026-12-12, the user's call: 0.1.2's Intel
build was 787,288 bytes, one 4 KB page over (0.1.1's was 783,184; Apple Silicon stayed 718,752). **M2, measured 2026-11-23** (release,
Apple Silicon, `cli/tests/latency.rs`): bash's `sync` requests on a 100,000-entry timestamped
bash history, through the real serve loop and timed from the write to the reply line, p50 18 µs,
p95 36 µs, max 0.72 ms (well inside the 50 ms wait); the zsh-history suggestions p50 45 µs, p95
103 µs; a warm project folder p95 0.26 ms; the list of 5 p95 32 µs; the repo tier p95 0.95 ms;
the fix p95 4.8 ms. All within 10 ms at p95. The release binary is **718,752 bytes** (+16,528
over M1d's 702,224: `report`, the bash history reader, `why --format`, the host codec), under
the 786,432-byte limit. **M3, measured 2026-11-23:** the limit holds **per chip**; the x86_64
binary (cross-built here, `--target x86_64-apple-darwin`) is **783,184 bytes**, 3,248 under it,
the arm64 one 718,752; `scripts/package.sh` refuses a zip whose binary is over. If a request
misses its budget the adapter shows nothing for that keystroke; it does not wait.

**Project knowledge (added 2026-11-21, AI's calls).** The 10 ms target includes project
candidates. Detecting a folder's projects runs on a worker thread with a 50 ms cap; the first
request in a never-seen folder answers from history only while it runs, later ones use the
in-memory cache (64 folders, least recently used dropped). Files over 256 KB are skipped. **As
built (M1b):** an entry is fresh while every listed folder's and read file's (mtime, size) is
unchanged (a few `stat`s per answer); a missing or stale entry is (re)detected on one worker
thread, one detection at a time per shell, and a stale entry is still served meanwhile, so an
edited `package.json` shows up one answer later. A detection cut short by its 50 ms budget is
tried again up to 3 times; one still running after 2 s (a hung disk) is given up so other
folders get theirs (at most 2 given-up ones at a time). Files are opened non-blocking and checked
on the open file, so a FIFO can never block the worker; at most 500 names come out of one file.
Nothing about projects is written to disk (fixes after the M1b review). The
whole feature adds at most **150 KB** to the release binary, measured before and after; mapping
data is compiled in, and minimal hand-written readers are preferred over general parsers.

### bash explicit keys: a separate budget (AI's call)

Plain bash has no per-keystroke hook and no way to draw an answer later (§6), so an async answer
has nowhere to go. For bash only:

| Path | Target |
| --- | --- |
| Explicit key (accept a suggestion, open or filter the menu) | the adapter sends a `sync` request (§5.5) and waits **at most 50 ms**; on timeout it does nothing and the late answer is dropped |
| Core answers a `sync` suggestion request | under 10 ms at p95 (same as above) |
| Core answers a `sync` menu request | under 30 ms at p95; generators are never awaited, only cached generator values are included |
| Keys that only type | never wait; the bash adapter binds no typing keys |
| ble.sh's grey text (M2, the user's decision 2026-11-23) | our source runs inside ble.sh's idle task (never while a key waits), checks for the answer every 5 ms for at most 50 ms, and returns at once when a key arrives (ble.sh then goes on with the key) |

The interactive bash menu blocks the line only while it is open: it is a modal loop the user
opened with a key and closes with Enter or Esc. Each filter keystroke inside it is an explicit
`sync` request with the same 50 ms bound.

### Never block the shell

- Adapters send a request and return to the line editor at once. The answer is drawn when it
  arrives (zsh: a file-descriptor handler, `zle -F`). The bash explicit keys above are the only
  bounded wait.
- Every request carries an id. An answer for an older buffer is dropped.
- If the core process is missing, crashed or hung, the adapter goes quiet for that session. It
  never prints errors at the prompt. A `doctor` command (§7) explains what happened.
- Adapters print nothing during shell startup. (powerlevel10k's instant prompt treats console
  output during initialization as a problem.)

### Async fetch

History loads once per core process, then stays in memory. It is updated by the adapter's "command
ran" reports, and re-read when the history file changes (§5.8). Generators run in background
threads or child processes with a timeout, and their results are cached by (generator, working
directory) for a short time. A menu shows static items first and adds generator items when they
arrive.

### Platforms and versions (AI's call)

- **macOS first.** Linux supported later (after the first release of each library). Windows is
  out (§2).
- **zsh: minimum 5.3,** for `add-zle-hook-widget`. `region_highlight` entries are tagged with
  `memo=` only on zsh 5.9+; on 5.8 and older the adapter removes only its own entries by
  remembering the exact strings it added and deleting entries equal to them (§6). The adapter
  checks the version with `is-at-least` and stays off, silently, below 5.3.
- **bash: plain readline needs 4.0+** (`bind -x` with `READLINE_LINE` and `READLINE_POINT`, and
  fractional `read -t` timeouts). ble.sh itself runs on bash 3.0+, but its auto-complete (the grey
  text we feed, §6) is bash 4.0+ only (checked 2026-11-22, ble.sh manual §7.3), so on macOS's
  system bash 3.2 we stay off on both paths and `doctor` says why.
- **fish: minimum 3.0** (private mode). fish 4.0+ also honours `fish_should_add_to_history` (§5.8).
- The test matrix is in §14.

## 4. Decided (the user's decisions, as decided)

- **One repo, two libraries:** fuxx-autosuggestions and fuxx-autocomplete.
- **Our own core engine in Rust**, shared by both. It does history reading and ranking, command
  knowledge, and generators for live values. "We dont ever rely on zsh."
- **Our own command knowledge.** It does not borrow zsh's completion system. It starts from
  Fig's withfig/autocomplete specs (MIT), converted into our own format, with the original
  license notice kept. From then on the data is ours to maintain.
- **Thin adapters, no smarts:** zsh, bash and fish plugins, other terminal apps, and fuxx.
- **fuxx installs fuxx-completes as a plugin** (changed 2026-11-13; was "fuxx talks to the core
  directly, can draw a nicer menu, and switches each library on or off"). Inside fuxx the zsh
  adapter draws, as in any terminal; fuxx's Settings → Plugins has one On/Off switch for the whole
  plugin. fuxx drawing a nicer menu is later (§8).
- **Users:** people on zsh, bash or fish in most terminals (Ghostty, iTerm, Terminal.app and
  others), apps that embed the core, and fuxx. (Warp was listed here at first; the builder check
  found Warp replaces the shell's line editor, so it is a stay-off case: §9.)
- **Scope:** the plain shell prompt only, not inside AI agents.
- **Order:** autosuggestions first (small, mostly history) to prove the core and the adapters.
  Autocomplete after.
- **Repo policy:** one repo for this family. Libraries with a different job get their own `fuxx-…`
  repo under the same GitHub account. No GitHub org. The umbrella is the `fuxx-` name prefix, the
  GitHub topic `fuxx`, and a "Libraries" list in fuxx's README.
- **Timing:** building starts after fuxx's v0.5.0 release. The fuxx side (switches, loading the
  adapters, the nicer menu) becomes a milestone in fuxx's own roadmap later, not here.
- **Context data lives in a small local file (decided 2026-11-09).** The engine may keep a small
  file on the user's machine under `$XDG_DATA_HOME/fuxx-completes/` (default
  `~/.local/share/fuxx-completes/`). Per command it holds only the folder, the exit code and the
  time. It is never sent anywhere, honours the shell's "don't save this" rules, and is wiped with
  one command. With it, context ranking works across all shells and after restarts. The rule: no
  copy of the command history itself; only this small metadata file, keyed by commands already in
  the shell's own history. Details in §5.7 (the key is an AI's call).
- **Never suggest a `cd` to a folder that isn't there (decided 2026-11-13).** The user's report:
  "fuxx-suggestion give wrong suggestion. doesn't validate it. im on Kerja folder, when I type cd,
  it suggested to go fuxx-cli. fuxx-cli is not on Kerja folder, but its in Kerja/proj/fuxx-cli",
  then "yes" to: never suggest `cd`/`pushd` to a folder that doesn't exist from the current
  folder; the next valid match is shown instead. Folder-aware ranking stays M1, general argument
  checks stay M5. How it works: §5.4.
- **A `cd` down into the current folder ranks first (decided 2026-11-13, after v0.0.4).** The
  user's report: "now cd always suggest to ../.." (in `~/Kerja`, `cd ` suggested `../..`, the
  newest `cd` that works from there), then "yes do that" to: among `cd`/`pushd` matches, one whose
  target goes down into the current folder ranks above one that works from anywhere; within each
  group the order is unchanged, and a lower one is shown only when no "down here" one matches.
  Other commands are unaffected; folder-aware ranking for all commands stays M1. How it works:
  §5.4.
- **Commands run most rank higher, except `cd` and `open` (decided 2026-11-21).** The user asked
  "does fuxx-complete saves most run command (except for cd or open)?"; it didn't, and they said
  "yes I want it". How often a command ran successfully in this folder is a ranking factor in M1;
  `cd`, `pushd` and `open` get no such boost. §5.4.
- **A command stopped with ⌃C is neutral (decided 2026-11-21).** Asked whether `npm run dev` and
  the like, stopped with ⌃C, should count as failed (they ranked last), the user said
  "neutral": exit status 130 (⌃C) and 143 (SIGTERM) count as neither a success nor a failure.
  The record still says the command ran in that folder, and when. §5.4.
- **Project knowledge (decided 2026-11-21).** The user: "what about it learns from the project
  folder? we will have a mapping library on fuxx completes … for node projects, uv projects, cargo
  projects, c++ project, vb projects, flutter project, android project, macos project … always pay
  more attention on performance for size and the fast suggestions is needed." Then, from the
  options offered: **history first** (option (a)), meaning **this folder's history** ("agreed" to
  the recommendation): this folder's history, then the project's commands, then history typed in
  other folders. Built as **mapping data plus a few built-in readers** (approach 1). Milestone
  M1b, after M1. §5.4, and the full design in
  `docs/superpowers/specs/2026-11-21-project-knowledge-design.md`.
- **A suggestion list (decided 2026-11-22).** The user: "can this tools have multiple
  suggestions? … a list of suggestions (max 5) … I want fuxx-completes handles the list … configure
  the plugin inside setting … for 3 seconds … type 1 … arrow down or up … esc"; then picked ⌥1–⌥5
  (so plain digits always type), "go ahead" to Enter putting the pick into the line without
  running it, "yes agreed" to the list on an empty line too (with its own setting), and approved
  the design. The zsh plugin draws the list (approach 1 of the design); fuxx drawing it is later.
  M1c. Details in `docs/superpowers/specs/2026-11-22-suggestion-list-design.md`.
- **The first release (decided 2026-11-23, the M3 plan's six questions; the user: "go with your
  picks").** fuxx-autosuggestions' first real version is **`0.1.0`**: usable, still pre-1.0 (crate
  APIs, the wire format and shell variables may change in a minor bump). **Three crates** go to
  crates.io, published from the user's own crates.io account: `fuxx-completes-core`,
  `fuxx-autosuggestions` and the `fuxx-completes` binary; `fuxx-autocomplete` waits for M8
  (`publish = false`). The Homebrew tap is **`fuxx-dev/homebrew-tap`** (in the `fuxx-dev` GitHub organization, the user's decision 2026-11-23, replacing `fitzfitz/homebrew-fuxx`) (`brew install
  fuxx-dev/tap/fuxx-completes`; Homebrew requires the `homebrew-` name, an exception to the repo
  policy's `fuxx-…` names). The **x86_64 binary is cross-built on the user's Mac** (arm64), its
  test suite run under Rosetta; a look on a real Intel Mac is the user's, if they have one. **All
  three adapters** (zsh, bash, fish) are in the formula and the README's install story. A
  one-line `fuxx-completes init` and a README demo GIF are **not in M3**: a design change to
  brainstorm after M3.
- **License (AI's call):** MIT OR Apache-2.0, the Rust convention.
- **Layout (AI's call):** a Cargo workspace (§12).

## 5. Architecture

```
  zsh plugin     bash plugin     fish plugin     other apps          a host terminal
  (draws only)   (draws only)    (draws only)    (draw their own)    (draws its own UI)
       \              |              /               |                  |
        \             |             /                |      host channel: OSC on the pty
         +---- fuxx-completes binary ----------------+      (buffer, cursor, facts from
               (local protocol, §5.5)                        the shell adapter, §5.5)
                      |                                                 |
        +-------------+-------------------------------------------------+
        |        Rust crates (linked by the binary and by embedders; fuxx installs the
        |        zsh plugin and the binary as a fuxx plugin instead, §8)
        v
  fuxx-autosuggestions        fuxx-autocomplete
        \                        /
         +-- fuxx-completes-core +
             history · context file · ranking · line parsing · specs · generators · protocol types
```

### 5.1 The core (`core/`, crate `fuxx-completes-core`)

Holds every piece of logic that is not drawing:

- **History.** Reads the shell's history file read-only and keeps it in memory, re-reading it when
  it changes (§5.8). Supported formats: zsh (plain and `EXTENDED_HISTORY`,
  `: <start>:<elapsed>;<command>`, with zsh's metafied bytes decoded), bash (plain, and `#<epoch>`
  timestamp lines when `HISTTIMEFORMAT` is set), fish (`~/.local/share/fish/fish_history`).
  **bash as built (M2, AI's call):** `core/src/bash_history.rs` reads the file as bash reads it
  back (readline's `histfile.c`): a file whose first line is `#<digit>…` has timestamps, the
  timestamp lines are dropped and the lines between two timestamps are one entry joined with
  `\n` (a multi-line command saved with `lithist`); otherwise each non-blank line is an entry and
  a `#<digit>` line is still dropped (`#foo` is a command); a `\r` before the `\n` is trimmed.
  With timestamps an entry ends only at the next timestamp, so the newest one is taken as ended
  at the end of each read (bash writes whole entries). The fish format is not read: fish never
  runs `serve` (§6). The
  adapter tells the core which file and format; reading a file format is parsing, not depending on
  a shell. The adapter also reports each command the shell saved, with its working directory and
  exit status, which the history file alone doesn't record.
- **Context file.** The small metadata file of §5.7: folder, exit code and time per command,
  keyed so that no command text is stored.
- **Shell state.** Names the adapter forwards at each prompt (aliases, functions, builtins, `PATH`,
  named dirs), kept in memory only (§5.9).
- **Line parsing.** Splits the typed line to find the current command and the word under the
  cursor: quotes, escapes, `|`, `;`, `&&`, `||`, and the start of `$(` and backticks. When it can't
  tell, it returns no answer rather than a wrong one. The adapter may pass a dialect hint (zsh,
  bash, fish) for the few syntax differences.
- **Command knowledge.** Loads our specs (§5.2).
- **Generators.** Runs live-value lookups (§5.3).
- **Ranking.** Orders history matches and menu items (§5.4).
- **Protocol types.** The messages of §5.5, shared by the binary and by embedders.

The core never calls, embeds or depends on a shell at runtime, and it has no network code.

### 5.2 The spec format

Our own declarative format describing a command:

- name(s) and description;
- subcommands (recursive);
- options: names (`-v`, `--verbose`), description, whether it takes an argument, whether it can
  repeat, which options exclude it;
- arguments: name, optional or required, variadic, and where values come from: a fixed list, a
  template (`files`, `folders`), or a named generator.

One file per command under `specs/`. Whether files are JSON or TOML, and whether they are compiled
into the binary or loaded from disk, is settled in the first autocomplete plan (M4). Specs never
contain code. Fig's `postProcess` and `custom` JavaScript functions don't carry over (§11).

### 5.3 Generators

A generator produces live values: git branches, git remotes, files in a folder, npm scripts from
`package.json`, and similar. Two kinds:

- **Built-in** generators written in Rust in the core, referenced by name (`git.branches`). Expect
  most useful generators to be these, git above all (§11).
- **Declarative** generators in a spec: a program and its arguments to run, plus how to split and
  trim its output.

Rules:

- Run the program directly with an argument list, never through `sh -c` or any shell. A generator
  that needs a pipe, a redirect or `$(…)` is written as a built-in Rust generator instead.
- Only generators from specs we ship (or the user's own spec folder) run. Nothing in the current
  directory or a cloned repo can add one.
- Timeout (default 500 ms, AI's call), then give up quietly.
- Cache per (generator, working directory) for a short time; the TTL is the builder's choice.
- Never on the keystroke path: the menu shows other items first.

### 5.4 Ranking

**Suggestions** start with parity with zsh-autosuggestions' default `history` strategy: the most
recent history entry that starts with the typed text. Then, in later milestones, context: same
working directory and whether it succeeded (from the context file, so across shells and restarts),
and the command that ran just before (from this session's records in memory; the context file has
no session field, §5.7; the adapter names it with `prev`, because `ran` comes one prompt late), and **how many times it ran successfully in this folder** (M1, the user's
decision 2026-11-21; `cd`, `pushd` and `open` get no frequency boost, judged by the first simple
command's word after `builtin`/`command` and `NAME=value`). The order (**AI's call, M1**; deterministic for a given history and context, so it can be
tested): for each distinct match, count its records **in the cwd exactly** (successes and
failures; exit status 130, ⌃C, and 143, SIGTERM, count as neither, the user's decision) and
everywhere. **Tier 1** has a success in the cwd; **tier 3** is "failed only" (no
success in the cwd but a failure there, or no record in the cwd and only failures elsewhere);
**tier 2** is everything else, every match without records included. Tiers in order; within a
tier, a command that followed the previous command in this session comes first; within tier 1,
then more successes in the cwd (a `cd`, `pushd` or `open` counts as 1, so it gets no frequency
boost), then the newest record in the cwd; then the old recency order (session records newest
first, then file entries newest first). The `cd` walk below then runs over this order instead of
plain recency. With no context (no secret, no records, the previous command unknown) the order
is exactly the old one. A command
missing from the history the core holds is never suggested (§5.8), with one stated exception:
project candidates, below.

**Project knowledge (M1b, the user's decisions 2026-11-21).** The core detects the projects around
the cwd: it walks up to the first folder holding `.git`, `$HOME` or `/` (at most 8 levels), and
in each folder matches **one directory listing** against all marker names and patterns; every
project found is kept, nearest first. What a project type means lives in mapping data under
`core/projects/` (inside the core crate since M3, so the published crate builds; TOML compiled
into static tables by `build.rs`): marker files, a short list of fixed
commands, and which built-in reader pulls project-specific ones (`json_keys`, `toml_keys`,
`make_targets`, `just_recipes`, `yaml_keys`, `file_names`), e.g. `package.json` scripts with the
package manager chosen from the lockfile. Nothing in the project is ever run; an extracted name
is used only if it is 1–100 characters of letters, digits and `-_.:/@+`. The order:

1. History matches with a record **in this folder** (the cwd exactly; context file or this
   session's reports) → the best one, ranked as above. Project commands are not consulted.
2. Otherwise **project candidates** starting with the typed text: nearest project first, then the
   mapping's fixed commands in order, then reader results in file order.
3. Otherwise the rest of history as before (matches typed only in other folders).

**The data (AI's calls, M1b).** Each `core/projects/*.toml` file holds `[[project]]` entries: `id`,
`markers` (any of; a name or `*.ext`), `requires` (all of), `requires_any`, an optional
`contains = { file, text }`, `beats`, `commands`, and `[[project.from]]` sources (`reader`,
`files` — the first that exists is read, `path`, `templates` with `{}` for the name). Files are
read in name order, entries in file order; `build.rs` (build-only `toml` and `serde`) turns them
into static tables, and bad data (an unknown reader, an unknown `beats` id, a duplicate id, a
template without `{}`) fails the build. `core/projects/README.md` documents the format.

**The readers (AI's calls, M1b)**, hand-written, no dependencies; each returns only safe names,
first occurrence kept: `json_keys` parses JSON (JSONC comments and trailing commas allowed) and
returns the keys of the object at `a.b`, or with `a[].k` the string value of `k` in each element
of array `a`; `toml_keys` returns the keys of table `[a.b]`, or `k = "…"` in each `[[a]]`;
`make_targets` returns column-0 rule targets (no variables, no `.`-leading, `%` or `$`);
`just_recipes` returns column-0 recipe headers (`@` dropped; `_`-leading, settings, aliases,
variables, imports, modules and attributes skipped); `yaml_keys` returns, block style only, the
keys at the first child indent under a column-0 `key:`; `file_names` returns names matching
`*.ext` without the extension, sorted. Only regular files of at most 256 KB are read (never a FIFO
or device, which could block).

**Detection (AI's calls, M1b).** From the cwd the walk looks at no more than 8 folders, never
scans `$HOME` or `/` (a stray file there must not turn every folder into a project), and stops
after a folder holding `.git`; a folder it can't list ends the walk quietly. A type matches when a
marker is in the listing, every `requires` exists, one `requires_any` exists if any are listed,
and its `contains` text is in that file; a matched type's `beats` drop others matched **in the
same folder**. Candidates per project: its fixed commands, then each reader's names through each
template (name by name, first template first); nearest folder first, duplicates dropped. A type
found further up can take the place of a type it `beats_below` in nearer folders: in a pnpm, yarn
or bun workspace, a package's own `package.json` gets that manager's commands, never npm's (fix
after the M1b review). Every
listed folder and read file is stamped (mtime, size) for the cache.

**As built (M1b, AI's calls).** "This folder's history" is the matches with a context record in
the cwd that are not failed-only there (successes, and ⌃C'd neutral runs); a typo that only failed
here doesn't hide project commands, and a shell with no usable data folder has no step 1. The
three steps are walked as **one** sequence (this folder's history, then project commands longer
than the typed text, then the rest of history), so the `cd` rules below and their one 50 ms budget
hold across them: a `cd` down into the cwd still beats a held `cd ..` from this folder. A project
command equal to the typed text is skipped for a longer one.

So `cargo tree` typed once elsewhere doesn't hide `cargo test` in a new Rust project, while
`git st` there still finds `git status` from elsewhere. Once run, a project command is in this
folder's history and ranks in step 1. The ecosystem list, the data format sketch and the readers'
rules are in `docs/superpowers/specs/2026-11-21-project-knowledge-design.md`.

**A `cd` to a folder that isn't there is passed over (the user's decision, 2026-11-13, §4).** The
core walks the matches in rank order and skips one whose command is `cd` or `pushd` (after leading
`builtin`/`command` words and `NAME=value` assignments, and the options `-q -s -L -P --`) and whose
one argument **certainly** isn't a folder (a symlink to a folder counts) from the request's cwd.
It resolves simple quoting and escapes (`'a b'`, `"a b"`, `a\ b`), `~` and `~/x` with the core's
own `$HOME`, absolute paths, `.` and `..` (taken both lexically, as zsh's `cd` does by default, and
physically, as with `CHASE_DOTS`: either one counts). A relative target not found from the cwd is
looked for in the `cdpath` folders the adapter forwards with each request (§5.5); when the adapter
didn't send them, such a target is kept. Anything it can't check is kept: no argument, `-`, `-N`
and `+N`, `~name`, anything with `$`, backticks, globs, braces, `!` or `=cmd`, an unknown option,
the two-argument form `cd old new`, a redirection. Only the first simple command of an entry is
looked at (`cd x && make` checks `x`); `popd` takes no folder. Only a `stat` that certainly says
no counts as missing: not found, a file where a folder should be, or no permission (`chdir` fails
the same way); any other error (I/O, a stale network handle, a timeout) keeps the candidate. When
`cd` or `pushd` is an alias or a function (zoxide's `--cmd cd`, enhancd, a wrapper) or
`CDABLE_VARS` is on, `cd` can reach folders this check can't see, so the zsh adapter leaves the
`cdpath` field off and relative targets not found from the cwd are kept; absolute and `~/`
targets are still checked (fixes after the independent review, 2026-11-13). The walk stays
within the latency budget (§3): one or two `stat`s per distinct candidate checked (more with
`cdpath`), a repeated candidate is checked once, after 50 rejected candidates it stops with no
suggestion, and once 50 ms have passed the next candidate is returned unchecked (**AI's calls:**
the bounds, the both-ways `..`, keeping relative targets when `cdpath` is unknown). Known limit:
the time budget is checked between `stat`s, so one `stat` that hangs (a disconnected network or
iCloud folder) can't be interrupted yet; if it outlasts the adapter's 2 s watchdog the core is
stopped and that shell has no suggestions. Running the checks on a worker thread with a timeout is
a later fix.

**A `cd` down into the current folder ranks first (the user's decision, 2026-11-13, after v0.0.4,
§4).** Among the `cd`/`pushd` matches that are kept, the core puts those whose target goes **down
into the current folder** above the rest: a relative target that, with `.` dropped and `..` taken
lexically, stays strictly below the cwd and is a folder there (`proj`, `proj/x`, `./proj`, a
symlink to a folder in the cwd). Everything else is in the lower group: `.`, `..`, `../..`,
`proj/../..`, `~` and `~/x`, absolute paths, no argument, `-`, a target found only through
`cdpath` or kept because `cdpath` is unknown, and every form that can't be checked. Within each
group the order is the old one (newest first, session records first). The walk goes through the
matches as before; the first "down here" one is returned at once, the newest lower-group one is
held aside, and it is returned only when the walk runs out of matches, reaches the bound or spends
the budget. Typed text that only lower-group entries match (`cd .`) still gets the newest of them.
Other commands keep their place: the walk ends at the first match that isn't a `cd`/`pushd`,
which is shown unless a newer lower-group `cd` is held (that one was shown before too), so a
"down here" `cd` never jumps over another command (**AI's call**). The bounds are unchanged and
now count every distinct candidate passed over, rejected or held: after 50 the walk returns the
held one (none held: no suggestion, as before); once 50 ms have passed it returns the held one
(none held: the next candidate unchecked, as before) (**AI's calls**).

**The suggestion list (M1c, AI's calls).** Up to N whole lines: for a typed buffer, item 1 is
the line the ghost text completes to, then the same sequence (this folder's history, the
project's commands, the rest) without `cd`s to missing folders or the typed text itself; on an
empty line, what usually follows the previous command, then this folder's history, the project's
commands, then the newest history. Distinct, within the walk's 50 ms budget.

**This repo's history (M1d §4.3, AI's calls).** `core/src/repo.rs`. A folder's **repo key**
is found by walking up at most 8 folders (never looking at `$HOME` or `/`, as project
detection; a dotfiles `.git` at home must not join every folder) to the first `.git`: a folder
is the key; a file `gitdir: X` names X (relative to that folder), or, when X sits under
`<common>/worktrees/` and `X/commondir` exists, the common folder, so every worktree of a repo
shares one key; keys are canonical paths. A folder that no longer exists (a removed worktree),
an unreadable or garbage `.git` file has no key. Keys are remembered for 256 folders (least
recently used dropped) and trusted for 60 s; whether a recorded folder belongs to the cwd's repo
is remembered per repo for 60 s too, however many folders it has (fix after the M1d review: a
monorepo with more than 256 recorded folders looked each up again). The repo's folders are the context index's folders
under one of its roots (the main worktree, the parent of a `.git` key, and each
`<key>/worktrees/*/gitdir`'s parent) whose own key is the same (so a nested repo stays out); the
session merges their tallies (successes, failures, newest) and keeps them while the cwd and the
record count stay the same. The order is now: this folder's history → **this repo's history**
(commands with a success in the repo's other folders and no record in the cwd, ranked like tier
1: follows, successes there with no boost for `cd`/`pushd`/`open`, the newest there, recency) →
project commands → the rest; the empty-line list puts the repo after this folder's history too.
A line that only failed in the cwd stays failed-only even if it succeeded elsewhere in the repo
(this folder wins). Known limit: a folder reached through a symlink compares by its path as
recorded, so it can miss its repo's records.

**Lines never offered as they are (M1d, the user's pick 2026-11-22; spec
`docs/superpowers/specs/2026-11-22-safety-and-polish-design.md`).** `core/src/safety.rs`.
*Secrets:* a line that looks like it holds a secret is never ghost text, a list item or a fix;
it is dropped, not masked, and always on (**AI's call**). It looks like one when it holds a
known token at a word start (`ghp_`/`gho_`/`ghu_`/`ghs_`/`ghr_` + 30, `github_pat_` + 20,
`glpat-` + 20, `sk-` + 20, `xox[abps]-` + 10, `AKIA`/`ASIA` + exactly 16 capitals or digits,
`AIza` + 35, `npm_` + 36) or `-----BEGIN`; an `Authorization:` value (after an optional scheme
word) or a `Bearer ` value of 16+ characters that isn't a `$` variable; a URL password that
isn't a `$` variable; a `NAME=value`, `--name=value` or `--name value` whose name (upper-cased,
`-` as `_`, split at `_`) holds `TOKEN`, `SECRET`, `PASSWORD`, `PASSWD` or `APIKEY` as a whole
segment, or `API KEY`, `PRIVATE KEY` or `ACCESS KEY` as two (so `HF_TOKEN` and `--api-key` count
but `--max-tokens` and `TOKENIZERS_PARALLELISM` don't), doesn't start with `NO` (`--no-password`),
doesn't end in `FILE`, `PATH`, `DIR`, `STDIN`, `ID`, `NAME`, `LIMIT` or `TYPE` (`--password-stdin`,
`--secret-id`, `--token-limit`), and has a literal value (`=$VAR`, `=$(…)` and a backtick are
fine); a `name=value` inside such a value counts too (`--from-literal=password=x`) (fixes after
the M1d review); or one run of 32+ characters from `[A-Za-z0-9+/=_-]` that is
not all hex digits (git SHAs, `sha256:` digests, UUIDs are everyday arguments), holds a letter
and a digit, has at most one `-`, `_` or `/` per 16 characters (so snake_case test names,
branch names and paths stay) and has at least 3.5 bits of entropy per character (**AI's calls**:
the tails, the exemptions, the separator rule). Hidden lines leave the candidate sequence before
the walk, so they never count toward its 50-candidate bound and its budget never returns one
unchecked; after 1,000 hidden lines in one answer the sequence ends (`MAX_HIDDEN`, fix after the
M1d review: 20,000 of them once took 15 ms).

*Dangerous commands (M1d §4.2):* a line whose first simple command (after `NAME=value`,
`sudo`/`doas` and their options, `builtin`/`command`) is on the list is guarded: `rm` with
`-r`/`-R`/`-f` (any cluster) or `--recursive`/`--force`; `git push` with `-f`/`--force`/
`--force-with-lease`; `git reset --hard`; `git clean` with `-f`; `git checkout .` (with or
without `--`, fix after the M1d review);
`git restore .`; `kubectl delete`; `terraform apply`/`destroy`; `helm uninstall`;
`docker system prune`; `docker volume rm`; `dd`; `mkfs*`; `chmod -R`; `chown -R`; `shutdown`;
`reboot` (a const table in `safety.rs`, **AI's call** on the entries). Flags after a `--` are
arguments (`rm -- -rf` is a file), and subcommand words may follow options (`git -C dir push
-f`). Such a line never gets the tier-1 lift, a frequency boost, the follows lift or the
"this folder's history" step, and is never deferred as failed-only: it ranks by recency with
the rest. It is shown (ghost text or list) only once the typed text reaches its dangerous part:
the whole subcommand (`kubectl delete`), a flag's first character (`rm -`, `git push -`), `git
reset --h`, `git checkout .`, `git restore .`, or the command word itself (`reboot`) (**AI's
call**: typing `g` never puts `git push --force` one key away). So it never shows on an empty
line, in the empty-line list or as a fix. Like secrets, guarded lines leave the candidates
before the walk.

**A fix after a failed command (M1d §4.4, the user's choice A; AI's calls as marked).**
`fuxx-autosuggestions/src/fix.rs`. On the **empty line right after a command failed** (its
status non-zero and not 130 or 143), the empty-line `suggest` is answered with a fix (the whole
line), and it is item 1 of the empty-line list when that list is on. It holds for the whole
prompt (until the next `prev`): typing replaces it as usual, emptying the line brings it back.
First found wins: (1) **package manager:** the failed command starts with `npm`/`yarn`/`pnpm`/
`bun` or `npx`/`pnpx`/`bunx` and this folder's manager (the first manager a project command
starts with) is another → the same arguments with it; `i`/`install`/`add` with packages become
`add` (yarn, pnpm, bun) or `install` (npm), `i` alone `install`, and runners become `npx`,
`pnpm dlx`, `yarn dlx` or `bunx` (any failure); (2) **a typo in the command word**, only after
status **127** (command not found; **AI's call**: `sh -c 'exit 1'` is no typo of `ls`): the
failed word is not a known one and is within an optimal-string-alignment distance of 1–2 (and
below its own length) of a known one: the project's commands', this folder's, this repo's, then
any successful line's first word → the same arguments with it; (3) **the closest successful
line** of this folder or this repo within distance 2 of the whole failed line. Rules 2 and 3
fire only when the failed line never succeeded anywhere and isn't a project command (a real
failure gets no "fix"), and only with a context index. Never a dangerous or secret-looking line,
never the failed line itself, and nothing runs. Worked out once per prompt, folder and project
count; the "any successful line" scan stops after the walk's 50 ms budget.

**Menu items** are ordered by kind (subcommands, then options, then argument values; open to
change), then by prefix match quality, then by how often the user picked them (counted in memory
only; persisting them would need the user to widen §5.7 first).

### 5.5 The adapter protocol (AI's call, settled in the M0 plan)

The shell plugins can't link a Rust crate, so they talk to a small binary, `fuxx-completes`.

- One long-lived `fuxx-completes serve` child process per shell session, started by the adapter on
  the first prompt. It loads history once and keeps it warm. Starting a process on every keystroke
  would reload history each time and can't meet the budget.
- **Wire format 1 (AI's call, settled in the M0 plan).** One message per line, field-separated so
  shell code never parses JSON. `US` = byte `0x1F` separates fields, `LF` ends the message. Inside a
  field a newline is written as `RS` = `0x1E`; a field never otherwise contains `US` or `RS` (the
  adapter doesn't send such a buffer; the core answers "no suggestion" rather than send such text).

  | Direction | Message | Fields after the kind |
  | --- | --- | --- |
  | adapter → core | `hello` | protocol (`1`), shell (`zsh`), shell version, history format (`zsh`), history path (absolute, may be empty), libraries (comma list: `autosuggestions`) |
  | adapter → core | `suggest` | id (u64), mode (`async`/`sync`), cursor (code points), cwd, buffer, then optionally cdpath (the shell's `cdpath` folders, one per line, so `RS` on the wire; empty = none) |
  | adapter → core | `ran` | cwd (where it started), exit status (i32), time (Unix seconds), command |
  | adapter → core | `prev` | the command just run, as the adapter will report it (after its filters; empty = unknown), then optionally its exit status (M1d; sent with every known command). No reply. Added in M1 without a version bump: an older core ignores the unknown kind; an M1c core drops the three-field form as malformed (no fix, no follows) |
  | adapter → core | `listcfg` | list size (0 = no list, at most 5), the pause in ms, empty line (`0`/`1`). No reply. M1c; an older core ignores it |
  | adapter → core | `idlecfg` | seconds with no line before the core goes idle (0 = never; never sent = never). No reply. The idle-sleep chore, 2026-12-12; an older core ignores it |
  | adapter → core | `bye` | none |
  | core → adapter | `ready` | protocol (`1`) |
  | core → adapter | `suggestion` | id, text after the buffer (empty = none) |
  | core → adapter | `list` | id, then one field per item (whole command lines). Pushed, not asked for: after the pause that follows the newest `suggest` (M1c) |
  | core → adapter | `idle` | none. Pushed: the `idlecfg` time passed with no line, and the core exits right after |

  **The list (M1c, AI's calls).** With a `listcfg` of size N > 0, each `suggest` (an empty buffer
  too, when the empty-line setting is on; it is answered "no suggestion") arms one pending list,
  replacing any earlier one; `ran`, `bye` and a size of 0 disarm it. The serve loop reads lines on
  a thread and waits on them with the pending list's deadline, so when the pause is over with no
  newer request it pushes `list` for that request's id (only with at least one item). The pause
  is timed by the core, so nothing in the shell waits or keeps a timer.

  The `cdpath` field was added on 2026-11-13 (§5.4) without a version bump: a `suggest` with six
  fields still decodes, and its `cdpath` is unknown (relative `cd` targets not found from the cwd
  are then kept). The zsh adapter sends it with every request, so a `cdpath` changed at the
  prompt counts at once; it leaves the field off when a folder holds a control character, or when
  `cd`/`pushd` is an alias or function or `CDABLE_VARS` is on (§5.4) (**AI's call**). Unknown kinds are ignored. A `suggest` whose id parses but whose other fields don't still gets an
  empty `suggestion` for that id, so the adapter's one-in-flight slot always clears. A JSON encoding
  of the same messages is added when an embedder in another language needs one (deferred).
- **Idle sleep (the user's request, 2026-12-12; design
  `superpowers/specs/2026-12-12-idle-sleep-design.md`).** A shell nobody types in shouldn't keep
  a process (the user saw one per shell in Activity Monitor, most of them shells running an AI
  agent for hours). After `hello` both adapters send `idlecfg 600`; the serve loop keeps that
  deadline beside the list's, any line read (decodable or not) restarts it, and when it passes the
  core writes `idle` and exits. A core that never gets `idlecfg` never sleeps, so an older adapter
  with a newer core keeps the old behaviour. The adapter takes `idle` as sleep, not a crash: it
  stops its side without signalling (the core is gone), sets the state `asleep`, and starts a new
  core through its usual start at the next prompt or key; an EOF without `idle` is still a crash
  (`off`, `exited`). A core can go idle while a command runs, when ZLE isn't watching its pipe
  (bash only ever reads at a prompt or key), so at each prompt both adapters first read the lines
  already waiting, and wake a sleeping core, before the command's `ran` and `prev` go out.
  **zsh:** the key that wakes it sends its request straight after `hello` (an answer may be empty
  while history loads, about 55 ms measured; the next key shows the ghost text); the ghost text and
  the list on screen stay when the core goes (they are still right, and taking one needs no core),
  and the keys are set up once per shell, not again for the new core (final review). **bash:** the explicit key that finds an `idle` starts a new
  core and does nothing (no `sync` wait on a core still starting); the keys are bound once, not
  again for the new core. fish and host mode keep no core and are unchanged. A fresh core answers
  `ready` in 2–5 ms (measured 2026-12-12).
- **Request modes (AI's call).** Every request has a `mode`: `async` (the default; the adapter
  doesn't wait, the answer is drawn when it arrives) or `sync` (the bash explicit keys of §3; the
  adapter waits at most 50 ms). A `sync` request is answered ahead of queued `async` work and never
  waits for a generator. A late `sync` answer is dropped by id like any stale answer; the bash
  adapter reads and discards replies until it sees its own id or times out.
- Messages, roughly:
  - `hello` (shell, version, history file and format, which libraries are on) → `ready`
  - `suggest` (buffer, cursor, cwd, mode) → `suggestion` (text to show after the buffer, or none)
  - `complete` (buffer, cursor, cwd, mode) → `items` (label, insert text, kind, description),
    possibly followed by more `items` when generators finish (`async` only)
  - `ran` (command, cwd, exit status, time) → no reply. Sent only for commands the shell saved
    (§5.8).
  - `state` (aliases with expansions, function names, builtins, `PATH`, named dirs) → no reply
    (§5.9)
  - `bye`
- **Short-lived commands** besides `serve`:
  - `fuxx-completes report` (command, cwd, exit status, time, history file): appends one record to
    the context file and exits. Used by fish, which can't keep a `serve` process (§6). It loads no
    history: the key needs only the command text and the secret (§5.7). **As built (M2, AI's
    calls):** `fuxx-completes report --cwd DIR --status N [--time SECS] --histfile FILE [--]
    COMMAND` (the remaining words joined by spaces; no `--time` = now); it makes the secret if
    there is none, appends one record to `context/<own_file_id>` under the shared lock, retrying a
    busy lock for at most 100 ms and then dropping the record, and then trims the file if it is
    past the cap (`store::trim_to_cap`). It never prints; it exits 0 (also with no data folder),
    2 on a usage error.
  - `fuxx-completes complete …`: one menu answer for fish's `complete -a` (§6).
  - `fuxx-completes forget`: wipes the context file (§5.7).
  - `fuxx-completes doctor` (§7).
- Transport detail for zsh: zsh allows only one `coproc` at a time and other plugins may use it,
  so the adapter opens its own pair of **named pipes in a private temp folder** (**AI's call,
  M0**). The shell opens both pipes read-write first so no open blocks, starts the core on them
  (without the spare descriptors), opens its own write end of `req` and read end of `resp`
  (close-on-exec through `sysopen -o cloexec` on zsh 5.4+, so programs the user runs never
  inherit them; on 5.3.x the flag is silently lost, so there they do inherit them: a core can then
  linger, for example after `exec zsh` or behind a daemon started from the shell, until whatever
  inherited the pipe exits), and unlinks the pipes when the core's `ready` arrives, because earlier
  races the core's own open by path (**AI's call, M0**). The spare read-write descriptor on `resp`
  also stays open until `ready` arrives (closing it earlier lets the shell see EOF if the core
  hasn't opened its end yet), and the core is started from `/` and not niced, so it never keeps
  the shell's folder busy (`hello` and `suggest` carry the cwd) (**AI's call, M0, final review**).
  A dead core gives EOF on the read end, and a write never raises `EPIPE` because the shell keeps
  a reader on `req`. **A write never blocks the shell** (hard rule 6; **AI's call, M0, final
  review**): `ran` reports aren't paced and a finished line forgets its in-flight request, so a
  core that answers `ready` and then stops reading would fill the pipe (a FIFO holds about 8 KiB
  on macOS) and freeze the shell. The shell's write end is opened non-blocking (`sysopen -o
  nonblock`, zsh 5.9+; 5.3.1 and 5.8.1 reject the option, and plain `exec` has no way to ask for
  it). Below 5.9 the adapter counts the bytes the core may not have read yet (an answer to a
  `suggest` shows it has read everything up to that request) and refuses a write that could fill
  the pipe, which is the same failure. Any failed write, `ran` and `hello` included, stops the
  core and the adapter ends `off`. **One request is in flight at a time**;
  a core that hasn't answered in 2 s is hung and is stopped, and so is one that answers `ready`
  with another protocol or when the shell exits. A core that is already gone (EOF) is never
  signalled, because its pid may belong to another process by now (**AI's call, M0**). A buffer over
  **1000 characters**, or one holding `0x1F` or `0x1E`, sends no request (**AI's call, M0**). The
  core answers "no suggestion" when the text after the buffer is over 1000 characters, the same
  cap: a 200 KB entry blocked ZLE for about 200 ms while it was drawn (**AI's call, M0, final
  review**). The
  adapter finds the binary through `FUXX_COMPLETES_BIN`, then `PATH` (**AI's call, M0**).
  bash has the same single-coproc concern; named pipes opened with `exec` are the likely choice there, settled in M2.
  **bash as built (M2, AI's calls):** the same named pipes in a private `mkdir -m 700` folder,
  opened read-write first (`exec {fd}<>` from bash 4.1; on 4.0 the first free descriptor from 10
  up, found by duplicating it); the core starts from `/` in a subshell that becomes it, inside
  `{ … & } 2>/dev/null` and then `disown`ed, so bash prints no `[1] pid` or `Done` line. bash
  has no file-descriptor handler: lines from the core are read only when the shell asks (at each
  prompt, without waiting, and at an explicit key), so `ready` is read, and the pipes unlinked, at
  the next prompt or key; a core that never says `ready` leaves its empty folder in `$TMPDIR`.
  bash can't open a descriptor non-blocking, so writes are counted as in zsh below 5.9 and refused
  past 6 KiB unread. Reports get no answer, so when more than 2 KiB is unread the prompt sends a
  ping (an empty `suggest`, answered and dropped at a later drain) to learn the core has read
  them; a core that answers nothing is stopped (`write-failed`). bash can't set close-on-exec, so
  programs the user starts inherit the pipes (as zsh 5.3.x, §16). No command substitution runs
  on the prompt's path: in bash 4.0 one in `PROMPT_COMMAND` keeps the first prompt from being
  drawn (checked 2026-11-23), so `history 1` and `date` are read through process substitution and
  the binary is found with `hash`.
- A shared per-user daemon on a Unix socket would save memory across many shells but adds
  lifecycle work (start, stop, stale sockets), and bash can't open a socket without an extra
  tool. Deferred until per-session processes prove too heavy.

The binary lives in `cli/` (package and binary `fuxx-completes`), depending on the core and the
libraries (**AI's call, settled in the M0 plan**).

Embedders: other Rust programs link the crates directly; programs in other languages run the
binary and speak wire format 1 (JSON deferred). fuxx runs the zsh adapter as a plugin (§8).

#### The host channel: OSC on the pty (AI's call)

A terminal app that wants to draw the ghost text or menu itself (fuxx, or any other host) still
needs the buffer and cursor, which only the shell has. The shell adapter forwards them over the
pty the shell already writes to.

- **Opt-in by the host.** The adapter uses this channel only when the host advertises it with
  `FUXX_COMPLETES_HOST=1` in the shell's environment. Without it, nothing is ever sent, so plain
  terminals never see these sequences. Inside tmux or screen (`TMUX` or `STY` set) the adapter
  doesn't use it, because a multiplexer swallows or misroutes unknown OSC sequences.
- **The sequence.** `ESC ] 7701 ; fuxx-completes ; 1 ; <message> ; <fields…> BEL`. **OSC 7701**
  was picked because it isn't in the published lists we know of (xterm's control sequences, and
  the iTerm2 1337, VS Code 633, FinalTerm 133, kitty and rxvt 777 families). It is namespaced by
  the mandatory first field `fuxx-completes` and a protocol version (`1`): a host ignores any OSC
  7701 whose first field isn't `fuxx-completes`, so a clash with another program that picks the
  same number is harmless. The builder re-checks the number against current terminal docs in M2.
- **Messages.** The same ones the adapter would send to `serve` (`hello`, `ran`, `state`), plus
  `buffer` (id, cursor as a code-point offset, cwd, the buffer) and `clear` (the line was run or
  abandoned). Free-text fields are base64, so a buffer holding `BEL`, `ESC` or `;` can't break the
  sequence. In host mode the adapter starts no `serve` process and draws nothing; the host feeds
  these messages to its own linked core and draws.
- **Accept.** When the user accepts in the host's UI, the host writes a key sequence to the pty
  as if typed: `ESC [ 7701 ~` (a CSI no keyboard sends), followed by base64 of (id, new buffer,
  new cursor) and a `BEL`. The adapter binds `ESC [ 7701 ~` to an "accept from host" widget
  (zsh) or `bind -x` function (bash) that reads the rest, bounded at 50 ms, and applies it only if
  the id matches the buffer it last forwarded. So the shell sets the line itself: the host never
  draws over the shell's own text. The exact read path inside ZLE and readline is verified in M2.
- **fish** can't forward the buffer as you type (no buffer-change hook, §6). In host mode it
  still reports commands, through `fuxx-completes report`, which the host's core sees in the
  shared context file.
- **The number re-checked (M2, 2026-11-23): no clash.** "7701" appears in none of: xterm's
  ctlseqs (and `misc.c`), iTerm2's escape-code docs, WezTerm's docs and parser, kitty's protocol
  extensions and parser, foot's README and parser, Ghostty's `osc.zig`, VS Code's shell
  integration (633), Windows Terminal's parser, hterm's ControlSequences, Konsole's
  `Vt102Emulation.cpp`, rxvt-unicode's docs and `command.C`, tmux's `input.c`. The near neighbour
  is mintty, which uses OSC 7704, 7721, 7750, 7770–7777 and 77119 and several 77xx DEC modes, but
  not 7701 in OSC or CSI. tmux drops an unknown OSC and an unknown `CSI … ~` (only its DCS
  passthrough with `allow-passthrough` gets through), which is why tmux and screen mean normal
  mode. `CSI 7701 ~` is shaped like a function key (`CSI 15 ~` is F5); no terminal sends it.
- **As built (M2 Task 6, AI's calls).** The codec is `core/src/host.rs` (`HostMessage`,
  `encode_osc`, `decode_osc`, `scan`, `encode_accept`, `decode_accept`, `base64_encode`,
  `base64_decode`): `ESC ] 7701 ; fuxx-completes ; 1 ; <message> ; <fields…> BEL`, numbers in
  digits (a `-` when negative), every other field base64 (RFC 4648, padded; empty stays empty);
  `hello` (shell, version, history format, history path, libraries as a comma list), `buffer` (id,
  cursor in code points, cwd, buffer), `clear`, `ran` (cwd, status, time, command), `prev`
  (command, status; empty = unknown). `scan` takes `BEL` or `ESC \` as the end and skips other
  OSCs and a cut-off one. The accept is `ESC [ 7701 ~`, base64 of `<id> US <buffer> US <cursor>`,
  `BEL`. Both adapters encode and decode base64 in pure shell (no fork per key), write only to
  the terminal (`$TTY` in zsh, `/dev/tty` in bash) and never send a buffer over 1000 characters
  or holding `0x1F`/`0x1E`. **zsh:** `hello`, `ran`, `prev` queue at `precmd` and go at
  `zle-line-init`; `buffer` goes from the wrapped widgets whenever the line or cursor changed;
  `clear` at line-finish; no core is started and nothing is drawn. **bash:** `hello` is queued at
  the first prompt (so nothing comes before it) and goes at the next prompt or explicit key; each
  later prompt sends `clear`, then `ran` and `prev` for a saved command; → and End at the end of
  the line send `buffer` and insert nothing (the host draws and accepts); under ble.sh no keys
  are bound. **The accept read path, verified on zsh 5.3.1, 5.8.1, 5.9 and bash 4.0 and 5.3**
  (tests `accept_from_host_sets_the_line`, `stale_or_broken_accept_does_nothing`): zsh's widget
  reads the rest with `read -k 1` inside ZLE, bash's `bind -x` function with `read -s -t 0.05 -d
  BEL` (on bash before 4.3 the 7-byte CSI is a readline macro for `\C-x\C-z`); both apply only an
  id that matches the last `buffer` sent. bash's read waits at most 50 ms for the BEL; zsh reads
  a character at a time as long as each comes within 50 ms (at most 1 s and 16 KiB; fixed after
  the M2 review, when a single 50 ms for the whole payload typed the tail of a 4 KB accept).
  Under ble.sh, host mode binds no keys and our ble.sh source steps aside (no core to ask). A late, stale or broken
  accept is read and dropped, so nothing stray is typed. Found while testing: bash's `read`
  changes the terminal's settings with `TCSADRAIN`, so it waits until the terminal has read the
  shell's output; a real terminal does, and the tests' fake host now keeps reading while it
  waits. The doctor fact is `host=on`, `off` or `off:tmux`; `off:no-accept` was not needed.

### 5.6 The adapters

Adapters are small shell scripts in `adapters/<shell>/`, one plugin file per library so each can be
turned on alone (for example `fuxx-autosuggestions.plugin.zsh` and `fuxx-autocomplete.plugin.zsh`).
They:

- start the core process and send it requests;
- draw the answer with the shell's line editor;
- bind the accept keys, never rebinding a key the user (or another plugin) already bound (§6);
- report each command the shell saved, after the shell's own filtering (§5.8);
- send shell state at each prompt (§5.9);
- **forward the buffer and cursor to a host terminal** over the host channel of §5.5, when the
  host advertises `FUXX_COMPLETES_HOST=1`, and bind the "accept from host" key;
- detect conflicting plugins and terminals that replace the line editor, and stay off (§9).

In M0 the zsh adapter is one self-contained file, `adapters/zsh/fuxx-autosuggestions.plugin.zsh`,
that finds everything through `PATH` or variables, never through its own location. It wraps the line editor's
widgets again at every prompt, not only the first (§6; **AI's call, M0, amended in the final review**).

They hold no ranking, parsing or command knowledge. Forwarding facts the shell already has (the
buffer, saved commands, alias expansions, `PATH`) is not relying on the shell: the core still
never calls one.

**How zsh plugin managers load it (AI's calls, M3).** No file at the repo root: each manager is
pointed at `adapters/zsh/` (a root file would be picked wrongly by zap and zinit once
`fuxx-autocomplete.plugin.zsh` exists, M8). oh-my-zsh: the folder linked as
`$ZSH_CUSTOM/plugins/fuxx-autosuggestions` and named in `plugins`; zinit: `ice
pick"adapters/zsh/fuxx-autosuggestions.plugin.zsh"` then `light fuxx-dev/fuxx-completes`;
antidote: `fuxx-dev/fuxx-completes path:adapters/zsh`; zap: `plug` with the file's path in a
clone; or plain `source`. Managers fetch only the shell file; the binary comes from Homebrew,
`cargo install fuxx-completes`, fuxx or `FUXX_COMPLETES_BIN`. The adapter finds itself with
`${${(%):-%x}:A}`, so a symlinked folder (oh-my-zsh), a source from inside a function (zinit,
antidote) and a path with spaces all resolve to one real path, and `source ~/.zshrc` keeps the
one core (`loads_through_plugin_manager_shapes`; a copy from Homebrew plus fuxx's:
`brew_copy_and_fuxx_copy_one_runs`). Checked by hand on 2026-11-23 with each manager's current
code (oh-my-zsh 87aa1a9, zinit d7b10fc, antidote e661279, zap 37adb24) and the README's lines in a
temporary `HOME`: `doctor` said `state on` for all five.

### 5.7 The context file (the user's decision; the key is an AI's call)

The user decided on 2026-11-09 that context data lives in a small local file. This section is how.

- **Where.** `$XDG_DATA_HOME/fuxx-completes/`, default `~/.local/share/fuxx-completes/`, on macOS
  too. The folder is mode `0700`, the files `0600`. **The rule (AI's call, M1):**
  `$FUXX_PLUGIN_DATA` itself when set (§8), else `$XDG_DATA_HOME/fuxx-completes`, else
  `$HOME/.local/share/fuxx-completes`; a value that is empty or not absolute counts as unset.
- **What a record holds.** A key, the folder the command ran in, its exit code, and the time (Unix
  seconds). Nothing else: no command text, no arguments, no environment, no session id.
- **The key (AI's call).** A keyed hash of the exact command text as the shell saved it (zsh's
  metafied bytes decoded, multi-line commands joined with `\n`): HMAC-SHA-256 or BLAKE3's keyed
  mode (the crate is checked through Context7 in M1), truncated to 128 bits. The secret is 32
  random bytes in a `key` file beside the records, created on first write. **Settled in M1:**
  BLAKE3's keyed mode (`blake3` 1.8.7, the `pure` feature: no C or assembly), the first 16 bytes
  as a big-endian number; the 32 bytes come from `/dev/urandom` and are written to a temporary
  file that is hard-linked into place, so two cores racing to create the key either win or read
  a complete file. To use a record, the
  core hashes the commands it read from the shell's own history file and looks the keys up; a
  record whose command isn't in history can't be turned back into text and is never shown. Why
  keyed: a plain hash of short commands (`ls`, `git status`) could be reversed with a public
  table. Honest limit: someone who can read both files can still test guesses. The hash keeps the
  text out of the file; the file permissions protect the rest. The folder names are stored as
  they are, because ranking needs them.
- **The record line (AI's call, M1).** `1 <32 hex key> <status> <time> <folder>` and a LF. In the
  folder, bytes `0x00`–`0x1F`, `0x7F` and `%` are written `%XX`, so a line never holds a raw LF
  and a torn write damages only its own line; a line that doesn't decode (a torn tail, junk, a
  later version) is skipped.
- **One file per history file.** Records go to `context/<id>` where `<id>` is the keyed hash of
  the history file's path (32 hex digits). A core with no history file writes no records: they
  could never be matched after a restart (AI's call, M1). A core only ever rewrites the file for its own history. It reads all
  of them, so a command run in bash ranks in zsh too, when the same text is in zsh's history.
- **Honours "don't save this".** Only commands the shell itself saved are reported (§5.8), so a
  command with a leading space, matched by `HISTIGNORE` or run in fish's private mode never
  produces a record.
- **Pruning.** When a core starts, and when a file passes its size cap, it compacts that file:
  records whose key matches no command in the current history file are deleted (so `history -d`,
  once the shell has written the file, leaves no trace), and the oldest records go first past the
  cap. The cap (a few MB) and the record encoding are the builder's choice. A command a shell has
  saved only in memory and not yet written may lose its records to a compaction by another
  session; that costs ranking, never privacy. **fish (the user's decision, 2026-11-23, U2 = F1):**
  `fuxx-completes report` loads no history, so it can't prune by history; it keeps only the 4 MiB
  cap. A fish command deleted from fish's history keeps its records (key, folder, status, time;
  no text, and they can't be turned back into text without the history) until the cap drops
  them. **As built (M2):** `store::trim_to_cap` keeps every key and drops only the oldest
  records past 4 MiB, down to 3 MiB, under the exclusive lock (`try_lock`; busy = skipped). **Settled in M1 (AI's calls):** the cap is 4 MiB a
  file; a compaction that has to trim goes down to 3 MiB, so the next one isn't one append away;
  a compaction that would remove nothing leaves the file alone. It runs on a worker thread, and
  only after a complete read of the history file: a missing or unreadable history would
  otherwise make it delete every record (fix after the M1 review).
- **Concurrent writers.** Records are appended with `O_APPEND`, one small write each; compaction
  writes a new file under an advisory lock and renames it into place. **Settled in M1 (AI's
  calls):** a `context/<id>.lock` beside each file; an append takes it shared, a compaction
  exclusive, both with `try_lock`, so **nobody waits**: a busy compaction is skipped, and a
  record that can't be written yet stays pending in memory (at most 1,000; it already counts for
  ranking) and is written at the next request. An append can never land in a file being replaced.
- **Reading (AI's calls, M1).** Every file in `context/` is read when a core starts (none
  without a secret: records only mean something under the key that made them), then checked
  before each answer: what a file gained, and a new file, are read at once; a file replaced,
  shrunk or removed starts a full re-read on a worker thread, and the old tallies serve until it
  is swapped in. A secret another core made is picked up the same way.
- **Wiped with one command.** `fuxx-completes forget` deletes the context files and the secret.
  Every running core sees the files are gone (it checks before using them) and drops its
  in-memory context too. **How (AI's call, M1):** before each answer, and before writing a record,
  a core reads the `key` file's 32 bytes (the inode isn't enough: a new key may get the old one's
  inode number, as on ext4); gone or different, it drops its secret, tallies, pending records
  and the keys of its history, and the next record it writes makes a new secret. A command that
  finished before the core noticed the `forget` is not recorded (the adapter reports one prompt
  late). `forget` deletes the `key` first, then `context/`, so no core can append under the old
  key while the folder goes (fixes after the M1 review).
- **Never sent anywhere.** The core has no network code (§13). Tests point `XDG_DATA_HOME` at a
  temporary folder.

### 5.8 History semantics (AI's call)

The core suggests only commands the shell itself kept, after the shell's own filtering.
**One stated exception (2026-11-21):** project candidates (§5.4), shown only when this folder's
history has no match. They come from the project's files and our mappings, never from what the
user typed, so they reveal nothing the shell was told not to keep.

- **zsh:** a `zshaddhistory` hook (added with `add-zsh-hook`, so others keep theirs) notes the
  line; the adapter reports it only if zsh actually kept it, with the filter respected: the line is
  in zsh's history list and isn't one zsh drops later (`HIST_IGNORE_SPACE` with a leading space,
  `HIST_NO_STORE`, a `HISTORY_IGNORE` match, a line another `zshaddhistory` hook rejects, an alias
  with a leading space). **Reported one prompt later (the user's decision, 2026-11-13):** zsh keeps
  a line it won't save in its history list until the next command is entered, so the adapter holds
  each command back and reports it at the next prompt where another command went into history,
  once zsh has dropped such lines. The cost, accepted: the command just run isn't suggested until
  another runs, and a session's last command is never reported (memory only). The working
  directory is the one captured at `preexec`, the exit status and time those of the command
  itself. The check (verified on zsh 5.9, 2026-11-13): a line zsh won't keep lingers at its event
  number until the next command is entered, and that command then takes the same number. So at each
  prompt where a line was entered, the pending command (event `p`) is reported only if the newest
  event `n` is beyond `p` and `$history[p]` is still the same text; the new command then becomes
  pending unless it starts with a space under `HIST_IGNORE_SPACE`, is `history`/`fc -l` under
  `HIST_NO_STORE`, matches `HISTORY_IGNORE` (which only filters the file, so the adapter checks it
  itself) or is over 1000 characters. When in doubt it doesn't report. Known limits: a line that
  another `zshaddhistory` hook keeps in memory only (status 2) is reported and suggested for the
  session, like zsh's own in-memory history; and with `SHARE_HISTORY` or `INC_APPEND_HISTORY` the
  file already holds a command before its `ran` arrives, so that session record isn't retired and
  can outrank newer file entries from other shells. That is ranking only, to be fixed in M1. **Fixed in M1 (AI's call):** a `ran` equal to a file
  entry the core read since the `ran` before the previous one (and that no session record
  matched) is already in the file, so it uses that entry and adds no session record. Older file
  entries came from other shells and never absorb a report, so with zsh's default options the
  command just run still ranks first (narrowed after the M1 review).
- **bash:** a function added to `PROMPT_COMMAND` (not replacing it) runs `history 1` and
  reports the entry only if its history number is new since the last prompt. **Corrected in the M2
  plan (2026-11-22):** the function goes **first** (element 0 of a bash 5.1+ array, else prepended
  with `;`) and returns the status it found, because appended it would read the previous entry's
  `$?` instead of the command's, and the entries after it still see the command's `$?`.
  **As built (M2):** the string form gets our entry and a newline in front (a `;` would break a
  string that starts with one); a command is reported (`ran`: the cwd saved at the previous
  prompt, the status, the time, `history 1`'s text read with `HISTTIMEFORMAT` unset; then `prev`
  with the text and status) only when `history 1` shows a new number, so an empty Enter, a line
  `HISTCONTROL`/`HISTIGNORE` hid and a repeat `ignoredups` dropped send nothing (bash can't tell
  them apart). The time is `EPOCHSECONDS` (5.0+), `printf '%(%s)T'` (4.2+), else one `date` at
  setup plus `SECONDS`. An rc that sets `PROMPT_COMMAND` again after sourcing us turns reporting
  (and the core) off. **Fixed after the M2 review:** a second entry, `_fuxx_as_prompt_end`, goes
  last and takes the newest entry again after the user's own entries ran, so the shared-history
  idiom (`history -a; history -c; history -r`) or `history -n` can't make a reloaded or other
  shell's line look like a command run here; and a command is reported when the newest number is
  one more than that baseline, or the same with another text (`erasedups` moved an older copy to
  the end), never on any other jump. A repeat of the very last command under `ignoredups` or
  `erasedups` still isn't counted again. bash has already
  applied `HISTCONTROL` and `HISTIGNORE` by then. The exit status is captured first; the working
  directory is the one saved at the previous prompt, where the command started.
- **fish:** a `fish_postexec` handler reports the command unless it starts with a space, fish is
  in private mode (`fish --private`, `fish_private_mode` set), or, on fish 4.0+, a user's
  `fish_should_add_to_history` says no (when that function exists it decides alone, as in fish).
  **As built (M2, AI's calls):** also not when `fish_history` is set empty (fish saves nothing),
  for a line over 1000 characters, or in Warp; the folder is the one saved at `fish_preexec`;
  the history file named to `report` is `${XDG_DATA_HOME:-$HOME/.local/share}/fish/<name>_history`
  with `<name>` from `fish_history` (`default` or unset = `fish`).
- **Re-reading the history file.** Before answering, the core checks the history file's size and
  modification time. If the file only grew, it reads the new part; otherwise it re-reads the
  whole file off the typing path and swaps the index in when done. So deletions such as
  `history -d` (once written) are respected, and commands other shells saved appear.
  A growth is trusted only on the same device and inode; anything else is a full re-read (AI's call, M0).
- **Session records** (from `ran`) fill the gap until the shell writes its file. They are reported
  only after the filter above, so a command the ignore rules hid is never suggested. They are ranked
  above file entries until the file holds them; each entry the core reads from the file retires one
  equal session record (AI's call, M0).

### 5.9 Shell state (AI's call)

Adapters may send the local core what the shell knows and the core can't read from a file:

- aliases (names and their expansions) and function names, never function bodies;
- builtins;
- `PATH`;
- named directories (zsh `hash -d`).

The adapter sends a `state` message at the first prompt and again at any prompt where it changed
(a plain string compare in shell, no parsing). The core uses it for command-position items, to
see through an alias to the command it runs (`g` → `git`), and to expand `~name`. It is kept in
memory only, never written to the context file, and never leaves the machine. This is
forwarding, so rule 5 holds. fish's short-lived calls inherit `PATH` from the environment; fish
sends no other state.

## 6. How each shell shows ghost text and the menu

Honest about what each shell allows.

### zsh (the first and best-supported adapter)

- **Versions:** 5.3 or later (§3).
- **Ghost text:** set ZLE's `POSTDISPLAY` to the part of the suggestion after the buffer, and add a
  `region_highlight` entry from `$#BUFFER` to `$#BUFFER + $#POSTDISPLAY` with a dim style (default
  `fg=8`, configurable). This is how zsh-autosuggestions does it. Other plugins such as
  zsh-syntax-highlighting also write `region_highlight`, so we only ever remove our own entries:
  on zsh 5.9+ we tag them with `memo=`; on 5.8 and older we remember the exact strings we added
  and remove only entries equal to them. (Honest limit: if another plugin added a byte-identical
  entry, the fallback could remove that one too.)
- **Ghost text is hidden while a widget runs** (fixed after v0.0.1, a bug the user hit): every
  wrapper that edits or moves takes `POSTDISPLAY` and our entry off before running the original
  and, when the buffer didn't change, puts the same ghost text back, styled; when it changed, it
  asks again. zsh-autosuggestions does the same. Kept on, the ghost text showed as typed text:
  zsh draws the line without `region_highlight` before completion's "do you wish to see all"
  question, and completion left our entry zero-width afterwards. While the outermost wrapper
  runs, the hidden suggestion is held where the wrappers it calls can see it, so a widget that
  calls an accept or partial widget (`my-end() { zle end-of-line }`) still accepts it.
- **Widget wrap:** like zsh-autosuggestions, wrap the widgets that edit the buffer so that after
  each edit we request a new suggestion, and wrap the accept widgets. Wrapping is idempotent and
  runs at **every** `precmd` while the core is on (**AI's call, M0, amended in the final review**):
  a widget made after the first prompt (oh-my-zsh redefining one on `source ~/.zshrc`, plugins
  loaded late by zinit turbo or zsh-defer, a `zle -N` typed at the prompt) is wrapped, and one the
  user redefined is wrapped again around its new definition. A widget already running one of our
  functions is left alone, so re-sourcing never double-wraps. Without this a stale ghost text could
  stay unstyled after, for example, ↑ through an `up-line-or-beginning-search` defined after the
  first prompt, and → would accept it. Living with other plugins that wrap widgets (fixed in M0's
  final review; each was reproduced as "maximum nested function level reached" on every key):
  - Every wrap is a new generation with its own names (`fuxx-as-orig-N-<widget>` and
    `_fuxx_as_bound_N_<widget>`, zsh-autosuggestions' scheme), and older generations are never
    redefined, so a plugin that saved one of our wrappers keeps calling the original that existed
    when we made it.
  - A widget whose definition still calls our wrapper for it (another plugin wrapped us, such as
    zsh-syntax-highlighting after `source ~/.zshrc`; seen through the widget names its function
    uses, and checked again whenever the function's body changes) is not wrapped again, so a
    plugin that re-wraps at every `precmd`, as zsh-autosuggestions does, can't grow the chain.
    Setting a widget back to a `user:` or `completion:` definition we wrapped before (oh-my-zsh
    does `zle -N self-insert url-quote-magic` on every source) uses that generation again; a
    builtin's value is only `builtin`, so `zle -A .end-of-line forward-char` always gets a new
    generation rather than being undone. The cap is 20 of our generations per widget that some
    widget still runs (its value is one of our wrappers, because a plugin saved it), not 20 wraps
    ever: after `source ~/.zshrc` sets a widget back, the old generations are named by nothing and
    don't count, so oh-my-zsh plus a highlighter that wraps under a fresh name on each load can be
    re-sourced any number of times. A plugin that saves each of our wrappers under a fresh name at
    every prompt and hides that it calls us keeps them all named, hits the cap, and that
    definition is then left alone until it changes. Other plugins' saved originals (`orig-*`,
    `*-orig-*`) are never wrapped, or two such plugins would make new widgets at every prompt.
  - When another plugin's wrapper puts our wrapper of a widget inside another of ours for the same
    widget, only the outermost acts and the inner one just runs its original, so a key is handled
    once (one request; partial accept appends the suggestion once). A widget that calls a
    different wrapped widget (`my-end() { zle end-of-line }`) still gets that widget's work.

  It compares the strings in `$widgets` only, with no subshell: about 0.25 ms per prompt on zsh
  5.3.1, 5.8.1 and 5.9 (measured with 291 widgets), about 1.3 ms with a plugin that wraps every
  widget on top of ours.
- **Keys:** at the end of the buffer, `forward-char` and `end-of-line` accept the whole suggestion
  and `forward-word` accepts up to where the cursor moves. In stock zsh's emacs keymap that means
  → and `^E` for all of it and `Esc f` for a word; End and ⌥→ have no binding by default. So the
  adapter binds End (`^[[F`, `^[[4~`) to `end-of-line` and ⌥→ (`^[[1;3C`) to `forward-word`
  **only if those sequences are unbound**, and never rebinds a user's binding. The bindings are made in the `emacs` and `viins` keymaps; `vicmd` is left alone (AI's call, M0). Terminals differ in
  what ⌥→ sends; `doctor` shows what is bound.
- **vi mode is in scope.** As zsh-autosuggestions does, the accept widgets include
  `vi-forward-char`, `vi-end-of-line` and `vi-add-eol`, and the partial-accept widgets include
  `vi-forward-word`, `vi-forward-word-end`, `vi-forward-blank-word`, `vi-forward-blank-word-end`,
  `vi-find-next-char` and `vi-find-next-char-skip`, alongside `forward-word` and
  `emacs-forward-word`.
- **Async:** the answer arrives on a file descriptor watched with `zle -F`; the handler sets
  `POSTDISPLAY` and redraws (`zle -R`).
- **Hooks:** use `add-zle-hook-widget` and `add-zsh-hook` instead of overwriting `zle-line-init`,
  `precmd`, `preexec` or `zshaddhistory`, so powerlevel10k and others keep theirs. Command reports
  follow §5.8.
- **Menu:** zsh has no popup. The menu is drawn below the line, either as extra lines in
  `POSTDISPLAY` styled with `region_highlight`, or with `zle -M`. We don't use `compadd` or the
  completion system to draw it, because that would tie the menu to zsh's completion machinery.
  Keys to move through and pick items are bound in a keymap of our own while the menu is open.
  Which drawing method holds up best (long lists, narrow terminals, multi-line prompts) is
  settled in M6.
- **Tab (the user's decision, 2026-11-13; it replaces "we don't take Tab").** Tab is never
  rebound. The widget Tab is bound to (`expand-or-complete`, `complete-word`, fzf's
  `fzf-completion`, fzf-tab's `fzf-tab-complete`, `menu-select`, ...) is wrapped at `precmd` like
  every other widget, and the wrapper looks at the key (`$KEYS` is Tab, the keymap isn't `vicmd`),
  not at the widget's name, so a Tab rebound later is covered by the next `precmd`'s wrap, and an
  unbound Tab stays unbound. With ghost text showing and the cursor at the end of the line (as for
  → and `^E`), Tab accepts the whole suggestion and the original widget does not run: no
  completion, no list (a list an earlier completion left on screen is cleared too). To complete
  instead, press Esc first or move the cursor. Otherwise (no ghost text, the cursor moved left, a request still in flight,
  right after an accept) the original runs as before, and the ghost text then **stays off until
  the next edit**, whether or not the completion changed the buffer: a list may be on screen, and
  the next Tab must go on completing (`auto_menu` cycling, `menu-select`) instead of accepting a
  suggestion that came back (AI's call on the user's "edge cases" request). The answer to a request
  still in flight is dropped. Every other completion widget does the same (fix round 1): a
  `completion:` widget (all of them after `compinit`) or one of zsh's builtin completion widgets
  (`complete-word`, `reverse-menu-complete` on Shift-Tab, `menu-complete`, `list-choices`,
  `delete-char-or-list`, ...) runs with the ghost text off and leaves it off until the next edit,
  so Shift-Tab or a ⌃Space bound to `complete-word` in the middle of a menu never brings back a
  suggestion that the next Tab would accept. ⌃D (`delete-char-or-list`) counts as completion only at
  the end of the line, where it lists; mid-line it is a plain delete and asks again like any edit
  (fix round 2). Inside `menu-select` zsh's complist reads the keys itself, so Tab and
  Esc there are zsh's own.
- **Esc (the user's decision, 2026-11-13).** Esc clears a completion list below the prompt
  (`zle -R -c`, checked on 5.3.1, 5.8.1 and 5.9) and hides the ghost text until the next edit (a
  key that only moves brings nothing back; typing asks again; the answer to a request in flight is
  dropped). In the emacs keymap the adapter binds a bare `^[` to `fuxx-as-escape` **only if `^[` is
  unbound**, as with End and ⌥→; a user's `^[` (or `^[^[`) binding is kept. In `viins` Esc stays
  `vi-cmd-mode`: its wrapper clears the list and the ghost text on the way when the key was a bare
  Esc, so a user's other key for command mode (`jk`) keeps the ghost text for `$`, `A` and `w`.
  `vicmd` is left alone. We never change `KEYTIMEOUT` or any option. Accepted trade-offs:
  - **The KEYTIMEOUT delay.** With `^[` bound, zsh waits `KEYTIMEOUT` (default 0.4 s) after a bare
    Esc to see whether more of a sequence follows, so the list and the ghost text go 0.4 s after
    the press (vi mode always had this delay). Sequences sent at once (⌥ as Meta, arrows, Home,
    End, Delete, function keys, bracketed paste) are unaffected. Before, a bare `^[` had no
    binding and so no timeout: `Esc`, a pause longer than `KEYTIMEOUT`, then `f` was still
    `forward-word`; now that pause makes it Esc then a typed `f`.
  - **Unbound sequences.** With `^[` bound, a sequence nothing binds (⌃→ `^[[1;5C`, F1 `^[OP`)
    falls back to the `^[` binding and zsh would type its tail into the line, so the Esc widget
    reads and drops the bytes already waiting (after `[` up to the final byte, after `O` one more;
    `read -t 0`, never waiting for a key not yet typed). Such keys now do nothing, where zsh alone
    typed part of some of them (`~`, `;5C`). Any other character waiting is a key of its own pressed
    within `KEYTIMEOUT` (another Esc starting ↑ or a bracketed paste, é, a letter Esc doesn't bind)
    and is handed back untouched with `zle -U` (fix round 1: it was dropped, so Esc then ↑ typed
    `[A` and Esc then a paste lost the paste's bracketing).
  - **⌃R.** zsh alone waits after Esc in an incremental search for the rest of a sequence; with
    our `^[` the search ends on the line found once `KEYTIMEOUT` passes, as Esc does in bash.
- **Asking after a failure (M1d).** At each prompt where a line was entered, the plugin notes
  whether its status was non-zero (`_FUXX_AS_FAILED`, a fact) and sends it with `prev`; on an
  empty line it then asks the core even with the list or its empty-line setting off, so a fix
  can show as ghost text. The core decides what counts (130 and 143 don't) and what the fix is;
  →, End and Tab take it like any ghost text, and Enter on the empty line runs nothing.
- **The suggestion list (M1c, AI's calls).** At start (after the user's rc) the plugin resolves
  its settings: fuxx's `FUXX_PLUGIN_SETTING_LIST`, `_LIST_EMPTY`, `_LIST_DELAY`, `_LIST_SIZE`
  (copied at load, as fuxx sets them only while sourcing) win over `FUXX_AUTOSUGGESTIONS_LIST`,
  `_LIST_EMPTY`, `_LIST_DELAY`, `_LIST_SIZE`, then the defaults (on, on an empty line, 3 s, 5);
  an unreadable value counts as unset; on/off take `on off 1 0 true false yes no`, the delay is
  clamped to 0.1–60 s and the size to 1–5. With the list on it sends `listcfg` after `hello`,
  asks at a fresh empty prompt and when the line empties, and asks again after a key that only
  moved, so the core's pause starts over (with the list off, nothing on the wire changes). Every
  wrapped key closes the list first and moves a key counter on; a `list` is drawn only for the
  newest request, when no key came since and the line is unchanged, in a plain keymap. The rows go
  in `POSTDISPLAY` under the ghost text (`  N  <item>`, newlines as `↵`, cut to the width with
  `…`, at most `LINES-3` rows), dim, the highlighted one in standout; our highlight entries are
  removed by `memo=` on 5.9+, by their exact strings below.
  **The keys (M1c).** While the list shows, its keys live in a keymap of our own
  (`fuxx-as-list`, a fresh copy of the keymap it opened over, switched to with `zle -K` and back
  on every close), so nothing outside the list changes: ↓ highlights the next item and ↑ the one
  before (no wrap; the ghost text follows the highlight); ↑ with nothing highlighted closes the
  list and runs what ↑ did (history); ⌥1–⌥5 (`Esc 1`…`Esc 5`, or `¡ ™ £ ¢ ∞` that macOS composes
  on a US layout) put that item into the line, a number past the list does nothing; Enter and Tab
  put the highlighted item into the line and run nothing, and with none highlighted do what they
  did; Esc closes the list and hides the ghost text, then does what Esc did in that keymap (in vi
  insert mode, command mode); any other key closes the list (keeping the highlighted item as the
  ghost text, so → and End take it) and does what it did.
  **The look (the user's pick, 2026-11-24; replaces M1c's look A).** A blank line under the input,
  then rows `  ▎ N  <item>`, the whole list dim (`fg=8`): bar, number and command. The selected
  row's bar is in the accent colour (`fg=blue`) and its command at normal brightness, its number
  dim. No title, no hint line. A short window loses the blank line before any item.
  **Fixes after the M1c review.** The list arrives while zsh already waits for a key, so the first
  key after it opens was read in the old keymap: every wrapper first checks whether the key is
  one of the list's and runs that list widget (↓, ⌥n and `¡` work on the first press). A fresh line
  drops whatever ⌃C left (zsh runs no line-finish on SIGINT); the rows ⌃C leaves in the
  scrollback are a known limit. With the list open, Esc on a sequence nothing binds (⌃→) still
  drops its tail through our Esc widget. While the ghost text is hidden until the next edit (after
  Tab, Esc, vi command mode) a cursor move asks for nothing, so no ghost text comes back and no
  list opens over a completion listing; nor does one open, or get asked for, while another widget
  is still running (⌃R's search, a menu). Rows are cut by screen columns (CJK and emoji take two),
  with tabs and control characters shown as a space. A `bindkey -s` string on ↑, Enter, Tab or Esc
  is left alone rather than run as a widget name. The settings code keeps its variables local and
  does no arithmetic on user values, so it prints nothing even with hostile user variables.
- **Host mode:** with `FUXX_COMPLETES_HOST=1`, the same wrapped widgets forward the buffer over the
  host channel instead of drawing (§5.5; as built in M2: no core, `ESC [ 7701 ~` bound to
  `fuxx-as-host-accept` in `emacs` and `viins` only where free).
- **Limits:** a menu below the line pushes the screen and can't overlap other text; very long
  buffers and multi-line prompts need testing.

### bash

- **Versions:** plain readline needs bash 4.0+, and so does ble.sh's auto-complete (§3). macOS
  ships bash 3.2: there the adapter stays off on both paths and says why in `doctor` (corrected in
  the M2 plan: ble.sh was the hope, but its auto-complete needs 4.0).
- **Plain readline has no ghost text hook.** There is no `POSTDISPLAY` equivalent and no
  per-keystroke hook. Drawing grey text with escape codes behind readline's back breaks on redraw,
  so we won't.
- **What plain bash can do:** `bind -x` runs a shell function on a key and lets it read and set
  `READLINE_LINE` and `READLINE_POINT`. So a key can insert the current best suggestion, and a key
  can open a menu (printed below, then the prompt redrawn). Not as-you-type.
- **Bounded wait (AI's call):** those explicit keys send a `sync` request and wait at most 50 ms
  (`read -t 0.05` on the core's output); on timeout they do nothing. The menu, once open, is a
  modal loop that blocks only while it is open. Keys that only type are never bound. This is the
  one stated exception to "never wait" (§3, AGENTS rule 6).
- **ble.sh** replaces readline with a line editor written in bash and has its own grey
  auto-complete. **The user's decision (2026-11-23, U1 = B2 of the M2 plan): we feed it.** Our
  source goes first in ble.sh's `_ble_complete_auto_source` list, so ble.sh draws our best
  suggestion as its own grey text, as you type, on bash 4.0+ (its auto-complete needs 4.0). The
  interface is ble.sh's internal one (the manual documents no way to add a source; atuin ships on
  the same one). The source waits for the core inside ble.sh's idle task, checking every 5 ms for
  at most 50 ms, and gives up the moment a key arrives (AGENTS rule 6's second stated wait).
  **As built (M2 Task 4, AI's calls):** when `BLE_VERSION` is set and `_ble_version` is 0.4 or
  later, the adapter registers `ble/complete/auto-complete/source:fuxx-autosuggestions` with
  `ble/util/import/eval-after-load core-complete 'ble/array#unshift _ble_complete_auto_source
  fuxx-autosuggestions'` and binds none of its plain-readline keys (ble.sh reads the keys). The
  source answers only with the cursor at the end, sends `suggest … sync …` with ble.sh's line
  and cursor (characters), and shows the answer with `ble/complete/auto-complete/enter h 0 <rest>
  '' <whole line>`, as ble.sh's own history source does, so →, End, ⌃E and ⌃F take it; no answer
  in time lets ble.sh's own sources try. Reports, the core and `doctor` work as in plain bash.
  ble.sh before 0.4 is a conflict (`conflict:ble.sh`); atuin's ble.sh source
  (`atuin-history` in the list) makes us step aside (`conflict:atuin`). Limits found: ble.sh
  loads bash's history after the first prompt, so the first command of a ble.sh session is not
  reported; ble.sh loads its completion module lazily, so the first line typed may get no grey
  text; and on the bash 4.0 built here ble.sh 0.4.0-devel3 showed no grey text at all, its own
  included (checked by hand 2026-11-23), so the ble.sh tests run on bash 5.3 (the plan's matrix).
- **The list in bash (the user's decision, 2026-11-23, U3 = A1):** no list of 5. The explicit key
  inserts the best suggestion; on an empty line after a failed command the same key inserts the
  fix (the core already answers an empty `suggest` with it).
- **History:** `PROMPT_COMMAND` with `history 1` (§5.8).
- **As built (M2, AI's calls):** `adapters/bash/fuxx-autosuggestions.bash`, sourced at the end of
  `~/.bashrc`; setup waits for the first prompt. Guards: interactive only; bash 4.0+ (else off,
  `bash-too-old`); Warp (`conflict:warp`); the double-load guard by the resolved file path (§8).
  **Keys:** → (`\e[C`, `\eOC`) and End (`\e[F`, `\eOF`, `\e[4~`) in `emacs` and `vi-insert`, each
  only while bound to its default (`forward-char`, `end-of-line`) or unbound; a user's binding is
  kept (`doctor` shows `kept`). At the end of the line they send `suggest … sync …` and insert the
  answer (on an empty line after a failure, the fix); elsewhere → moves one character and End to
  the end. Stale lines are drained first; the wait is 50 ms by `EPOCHREALTIME` (5.0+) or one
  `read -t 0.05` (4.x, then only lines already there); a wrong id or a timeout does nothing, EOF
  stops the core (`exited`). **Version limits:** before bash 4.4 every `bind -x` key moves to a
  new line and redraws the prompt (bash `CHANGES`, 4.4-alpha ggg), so there → stays readline's
  own and only End inserts; before 4.3 `bind -x` can't take a key longer than two bytes
  (4.3-alpha pp), so End is a readline macro for a private sequence (`\C-x\C-]`; `\C-x\C-^` for →
  is unused there). **Cursor:** code points on the wire; before 5.0 `READLINE_POINT` counts bytes,
  converted with `LC_ALL=C` lengths. `CDPATH` goes along split on `:` (left off as zsh's rule,
  §5.4). The `fuxx-completes` function passes `why --format bash --cwd $PWD --histfile`.
- **Host mode:** bash can forward the buffer only at the explicit keys (there is no buffer-change
  hook in plain readline), and binds the "accept from host" key (§5.5; built in M2, only where
  free, in `emacs` and `vi-insert`).
- **Tab:** bash's `complete` is left alone by default.

### fish

- **Versions:** 3.0 or later (§3).
- **fish already has autosuggestions,** from history and its completions, on by default, and
  offers no public hook to supply our own ghost text. So fuxx-autosuggestions **stays off in
  fish**: fish's own version is good and two ghost texts can't share one line.
- **Reporting commands (AI's call): short-lived `fuxx-completes report` calls.** fish has no
  coproc and can't keep an extra file descriptor open across prompts, so it can't hold a `serve`
  process. From `fish_postexec` (with the filter of §5.8) the adapter starts
  `fuxx-completes report` in the background and disowns it, so the prompt never waits and fish
  prints no job message (checked in M2). We report rather than not at all because the context file
  makes a report cheap (one append, no history load) and gives the user's other shells, and a host
  such as fuxx, the context of commands run in fish.
- **Menu:** fish's `complete -c <command> -a '(…)'` can call our binary for argument values, and
  fish shows them in its own pager on Tab. That uses fish's completion display, not as-you-type.
  **fish has no priority between sources:** every `complete -c` definition for a command is
  merged, and fish autoloads its own. **AI's call:** we register only for commands fish has no
  completions for (no `complete -c` definition and no `<command>.fish` in any
  `$fish_complete_path` folder), checked at the first prompt over our short spec list. A user who
  forces ours on for a command fish already covers gets both lists merged; fish can't rank one
  above the other.
- **Host mode:** fish has no buffer-change hook, so it can't forward the buffer as you type.
  Commands still reach a host through `report` and the shared context file.
- **As built (M2):** `adapters/fish/fuxx-autosuggestions.fish` (for `conf.d/` or `source`):
  interactive only; the double-load guard by the resolved path; `fish_preexec` saves `$PWD`,
  `fish_postexec` runs `command env [FUXX_PLUGIN_DATA=…] $bin report … >/dev/null 2>&1 &` and
  `disown $last_pid`, so the prompt never waits and fish prints no job line (checked on fish
  4.9.3 with a report that takes a second). It never starts `serve`. A `fuxx-completes` function
  (only when none exists) hands `doctor` the facts `shell=fish`, `version`, `state=off`,
  `why=fish-has-its-own` and `reporting=on|off:<why>` (`warp`, `private-mode`, `history-off`,
  `no-binary`). Tested on fish 4.9.3 only: 3.0.2 and 3.7.1 don't build here (§14).
- **Limits:** no as-you-type menu in fish, no ghost text of ours. Stated plainly in the README.

### Other terminal apps and fuxx

They get structured answers (JSON, or Rust types) and draw however they like: a popup at the
cursor, a ghost-text overlay. They need the buffer and cursor, which only the shell has, so they
pair with a shell adapter over the host channel of §5.5 (or with shell integration of their own).

## 7. Configuration and the doctor

Small and later. Each adapter reads a few shell variables (on/off per library, highlight style,
accept keys). `fuxx-completes doctor` prints what is loaded, which conflicting plugins or
terminals were found, the shell and version, which accept keys were bound or left alone, whether
host mode is on, where the context file is and how big, and the core's last error.
`fuxx-completes forget` wipes the context file (§5.7). No config DSL. Details belong in the M1
plan.

**Settled in M1 (AI's calls).** The binary's commands are `serve`, `forget` and
`doctor [--shell-facts <lines>]`; anything else prints `usage: fuxx-completes serve | forget |
doctor` and exits 2. `forget` prints what it did; it removes `context/` and `key`, and the data
folder itself only when it is ours (never fuxx's plugin folder) and then empty. A command the
shell reports after a `forget` but that finished before the core noticed it is dropped, so a
late report can't outlive the wipe. A shell can't be seen from a separate process, so the zsh
adapter defines a **`fuxx-completes` shell function** (only when no function or alias of that
name exists): it runs the binary with the adapter's copy of `FUXX_PLUGIN_DATA` (without it,
`forget` typed in fuxx would wipe the wrong folder, since fuxx unsets the variable after
sourcing) and hands `doctor` the shell's facts as `name=value` lines. The report, one fact per
line: version; shell and version; state (`on`, or `off` with why); `force`; which copy runs and
which copies stayed off; each key bound or kept (with the user's widget); host mode (M2: `on`,
`off`, or `off (tmux)`; shown only with a shell's facts); the data folder and where its path came from; the context files' count and size and
this shell's own file against the 4 MiB cap; whether the secret exists; the suggestion list's
settings with where each came from (fuxx Settings, the shell, or the default; M1c); and a
`shglob` warning
(§16). "The core's last error" is the adapter's reason for going off: `no-binary`,
`start-failed`, `hung`, `exited`, `protocol`, `write-failed`, `conflict:warp`,
`conflict:zsh-autosuggestions`, and for bash (M2) `bash-too-old` and `conflict:ble.sh`.

**`why` and `doctor --report` (M1d §4.5, AI's calls).** The usage line is now `usage:
fuxx-completes serve | forget | doctor [--report] | why [--cwd DIR] [--histfile FILE] [--] LINE`
(M2 adds `--format zsh|bash`, the history file's format, default `zsh`; the bash function passes
`--format bash`; and `| report --cwd DIR --status N [--time SECS] --histfile FILE [--] COMMAND`,
§5.5). `doctor` (M2) also shows `reporting` for fish, and its hint names zsh, bash and fish.
`fuxx-completes why <line>` (the shell function passes `--cwd $PWD`, `--histfile` with
`$HISTFILE` when set, and `--`; the remaining words are joined by spaces, so quote a line whose
spacing matters) loads what `serve` loads (history, waiting at most 5 s for it, the context
files, the folder's projects) and **writes nothing** (no secret made, no compaction). It prints,
one fact per line: the folder and its repo key; whether the line is in the history; its runs
here, in the repo's other folders and anywhere (ok, failed, newest as an age), or that there are
no records to match yet; the project, the file and the folder it came from (`pnpm
(package.json) in …`, `built in` for a fixed command); the step it ranks in (this folder's
history, this repo's, a project command, the rest, failed only, never shown, never suggested);
that what followed what is kept only in each shell's core (so `why` can't say); and flags (never
shown: looks like a secret; guarded: shown once you type its dangerous part; passed over: a `cd`
to a folder that isn't here). `fuxx-completes doctor --report` prints the doctor report inside a
```` ```text ```` fence under the line `Check this before you post it: it shows your data
folder's path.`, with `os` (macOS's `SystemVersion.plist` ProductVersion, Linux's `/etc/os-release`
PRETTY_NAME, else the OS name), `arch` and `terminal` (`TERM_PROGRAM` and its version, `TERM`)
added; the zsh version is the `shell` line. Both read files only: nothing runs, nothing is sent.

## 8. How fuxx uses it (changed 2026-11-13)

fuxx installs fuxx-completes as a **fuxx plugin** (fuxx's milestones M11y–M11z, its note 76). It
no longer links the crates.

- **What this repo ships for it:** a `fuxx-plugin.conf` at the top of the repo, and on each release
  the assets `fuxx-plugin-macos-arm64.zip` and `fuxx-plugin-macos-x86_64.zip`, each holding, at
  the zip's root, that file, the `fuxx-completes` binary in `bin/`, the zsh adapter in `shell/`,
  and (AI's call, M3) `LICENSE-MIT`, `LICENSE-APACHE` and `THIRD_PARTY_NOTICES.md`, whose licences
  ask to travel with copies of the binary (fuxx ignores extra files). The manifest as shipped:
  ```
  format      = 1
  id          = fuxx-completes
  name        = fuxx-completes
  version     = <release version>
  description = Grey ghost-text suggestions from your history and your project's commands, plus a list of 5 when you pause (zsh).
  bin         = bin
  zsh         = shell/fuxx-autosuggestions.plugin.zsh

  setting.list       = bool on    Show a suggestion list when you pause
  setting.list_empty = bool on    Show the list on an empty line too
  setting.list_delay = number 3   Seconds of pause before the list shows
  setting.list_size  = number 5   Items in the list (1–5)
  ```
  The `setting.*` lines are fuxx's declared plugin settings (fuxx 0.12.6+, since v0.0.12; M1c).
  **How the zips are made (AI's calls, M3):** `scripts/package.sh` on the user's Mac (arm64), from
  a clean tree only (`--allow-dirty` is for dry runs): it refuses any version disagreement
  (`[workspace.package]`, the inter-crate pins, `fuxx-plugin.conf`); builds the binary with
  `cargo build --release --locked` for `aarch64-apple-darwin` and `x86_64-apple-darwin`; checks
  `lipo -archs` names the zip's chip, the size is under 786,432 bytes, and the arm64 binary's
  ad-hoc signature (`codesign -v`; the x86_64 one is unsigned, as the linker leaves it), and
  that neither holds the builder's home folder (the build remaps source paths under `$HOME` to
  `~` with `--remap-path-prefix`; panic locations in crates from `~/.cargo` named it before); stages
  the seven files and zips them with `ditto -c -k --norsrc --noextattr`; checks `zipinfo -1` lists
  exactly the expected entries (no nested folder, no `__MACOSX` or `._` files); unpacks each zip
  and runs `bin/fuxx-completes doctor` (the x86_64 one under Rosetta, `arch -x86_64`) in a
  throwaway `HOME`, expecting `fuxx-completes <version>`. It writes only
  `target/dist/v<version>/` (the two zips and `SHA256SUMS`) and prints nothing on success.
  The zsh file follows §5.6's one-file-per-library naming (the user's decision, 2026-11-13).
- **What fuxx does:** puts `bin/` on `PATH` and sources the zsh adapter in its zsh terminals after
  the user's `.zshrc`, with `FUXX_PLUGIN_DIR` and `FUXX_PLUGIN_DATA` set while it is sourced. The
  adapter starts `serve` and draws ghost text as it does in any terminal. fuxx's On/Off switch
  covers the whole plugin; finer settings stay the adapter's shell variables (§7).
- **Data:** when `FUXX_PLUGIN_DATA` is set, the context file (§5.7) lives there (the folder
  itself: `context/` and `key` directly inside it) instead of `$XDG_DATA_HOME/fuxx-completes/`, so uninstalling the plugin from fuxx removes it. A copy installed
  for other terminals keeps its own data. The adapter keeps its own copy of the variable (fuxx sets
  it only while sourcing).
- **Double-load guard (AI's call, 2026-11-13):** the adapter sets a marker when it loads; a second
  copy in the same shell (fuxx's plugin plus a line in the user's `.zshrc`) sees it and stays off,
  shown by `doctor`. One copy runs. **How (AI's call, M1):** the marker is the first copy's
  resolved file path; a copy sourced from another path is noted (for `doctor`) and stops before
  it defines any function, so it can't replace the first copy's; sourcing the same path again
  (`source ~/.zshrc`) works as before.
- **Data handed to the core (AI's call, M1):** the adapter starts the core with
  `FUXX_PLUGIN_DATA` set to its own copy of the variable (or unset), so the core finds the same
  folder after fuxx has unset it.
- **Later, not now:** fuxx drawing a nicer menu itself through the host channel (§5.5,
  `FUXX_COMPLETES_HOST=1`). It needs M2 and M6 here and a drawing API in fuxx's plugin format that
  format 1 doesn't have. This repo still ships the adapter side of the host channel (M2) and keeps
  the crate APIs usable for any embedder.

## 9. Coexisting with other plugins (AI's call)

Rule: **detect it, and stay off.** Never fight another tool for the same keys or the same space on
the line.

| Found | What we do |
| --- | --- |
| zsh-autosuggestions (e.g. `_zsh_autosuggest_start` defined) | fuxx-autosuggestions stays off in that shell |
| zsh-autocomplete (functions named `.autocomplete__*` in current versions, `.autocomplete.*` in older ones) | fuxx-autocomplete stays off |
| fzf key bindings (`fzf-history-widget`, `fzf-file-widget`, `fzf-completion`) | we never bind ⌃R, ⌃T or Tab; Tab's widget (`fzf-completion`, fzf-tab's `fzf-tab-complete`) is wrapped and runs as before whenever no ghost text shows; while one shows, Tab accepts it (2026-11-13, §6); if `fzf-completion` holds Tab, our menu never uses Tab |
| atuin | we never bind ⌃R or ↑ |
| fish's own autosuggestions | fuxx-autosuggestions off in fish (§6) |
| ble.sh auto-complete | we feed it (the user's decision, 2026-11-23): our source goes first in its list and ble.sh draws our suggestion; beside atuin's ble.sh source we stay off (§6) |
| **Warp** (`TERM_PROGRAM=WarpTerminal`) | both libraries stay off in every shell. Warp's own input editor replaces ZLE (and readline), and Warp lists ZLE plugins such as zsh-autosuggestions as unsupported |
| Any key sequence already bound by the user or a plugin | we leave it bound as it was (§6) |
| **Another copy of fuxx-completes** already loaded in this shell (fuxx's plugin and the user's rc file both load it) | the second copy stays off (§8's double-load guard) |

Detection runs at the first `precmd` (zsh) or first prompt, after the user's rc file has loaded
everything (bash, M2: Warp and ble.sh are checked at every prompt, like zsh). Staying off is silent at the prompt and shown by `doctor`. A user can force ours on
(not in Warp, where our widgets would never run). **Settled in M1 (AI's calls):** the zsh adapter
checks at every `precmd` (two variable lookups), so a plugin loaded after the first prompt
(zinit turbo, zsh-defer) stops a running core too; zsh-autosuggestions is seen through its
`_zsh_autosuggest_start` function; `FUXX_AUTOSUGGESTIONS_FORCE=1` overrides that one check and
never Warp's. Once off, the adapter stays off for that shell.

## 10. Prior art

- **zsh-autosuggestions:** fish-like ghost text in zsh via `POSTDISPLAY`, `region_highlight` and
  widget wrapping; strategies `history`, `completion` and `match_prev_cmd`; an async mode. Our zsh
  adapter's drawing, accept widgets and vi-mode handling follow its proven approach.
- **zsh-autocomplete:** a real-time completion listing in zsh, built on zsh's completion system
  (`compinit`, compsys). Shows how good as-you-type can feel; we differ by not using compsys.
- **Fig / Amazon Q Developer CLI:** a popup menu at the cursor in many terminals, driven by
  open-source TypeScript specs (withfig/autocomplete, MIT). Amazon announced the acquisition of
  Fig in August 2023. Fig's features became CodeWhisperer for command line, then Amazon Q
  Developer CLI in 2024, and the Fig app shut down on 1 September 2024. The Q Developer CLI client
  was later open-sourced as aws/amazon-q-developer-cli. Fig's specs are our starting data.
- **inshellisense (Microsoft):** IDE-style, as-you-type autocomplete for many shells (bash, zsh,
  fish, PowerShell and others), MIT-licensed, built on Fig's withfig/autocomplete specs. The
  closest prior art. It is a Node.js program: you start an inshellisense session on your shell
  (`is`), and it draws a box of suggestions itself. How we differ, honestly: a Rust core with no
  runtime to install; thin native adapters that work inside each shell's own line editor (ZLE,
  readline, ble.sh) rather than a session of our own around the shell; ghost text from history as
  a first-class library, with context from the folder and exit code; and a host channel so a
  terminal such as fuxx draws the UI itself. It is more mature and covers more shells today.
- **atuin:** records your commands into its own SQLite database alongside the shell's history
  file, which it does not replace; optional encrypted sync, and a search UI on ⌃R. A different
  job; we coexist with it.
- **carapace:** a multi-shell completion engine in Go with its own spec format and bridges to
  other completers. Close in spirit to our core; worth studying before the autocomplete plan.
- **fish's built-ins:** autosuggestions from history and completions, and completions generated
  from man pages. The bar for how it should feel.

## 11. Importing Fig specs

- **Source:** github.com/withfig/autocomplete, `src/`, one TypeScript file per command, each
  exporting a `Fig.Spec`: `name`, `description`, `subcommands`, `options` (with `name`, `args`,
  `isRepeatable`, `exclusiveOn` and more), `args` (with `isOptional`, `isVariadic`, `template`
  such as `"filepaths"`/`"folders"`, `suggestions`, `generators`). `pnpm build` compiles them to
  JavaScript in `build/`.
- **Conversion:** a one-off converter (a dev tool run by maintainers, not something users install)
  loads the compiled specs and writes our format. Declarative parts (names, descriptions,
  subcommands, options, fixed suggestions, templates) convert directly.
- **Generators mostly don't convert.** Many Fig `script` values are shell strings that use pipes,
  redirects and `$(…)`, and others are functions; `postProcess` and `custom` are JavaScript. Under
  the "never through `sh -c`" rule (§5.3), only a generator whose script is one plain program with
  fixed arguments, and whose output needs only simple splitting, converts to our declarative form.
  Expect far fewer of those than the spec count suggests. The rest are dropped, or rewritten by
  hand as built-in Rust generators for the commands that matter most. **git first, and git's
  generators will be hand-written in Rust.**
- **Which commands:** start with a short list (git and a handful of common tools), not all of them.
  Start small.
- **Pinning:** record the upstream commit converted from.
- **License:** MIT. Converted files keep the upstream copyright and permission notice in
  `THIRD_PARTY_NOTICES.md`, copied exactly from upstream's LICENSE at import time, with the commit.
  The data is ours to change from then on.
- **Where:** `specs/` (see `specs/README.md`), with imported files marked as such.
- Whether the converter uses Node (to run Fig's build) is the builder's call in M4; it is a
  maintainer tool, not a dependency of the libraries.

## 12. Repo layout (AI's call)

```
Cargo.toml                 workspace
core/                      fuxx-completes-core
cli/                       the fuxx-completes binary (serve; later report, complete, forget, doctor)
fuxx-autosuggestions/      the ghost-text library
fuxx-autocomplete/         the menu library
specs/                     command knowledge (our format; imported data marked)
core/projects/             project-type mappings (TOML, compiled in by core/build.rs; M1b;
                           inside the core crate since M3 so the published crate builds)
adapters/zsh|bash|fish/    thin shell plugins
docs/design.md             this document
docs/roadmap.md            milestones
THIRD_PARTY_NOTICES.md     licenses of imported data
```

Licensed MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).

**Publishing the crates (AI's calls, M3).** Three crates go to crates.io (§4): `core/`,
`fuxx-autosuggestions/` and `cli/` (`fuxx-autocomplete/` has `publish = false` until M8). Each
carries its own short `README.md` (what it is, macOS first, pre-1.0, links to the repo; the root
README's relative links would break on crates.io) and copies of `LICENSE-MIT` and
`LICENSE-APACHE`, kept byte-equal to the root's by `cli/tests/release.rs`. `[workspace.package]`
holds the shared metadata (version, licence, repository, homepage, keywords, the
`command-line-utilities` category); `[workspace.dependencies]` pins the inter-crate dependencies
to the exact workspace version (`version = "=X"` beside the path), since the three are built and
released together. One version everywhere: `Cargo.toml`, the pins, `fuxx-plugin.conf` and the
binary (`versions_agree`).

## 13. Privacy

- History and command lines **never leave the machine.** The core has no network code, no
  telemetry, no crash reporting that uploads.
- History files are read, never written. No copy of the history is saved anywhere.
- The only file we write is the context file (§5.7): per command a keyed hash, the folder, the
  exit code and the time. It honours the shell's "don't save this" rules, is never sent anywhere,
  and `fuxx-completes forget` wipes it.
- Session records and shell state live in memory only.
- Generators run local programs only.
- Logs never contain command lines by default. A debug log, if any, is local, opt-in and says so.
- fuxx passes the buffer to the crates in-process; the host channel carries it only over the
  local pty between the shell and the host. It doesn't go anywhere else.

## 14. Testing strategy

- **Core unit tests:** history parsing for each format (including zsh metafied bytes, multi-line
  commands, bash timestamps, fish's file), ranking with fixed histories, line parsing edge cases,
  spec loading.
- **Context file tests:** the file never contains a command's text (search it for every command
  written); records for commands missing from history are pruned; `forget` removes everything and
  running cores drop their context; modes `0700`/`0600`; concurrent appends from two cores.
- **History semantics tests:** a leading space, `HISTIGNORE`/`HISTCONTROL`, zsh
  `HISTORY_IGNORE`, fish private mode and `fish_should_add_to_history` never produce a suggestion
  or a record; `history -d` then a write removes the command from suggestions.
- **Golden tests:** Fig conversion input → expected output for a few specs.
- **Protocol tests:** start the binary, send requests, check responses and ids, check stale answers
  are dropped, a hung generator times out, and a `sync` request is answered within budget or
  dropped.
- **Host channel tests:** a fake host reads the pty of a test shell started with
  `FUXX_COMPLETES_HOST=1`, decodes the OSC 7701 messages, sends the accept sequence and checks the
  buffer; with the variable unset, no sequence ever appears.
- **Latency benchmarks:** suggestion and menu requests against a synthetic 100,000-line history;
  fail when the budget in §3 is exceeded.
- **Adapter tests:** drive a real zsh (then bash, fish) in a pseudo-terminal with `zsh -f` or
  equivalent, a **temporary HOME**, `ZDOTDIR` and `XDG_DATA_HOME`, and a generated history file.
  Never the user's real rc files, history or context file.
- **Coexistence tests:** load zsh-autosuggestions, zsh-autocomplete, fzf's bindings and
  zsh-syntax-highlighting in the temp shell; check we stay off or don't break them; check Tab and
  ⌃R still do what they did; check a pre-bound End or ⌥→ is left alone; check
  `TERM_PROGRAM=WarpTerminal` keeps us off.
- **Test matrix (AI's call).** On macOS (current and previous release) first, Linux (current
  Ubuntu LTS) once Linux is supported:

  | Shell | Versions |
  | --- | --- |
  | zsh | 5.3 (minimum), 5.8 (last without `memo=`), latest 5.9.x; emacs and vi keymaps |
  | bash, plain readline | 4.0 (minimum), latest 5.x |
  | bash with ble.sh | 3.2 (macOS's system bash), latest 5.x |
  | fish | 3.0 (minimum), latest 3.x, latest 4.x |

  Old zsh versions come from source builds (`scripts/build-zsh.sh`, cached in `target/zsh/`); the
  matrix runs with `scripts/test-zsh-matrix.sh` (AI's call, M0). bash and fish versions are picked
  in M2. **Decided 2026-11-23 (the user, U4 = C2):** every test shell is built or unpacked into
  the repo's `target/` like zsh: bash 4.0 and 5.3 (`scripts/build-bash.sh`), fish 3.0.2, 3.7.1
  and 4.9.3 (`scripts/build-fish.sh`), ble.sh 0.4.0-devel3 (`scripts/get-blesh.sh`); macOS's
  `/bin/bash` 3.2 for the stay-off checks. A version that won't build is reported, not patched.
  **As built (M2 Task 1, 2026-11-23):** the scripts download the release tarballs into
  `target/<shell>/src/dl/`, check a pinned SHA-256 (GitHub's published digest for fish 4.9.3 and
  CMake; for the others the value recorded at the first download, since GNU and fish publish only
  signatures and gpg isn't installed here) and install into `target/<shell>/<ver>/`. bash 4.0
  builds serially (it failed under `make -j` here). fish 3.x configures with a CMake 3.31.12
  unpacked under `target/fish/` (fish 3's `Tests.cmake` sets a policy CMake 4 refuses).
  **fish 3.0.2 and 3.7.1 do not build on this Mac** (macOS 26.5, the Command Line Tools' libc++):
  the `config.h` fish generates defines `__sentinel` (3.0.2) and `__fallthrough__` (3.7.1), names
  libc++'s headers now use, so every C++ file fails. Not patched (the user's rule); the fish tests
  run on 4.9.3 and the 3.x minimum is untested until the user decides. bash before 4.3 can't
  `bind -x` a sequence longer than two keys (bash `CHANGES`, 4.3-alpha item pp), so there the
  harness's dump key is a readline macro for a two-key sequence. fish 4 waits for the terminal's
  answer to a device-attributes query before its first prompt, so the pty harness answers it as a
  terminal would. The tests read `FUXX_TEST_BASH`, `FUXX_TEST_FISH` and `FUXX_TEST_BLESH`,
  defaulting to the newest copy in `target/`; `scripts/test-bash-matrix.sh` and
  `scripts/test-fish-matrix.sh` run them per version (the fish one skips a version that won't build).
- **The x86_64 build (M3, the user's decision R4):** nobody here has an Intel Mac, so the whole
  suite also runs as x86_64 under Rosetta: `cargo test --workspace --target x86_64-apple-darwin`
  (the test binaries and the core are x86_64; the test shells stay the arm64 builds in
  `target/`), the same pass count as the native run (557 on 2026-11-23), and the size test with
  `--release --target x86_64-apple-darwin`. Found by that run and fixed in the tests: a context
  compaction check whose 2 s wait was too short for an unoptimised build under Rosetta (now
  10 s), and a fish test that assumed two background reports land in order. A look on a real
  Intel Mac after the release is the user's, if they have one.
- **Manual checks** (can't be automated well; say so): ghost text and menu look right in Ghostty,
  iTerm, Terminal.app and fuxx, with powerlevel10k's instant prompt, in a narrow window, and stay
  off in Warp.

## 15. Milestones

| | Milestone | Done when |
| --- | --- | --- |
| M0 | Core + history + zsh adapter | the binary serves suggestions from a zsh history file; the zsh plugin shows ghost text on zsh 5.3+ (`memo=` on 5.9+, exact-string fallback below); `forward-char`/`end-of-line` accept, `forward-word` accepts a word, vi-mode widgets wrapped; End and ⌥→ bound only if unbound; reports follow §5.8 and the history file is re-read on change; async; temp-HOME tests pass |
| M1 | Autosuggestions: context file and coexistence | the context file of §5.7 (keyed records, pruning, `forget`); ranking uses cwd, exit status and how often a command ran in this folder (no boost for `cd`, `pushd`, `open`) across shells and restarts, and the previous command in-session; conflicting plugins and Warp detected; `doctor`; latency benchmark meets §3; the context file under `FUXX_PLUGIN_DATA` when set, and the double-load guard (§8) |
| M1b | Project knowledge | project detection, the in-memory cache and the six readers, with temp-folder tests; mapping data under `projects/` compiled in; every ecosystem in the design spec has a fixture folder and a test; the three-step order of §5.4 tested; latency within §3 on a cold and a warm folder; binary growth under 150 KB, measured from M1's binary |
| M1c | Suggestion list | the core's top-N and the list it pushes after the pause (empty line too); the `suggest` field and `list` message; the zsh plugin draws the list under the line with the keys of the design spec, in its own keymap only while it shows; the settings variables, and fuxx's declared settings when fuxx has them; `doctor` shows the list settings; tests on zsh 5.3.1, 5.8.1 and 5.9; latency within §3 |
| M1d | Safety and polish | secret-looking lines never offered; dangerous commands guarded until their dangerous part is typed; a repo/worktree tier after this folder's history; a fix after a failed command as ghost text on the empty line (`prev` carries the status); `why` and `doctor --report`; tests on zsh 5.3.1, 5.8.1 and 5.9; latency within §3 |
| M2 | bash and fish adapters, and the host channel (autosuggestions); done 2026-11-23 (the user's call on v0.0.13) | bash 4.0+: explicit keys with `sync` requests bounded at 50 ms, history via `PROMPT_COMMAND`; ble.sh path decided (bash 3.0+); fish: stays off cleanly, reports commands through `fuxx-completes report`; host channel: zsh and bash forward buffer, cursor and facts over OSC 7701 when `FUXX_COMPLETES_HOST=1`, the "accept from host" key is bound, the number is re-checked, and host channel tests pass with a fake host |
| M3 | Release fuxx-autosuggestions; approved 2026-11-23 (version `0.1.0`); **done 2026-11-23** (v0.1.0 on all four channels) | Homebrew tap, zsh plugin manager install, crates.io; README install section made real; `fuxx-plugin.conf` and the `fuxx-plugin-macos-*.zip` release assets (§8), installed and checked in fuxx |
| M4 | Spec format + Fig import | format settled; converter; git and a few common tools imported (declarative parts; convertible generators only); notices in place |
| M5 | Line parsing, generators and shell state | current command and word found; built-in Rust generators (git first) and declarative generators with timeout and cache; adapters send `state` (§5.9) and the core uses it |
| M6 | zsh menu | as-you-type menu in zsh drawn below the line; Tab untouched; fzf-safe |
| M7 | bash and fish menus | key-driven bash menu (blocks only while open, `sync` bounded at 50 ms); fish argument values through `complete`, only for commands fish lacks |
| M8 | Release fuxx-autocomplete | packaged like M3 |

The fuxx side is fuxx's plugin system (M11y–M11z in fuxx's roadmap). fuxx drawing the nicer menu
over the host channel is later, in both repos.

### Left to the builder

- The transport and encoding details of §5.5, the binary's home, and crate dependencies (each
  checked through Context7 first), including the keyed-hash crate for §5.7.
- The context file's record encoding, size cap and lock (§5.7).
- Ranking weights, cache TTLs, the spec file format (JSON or TOML).
- How the zsh menu is drawn (§6), and the ble.sh question.
- The exact read path for the "accept from host" key in ZLE and readline (§5.5).
- How old shell versions are obtained for the test matrix (§14).
- Packaging details for each install channel. **As built (M3, AI's calls):** the **Homebrew**
  formula (tap `fuxx-dev/homebrew-tap`, `Formula/fuxx-completes.rb`, the only committed copy) is
  rendered by `scripts/formula.sh <version>` from the release's real bytes (`--local` for the
  pre-release check: `file://` URLs to `target/dist/` and a `git archive` of HEAD). It installs
  the **prebuilt** binary from the release zip for the Mac's chip (`resource "binary"` with
  `on_arm`/`on_intel` inside it, as `brew style` asks), so no Rust toolchain is needed, and the
  three adapters from the tag's source tarball into `pkgshare` (`share/fuxx-completes/zsh`,
  `bash`, `fish`), and `THIRD_PARTY_NOTICES.md` into its `doc` folder (the licences Homebrew
  copies itself); `depends_on :macos`, `license any_of: ["MIT", "Apache-2.0"]`, no bottles. Its
  caveats print one line per shell with `HOMEBREW_PREFIX/share/fuxx-completes/…` paths that
  survive upgrades (bash's says that macOS terminals start a login shell, which reads
  `~/.bash_profile`, so it must source `~/.bashrc`); it never edits an rc file and never installs into fish's `vendor_conf.d`
  (that would turn reporting on for every fish user unasked). Its test runs `doctor`, a wrong
  command (exit 2, the usage line) and sources the zsh adapter with `zsh -f`, which must print
  nothing. Homebrew 6+ trusts a non-official tap's formula when it is installed by its full name
  (`brew install fuxx-dev/tap/fuxx-completes`), which is the line the README gives. The **fuxx
  plugin zips** are §8's. **crates.io**: §12.

## 16. Risks (recorded honestly)

- **Fig needed a funded team and still got acquired.** A full product of this kind is a lot of
  work, and it didn't survive alone.
- **inshellisense already exists** and covers more shells. Our reason to exist is the native,
  in-editor approach, ghost text with context, and host embedding (§10); if those don't hold up,
  say so.
- **Command knowledge needs ongoing upkeep.** CLIs change every release; imported specs go stale,
  and most generators must be hand-written (§11).
- **Terminals that replace the line editor** (Warp today) can't run any shell plugin. We detect
  and stay off; we can't fix it.
- **The OSC number is our own pick.** A clash is made harmless by the namespace field, but a host
  or multiplexer may still mishandle unknown sequences; hence opt-in only (§5.5).
- **`setopt shglob` and zsh's own hook helper.** Under `shglob`, zsh 5.9's `add-zle-hook-widget`
  dispatcher prints "No such widget `1:…'" at every prompt for any plugin that uses it. We keep
  the hook helpers (AGENTS.md says to use them) and revisit this in M1's coexistence work.
  **Revisited in M1:** we can't change zsh's function, and dropping the helpers would break
  other plugins' hooks; `doctor` names the cause when `shglob` is on (AI's call).
- **zsh 5.3.x leaks the adapter's pipe fds.** Close-on-exec works from zsh 5.4, so on 5.3.x the
  adapter's pipe descriptors are inherited by programs the user runs, so a core can linger, for
  example after `exec zsh` or behind a daemon started from the shell, until whatever inherited
  the pipe exits. §5.5.
- **One maintainer with AI help.** Time is the limit.
- **Start small.** Autosuggestions in zsh first; a short spec list; no feature before it's needed.
- Shell limits are real: bash and fish will never match zsh here (§6).

## 17. Open questions

1. ~~Line-delimited JSON for everyone, or a simpler encoding for shell adapters (§5.5)?~~ Answered
   (M0 plan): field-separated for shells (wire format 1); JSON deferred until an embedder needs it.
2. ~~Can ble.sh take our suggestions through its own interfaces (§6)?~~ Answered (M2 plan,
   2026-11-22; the user's decision 2026-11-23): yes, through `_ble_complete_auto_source`, an
   interface ble.sh's manual doesn't document (atuin uses it); bash 4.0+ only. We feed it.
3. JSON or TOML for specs, compiled in or loaded from disk (§5.2)?
4. Should menu pick counts persist across sessions? The context file holds only folder, exit code
   and time (§5.7), so persisting them needs the user to widen that decision first (§5.4).
5. Which commands make the first spec list beyond git (§11)?
