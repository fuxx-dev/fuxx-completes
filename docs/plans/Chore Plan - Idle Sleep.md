# Idle Sleep Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans (the user's build mode: built
> in the session, one whole-branch review at the end). Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** a `fuxx-completes serve` that hears nothing from its shell for 10 minutes says `idle` and
exits; zsh and bash mark it `asleep` and start a new core the next time they're used.

**Architecture:** the adapter opts in with `idlecfg <seconds>` after `hello`; the serve loop keeps
an idle deadline next to the list deadline and, when it passes, writes `idle` and returns. The
adapters treat `idle` as sleep (not a crash) and restart through their existing `_fuxx_as_start`.

**Tech Stack:** Rust (core crate `fuxx-completes-core`, binary `fuxx-completes`), zsh and bash
adapters, pty tests in `cli/tests/`.

**Spec:** `docs/superpowers/specs/2026-12-12-idle-sleep-design.md`

## Global Constraints

- Branch `chore/idle-sleep`; commit, push and release only on the user's word.
- Idle time the adapters send: **600** seconds. `0` = never sleep. A core with no `idlecfg` never sleeps.
- Wire kinds added without a version bump: `idlecfg` (adapter → core, one field: seconds, u64) and
  `idle` (core → adapter, no fields).
- A keystroke never waits on the core (hard rule 6); nothing in the shell keeps a timer.
- An EOF without `idle` stays a crash: `off`, why `exited`.
- New state value: `asleep`. A sleeping core's pid is cleared and never signalled.
- Gate per task: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all --check`. At the end also `scripts/test-zsh-matrix.sh` and `scripts/test-bash-matrix.sh`.

## Review Focus

1. A command that runs longer than the idle time (the agent-tab case): at the next prompt the shell
   must wake the core **before** sending that command's `ran`/`prev`, so the report isn't lost.
   Tested in Task 2 (`a_long_command_wakes_the_core_and_its_report_arrives`) and Task 3.
2. The key that wakes a sleeping zsh must never wait, and ghost text must be back by the next key.
   Tested in Task 2 (`an_idle_core_sleeps_and_typing_wakes_it`).
3. A request in flight when the core says `idle` must not leave the in-flight slot stuck (which would
   silence every later key). Covered by `_fuxx_as_stop` clearing it; asserted in Task 2's tests by
   ghost text returning.
4. A plain crash (EOF, no `idle`) must still end `off` and never restart in a loop: the existing
   `core_killed_mid_session_goes_quiet` / `core_death_goes_quiet` must still pass unchanged.
5. Shell exit while asleep must not `kill` a stale pid: `_FUXX_AS_PID` is empty after sleep
   (asserted in Task 2).

---

### Task 1: The core sleeps when told

**Files:**
- Modify: `core/src/protocol.rs` (Request, Response, decode/encode both ways, tests)
- Modify: `cli/src/serve.rs` (idle deadline, tests)
- Modify: `cli/src/session.rs` (`handle`: the new request kind answers `None`; serve intercepts it first)

**Interfaces:**
- Produces: `Request::IdleConfig { after: std::time::Duration }` (`Duration::ZERO` = never),
  wire `idlecfg<US><secs>`; `Response::Idle`, wire `idle`.

- [ ] **Step 1: Write failing tests** in `core/src/protocol.rs` tests:
  `idlecfg_round_trips` (`idlecfg\x1f600` ⇄ `IdleConfig { after: 600 s }`),
  `idlecfg_rejects_bad_fields` (`idlecfg\x1fx` and `idlecfg` with no field are `Malformed`),
  `idle_response_round_trips` (`encode_response(&Response::Idle)` == `b"idle\n"`, and decodes back).
  In `cli/src/serve.rs` tests (input through a pipe that stays open, e.g. an `mpsc`-backed reader,
  since `Cursor` hits EOF at once):
  `idle_after_the_configured_time_says_idle_and_exits` (hello, `idlecfg 1`, then nothing: within
  2.5 s output is `ready\x1f1\nidle\n` and `serve_with` returned `Ok`),
  `a_line_restarts_the_idle_clock` (`idlecfg 1`, a `suggest` at 0.7 s: no `idle` before 1.6 s),
  `without_idlecfg_it_never_says_idle` (nothing for 1.5 s: no `idle`, still running),
  `idlecfg_zero_never_sleeps`.
- [ ] **Step 2: Run** `cargo test -p fuxx-completes-core protocol` and `cargo test -p fuxx-completes --lib serve` → the new tests fail to compile/FAIL.
- [ ] **Step 3: Implement.** Protocol: decode/encode as above. Serve loop: keep `idle_after: Option<Duration>`
  and `last_line: Instant` (updated for every line received, decodable or not); intercept
  `Request::IdleConfig` in the loop (like `Bye`; zero → `None`) and pass nothing to the session for it;
  wait until the earlier of `session.next_deadline()` and `last_line + idle_after`; when the idle
  deadline is the one that passed, `send(Response::Idle)` and return `Ok(())`.
- [ ] **Step 4: Run** the tests above → PASS; then the per-task gate.
- [ ] **Step 5: Commit** `core: an idle core says idle and exits when the adapter asks (idlecfg)`.

### Task 2: zsh sleeps and wakes

**Files:**
- Modify: `adapters/zsh/fuxx-autosuggestions.plugin.zsh` (init vars ~45–77, `_fuxx_as_start` ~167–233,
  `_fuxx_as_on_response` ~337, `_fuxx_as_request` ~300, `_fuxx_as_precmd` ~905–928)
- Test: `cli/tests/zsh_adapter.rs`

**Interfaces:**
- Consumes: wire `idlecfg`, `idle` (Task 1).
- Produces: `_FUXX_AS_IDLE_SECS` (global, default `600`; tests set it in `rc_after`); state `asleep`.

- [ ] **Step 1: Write failing tests:**
  `sends_idlecfg_after_hello` (wire log: `hello…\nidlecfg\x1f600\n` before the first `suggest`; update
  `sends_hello_then_one_suggest_in_flight`'s exact expected wire to include that line);
  `an_idle_core_sleeps_and_typing_wakes_it` (`_FUXX_AS_IDLE_SECS=1`, git history: ghost text works,
  wait until the core pid is gone (≤ 3 s), `$_FUXX_AS_STATE` reads `asleep` and `$_FUXX_AS_PID` is
  empty, no text on screen; then type `git p` and the ghost `ush origin main` appears (via
  `wait_state`) with a **new** core pid);
  `a_long_command_wakes_the_core_and_its_report_arrives` (`_FUXX_AS_IDLE_SECS=1`, wire-log core
  script that logs each core's lines; `z.run("sleep 2; echo marker")`: the second core's wire holds
  `hello`, then `ran`/`prev` for the long command, in that order);
  the existing `core_killed_mid_session_goes_quiet` stays unchanged and passing.
- [ ] **Step 2: Run** `cargo test -p fuxx-completes --test zsh_adapter` (the new names) → FAIL.
- [ ] **Step 3: Implement.** After `hello` (and before `listcfg`) send `idlecfg $_FUXX_AS_IDLE_SECS`
  (a failed write stops the core like the others). In `_fuxx_as_on_response`, `idle)` →
  `_fuxx_as_stop gone` then `_FUXX_AS_STATE=asleep`, `_FUXX_AS_WHY=''`. In `_fuxx_as_precmd`, an
  `asleep` state calls `_fuxx_as_start` and, unlike the first start, **goes on** to the report code.
  In the request path, `asleep` → `_fuxx_as_start`, then the request is sent as usual if the start
  left the state `on`. The coexistence check treats `asleep` like `on` minus the kill. Host mode
  never sends `idlecfg`.
- [ ] **Step 4: Run** the zsh tests → PASS; per-task gate.
- [ ] **Step 5: Commit** `zsh: a sleeping core is started again at the next prompt or key`.

### Task 3: bash sleeps and wakes, and the docs

**Files:**
- Modify: `adapters/bash/fuxx-autosuggestions.bash` (`_fuxx_as_start` ~150–221, `_fuxx_as_got`/
  `_fuxx_as_drain` ~291–327, `_fuxx_as_sync_suggest` ~346–392, `_fuxx_as_prompt_work` ~556–600)
- Test: `cli/tests/bash_adapter.rs`
- Modify: `docs/design.md` §5.5 (table rows for `idlecfg` and `idle`; the zsh and bash paragraphs:
  sleep and wake), `docs/roadmap.md` (Progress log entry), the adapters' READMEs only if they list states.

**Interfaces:**
- Consumes: wire (Task 1); the state name `asleep` and `_FUXX_AS_IDLE_SECS` (Task 2's names, same in bash).

- [ ] **Step 1: Write failing tests:** `sends_idlecfg_after_hello` (wire);
  `an_idle_core_sleeps_and_the_next_prompt_wakes_it` (`_FUXX_AS_IDLE_SECS=1`: after the core exits,
  the next prompt shows state `on` with a new core pid, nothing printed); `a_long_command_still_reports`
  (`sleep 2; echo marker` → the new core's wire has `hello` then the report);
  `an_explicit_key_on_a_sleeping_core_does_nothing_and_never_waits` (→ at the end of a line while
  asleep: no insert, returns well under 50 ms, core started). `core_death_goes_quiet` unchanged.
- [ ] **Step 2: Run** `cargo test -p fuxx-completes --test bash_adapter` → the new tests FAIL.
- [ ] **Step 3: Implement.** Send `idlecfg` after `hello`. Where lines are read, `idle` →
  `_fuxx_as_stop gone`, state `asleep`. At the prompt, an `asleep` state starts a core before the
  reports go out; at an explicit key, `asleep` starts one and returns without a `sync` wait.
- [ ] **Step 4: Run** the bash tests → PASS; write the docs; per-task gate.
- [ ] **Step 5: Commit** `bash: sleep and wake; design §5.5 and the roadmap`.

### After the tasks

- [ ] `scripts/test-zsh-matrix.sh` and `scripts/test-bash-matrix.sh` → `matrix: all passed`.
- [ ] One whole-branch review on the most capable model; one fix wave; matrices again.
- [ ] Hand check by the user in fuxx (a shell left 10 minutes, then typing): their word, not mine.
- [ ] Ask the user before merging to `main`, pushing, or releasing 0.1.2.
