# Chore: an idle core goes to sleep (design, 2026-12-12)

A short design for a small change. Approved by the user on 2026-12-12 ("cool").

## Intent and why

Every zsh or bash shell keeps one `fuxx-completes serve` alive for as long as the shell lives
(§5.5). The user saw eight of them in Activity Monitor and asked that a shell idle for about
10 minutes stop its core. Each core is small (about 0.6–1.1 MB), so this is about a tidy process
list and not holding processes for shells nobody types in, most of all shells that run an AI agent
for hours. Measured 2026-12-12 on the user's Mac: a fresh core answers `ready` in 2–5 ms and has
history loaded within about 55 ms, so waking it is cheap.

## Goals, non-goals, anti-goals

- **Goal:** a core that has heard nothing from its shell for 10 minutes exits; the shell wakes a
  new one the next time it is used, and ghost text works as before.
- **Non-goal:** a shared per-user daemon (still deferred, §5.5); a Settings item for the time;
  fish (it keeps no core); host mode (no core is started).
- **Anti-goals:** a sleeping core must never turn ghost text off for good (today a core that exits
  leaves the adapter `off`); waking must never block a keystroke (hard rule 6); no timer runs in the
  shell.

## Approaches

1. **The core keeps the clock (chosen).** The serve loop already waits with a deadline for the
   pushed list (M1c); an idle deadline joins it. Works the same for zsh and bash, and nothing in
   the shell keeps a timer.
2. **A timer in the shell.** zsh could use `sched`, but bash has no handler to run one; rejected.
3. **One shared server for all shells.** Already deferred in §5.5 (start, stop, stale sockets;
   bash can't open a socket); rejected.

## The design

- **Opt-in from the adapter (AI's call).** After `hello`, the adapter sends `idlecfg <seconds>`
  (0 = never). A core that never gets it never sleeps, so an older adapter paired with a newer core
  keeps today's behaviour; an older core ignores the unknown kind. Both adapters send 600.
  Tests send 1.
- **The core:** with an idle time set, when no line has arrived for that long it writes `idle` (no
  fields) and exits, like `bye`. Any line from the adapter, decodable or not, restarts the clock.
  The time counts from the last line read, not from the last answer.
- **zsh:** on `idle`, the adapter stops its side (the core is gone, never signalled) and goes to a
  new state `asleep` (not `off`). It starts a new core at the next prompt, or at the next key that
  would ask for a suggestion, and that key's request follows straight after (as at the first
  prompt today, requests may follow `hello` before `ready`); its answer may be empty while history
  loads, and the next key shows the ghost text. An EOF without `idle` is still a crash
  (`off`, `exited`).
- **bash:** lines are read only at a prompt or an explicit key, so an `idle` is seen there; the
  adapter goes `asleep` and starts a new core at once if it is at a prompt; at an explicit key it
  starts one and that key does nothing (no `sync` wait on a core that isn't ready).
- **The status line** (`fuxx-completes doctor` facts and the adapters' `state=`) can read `asleep`.
- **Wire format:** two kinds added without a version bump (unknown kinds are ignored, as with
  `prev` and `listcfg`): `idlecfg` (adapter → core) and `idle` (core → adapter).

## Left to the builder

Names of the internal state and functions; the exact test harness for the 1-second idle; how bash
restarts within its prompt hook.
