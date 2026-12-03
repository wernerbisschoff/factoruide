# Agent notes for this fork

Upstream's `ARCHITECTURE.md` says how the planner is built. This file says how to change it here
without breaking the guides, and what has already been measured so nobody re-measures it.

The repo is a fork of `brouznouf/factoruide`, used to optimise the planner's plans on WoW Forever
data. The `origin` remote is upstream; `fork` is ours. Read `CHANGELOG.md` and `crates/fg-route/src/params.rs`
before touching behaviour: nearly every knob is a parameter with a doc comment.

## The loop

Every change to the planner or the data goes through these, cheapest first, and the numbers are the
point of the repo: a green test suite says nothing about whether the guides got better.

| Step | Command | What it answers |
| --- | --- | --- |
| 1 | `mise run verify:quick` | fmt, clippy (all targets), the crate tests, the addon suite. Minutes. |
| 2 | `mise run routes base`, then after the edit `mise run routes` | Did the guides move, step by step? |
| 3 | `mise run measure run <label> --to-level 25`, then `mise run measure compare <a> <b>` | Are the plans better or worse? Paired, same seeds, with a standard error. |
| 4 | `mise run bench:route -- 25 3` | Plan totals and wall time for whole generations. |
| 5 | `mise run check` | The pre-push run: release tests, frontend build and tests, cargo deny, stylua, shellcheck. |

`scripts/route-compare.sh` and `scripts/measure.sh` take their shape from the environment:
`FG_PANEL="edition:race:class ..."` with `FG_TO_LEVEL` for the first, `FG_EDITION`,
`FG_STARTS="race:class ..."`, `FG_SEEDS` for the second. Both are deterministic: the search is
seeded, so two runs of the same build give the same plan.

## What has been measured (do not redo)

Speed, planner, real Forever data (`skyborne_horde hunter` 1 to 25):

- A terrain tile's crossings out of its gates are cached (`terrain/gates.rs`, `Crossings`): 5.11 s to
  4.42 s for 10 000 tries, same route. See `crates/fg-route/benches/search.rs` for the harness.
- `eval_window` 150 to 30 (`params.rs`): single thread 3.90 s to 3.42 s, eight threads 5.09 s to
  4.45 s, plans unchanged within the seed spread.
- The race's short improvement is half the generation (`qualify_min_tries`): 30 000 to 15 000 tries
  a candidate, 27.7 s to 25.7 s for a 1-25 plan, every run of the five faster (separated), plan totals
  over seeds 42/43/44 unchanged within the seed spread (15h27.3 to 15h28.7). Compare with
  `mise run ab -- <old binary> <new binary> --effort 1`; the per-stop term never passes the floor
  below 1800 stops, so on a leveling guide that floor is the whole race.
- Rejected, all measured: a memo for the training check, a memo for the taxi `nearest` scan, a memo
  for `World::bridge` (4 of 106 calls repeat), weighted and bound-seeded A*, a larger memo cap, a
  shared trip store across race threads, swap polish at the end (0.8 % better routes for twice the
  wall), a thread count other than the default 8 (12 threads is 7.7 % slower, 6 threads 4.5 % slower,
  both separated, on 16 cores), and reusing a mutant's parent route to build it (`race.rs` caches the
  parent's stops, `construct.rs` resumes `greedy_zones` from the state before the detour's zone
  change): the plan changed because the construction's state is not the stops replayed, so the
  resume is not the same construction.
- Profile-guided optimisation is not available on this toolchain: `-Cprofile-generate` fails to
  build even `vcpkg` with E0463, "can't find crate for `profiler_builtins`".
- Race mutants are 224 of the 256 constructions a plan makes (`race_mutants`), and `race_mutants=0`
  is 11.5 % faster for plans 1.2 % worse (15h13 to 15h24): they earn their share.

Quality, same data:

- More search keeps paying: 10 000 tries to 40 000 tries is 2.3 % better plans (five seeds, better on
  all five), so speed buys quality. `--effort` is the knob, and effort 0 (construction only) is
  16 hours against 15 for effort 1.
- Annealing (`anneal`), late acceptance (`lahc`) and other `alns` probabilities were all inside or
  below the seed spread. Do not reach for them without `measure.sh` on at least five seeds.
- Annealing (`anneal`), late acceptance (`lahc`) and other `alns` probabilities were all inside or
  below the seed spread. Do not reach for them without `measure.sh` on at least five seeds.
- A group's fair-share weight (`group_sync_weight`) works but its price swings with the plan: at
  five seeds and effort 1, weight 2 is free (+0.2 % and -0.9 % on a two and a three level window),
  weight 5 halves the time spent apart for +2.8 % on the three level window and +21.7 % on the two
  level one, and weight 10 adds nothing over 5.
- A mate's walk to the group's first stop is small, so do not reorder the route for it: with a
  25/26 pair, 12 minutes against the character's 6 at effort 1, and 7 against 6 for a mate parked
  in another zone at effort 0.

## Rules the code enforces

- `construction = Greedy` is the only construction that plans dungeon runs (`regions.rs` never calls
  `dungeon_ready`, and a forced dungeon is dropped without a note). The app's default is greedy; keep
  it that way unless the region planner learns dungeons.
- Guide output is the product. A changed step order or time is a reviewable change, not a regression:
  judge `mise run routes` output, do not wave it through.
- A quest's data fixes go in `overrides/` (`overrides/database/<edition>/*.toml` is read by a
  database builder that is not in this repo, so a fix needs the unpacked `data/<edition>.sqlite` to
  be tested, then written back as TOML for whoever builds the database).
- The planner's own data problems are found by `fg audit`, which fails on anything not listed in
  `overrides/audit.toml`.

## Scratch code

Harnesses that are not for upstream live in `crates/*/examples/` and `.scratch/`; both are excluded in
`.git/info/exclude`. They still have to compile and pass clippy, because `verify:quick` lints every
target. Measured numbers and their conclusions belong in this file, not in the scratch code.

## Machine

Windows without an admin account: no MSVC, no `samply` (it needs elevation). The build uses the GNU
host (`rustup override set 1.99.0-x86_64-pc-windows-gnu` per worktree) with mingw64 on `PATH` and
`CC=x86_64-w64-mingw32-gcc`, both from `.mise.local.toml`. Python is `uv run --python 3.12 python`
(bare `python` is the Windows Store alias). Never point a build at a path containing a space: winres
and gcc both break on it.

Parallel work uses worktrees (`git worktree add ../fg-<topic> -b <branch>`), each with its own
`rustup override`. `.scratch/BRANCHES.md` lists the branches and what each one carries.

mise runs a task's `run` line without a shell: `${VAR:-default}` stays literal, and arguments given
after the task name are appended to the line (a bench task therefore ends with `--`). Anything with
a conditional belongs in `scripts/*.sh`, which the task calls as `sh scripts/x.sh`.
