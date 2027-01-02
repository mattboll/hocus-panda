# Build and continuous integration

How a change is seen while it is written, how the workspace is built the
same way everywhere, and what CI checks when. The branches and the lots
are in [CLAUDE.md](../CLAUDE.md), "Workflow".

## Development loop

A change of the shell (`crates/hocus-shell`) is seen in the running
session without a package nor sudo: `scripts/dev/live.sh shell` builds that
one program (dev profile, incremental, in a target directory of its own,
`$HOCUS_LIVE_TARGET`, default `~/.cache/hocuspanda-dev/target`), asks the
session's compositor to end the one that runs and start the one just
built (`hocus msg shell restart --program PATH`), waits until `hocus msg
shell status` says it runs, and prints how long the build and the reload
took. The windows stay and the bar's space stays kept. The program given
holds for this session only: nothing is written to the configuration, the
next login runs the installed one, and so does `live.sh shell --installed`
at once. A build that does not start, or ends three times in a row within
30 s of its start, gives way to the installed program, and a notification
says so. `--no-build` reloads what is built already. The script refuses to
run when it finds no Hocuspanda session.

The session takes a program given only in developer mode, which is off by
default (#783): the shell draws the lock screen and the password dialog,
and the control socket is open to every program of the user's. Turn it on
once, in the session's configuration file
(`~/.config/hocuspanda/config.toml`), followed at once:

```toml
[developer]
live-reload = true
```

Off, `hocus msg shell restart --program PATH` is refused with these words
(and `live.sh` says them before it builds); `shell restart` alone,
`--installed` and `shell status` (its line `live-reload on|off`) are always
answered. Turned off while a program given runs, the installed one runs
again at once. The Settings have no switch for it yet: no page of theirs
has a place for it without a design choice.

The first build in that directory compiles every dependency (about ten
minutes on the maintainer's laptop, 8 cargo jobs); after a one-line change
in the shell, the build took 17 s there (16.5 s and 18.1 s, #781), and a
headless restart brings the bar back in about 0.1 s.

The Settings need none of it: `cargo run -p hocus-settings` in a terminal
of the session (one window at a time: close the installed ones first). A
compositor change (`crates/hocus-compositor`, or a crate it is built with,
`hocus-link` among them) still needs the package and a new login
([packaging/README.md](../packaging/README.md)): the compositor is the
session.

This is the one way the live session is touched during development, and
only when the maintainer asks to see a change (CLAUDE.md, "Hard rules").

## One toolchain, one lock file

- `rust-toolchain.toml` pins the exact Rust version; rustup installs it on
  the first `cargo` run, on a developer's machine and in CI alike.
  `rust-version` in `[workspace.package]` says the same to cargo, and every
  crate inherits it. Moving to a newer Rust is a commit of its own that
  changes both.
- Every build in CI runs with `--locked`: a `Cargo.lock` that does not
  match the manifests fails the build instead of being rewritten on the
  runner, so what CI tests is what the lock file says.
- Every dependency's version is declared once, in `[workspace.dependencies]`
  of the root `Cargo.toml`; the crates take them with `workspace = true`
  and add the features they need. A new dependency goes there first.
- `iced`, `iced_tiny_skia` and `iced_exwlshell` are held at exact
  versions: `iced_tiny_skia` is built from `vendor/` with a patch made on
  that version ([vendor/README.md](../vendor/README.md)), and the
  others move with it.

## What runs when

| Job | Pull request | Push to `main`, `sprint/**` | Weekly |
|---|---|---|---|
| `fmt`, `clippy`, `licenses` (cargo-deny) | yes | yes | |
| `unused-dependencies` (cargo-machete) | yes | yes | |
| `vendor` (`scripts/vendor.sh --check`) | yes | yes | |
| `docs` (`scripts/ci/docs-names.sh`): no crate nor `hocus msg` subcommand the docs name is gone | yes | yes | |
| `pr-tests`: the tests of what changed | yes | | |
| `build` and `linux (N/4)`: the whole suite | when asked (below) | yes | |
| `package`: the release build, the .deb and what it holds | | yes | |
| `smithay-debug-assertions` (`weekly.yml`) | | | yes |

The Rust caches are saved by `main` and by the sprint branches, where the
lots land; a pull request starts from its base branch's.

### Why a pull request runs only the tests of what it changes

A pull request runs the test files it changes and the unit tests of the
crates it changes (`scripts/ci/pr-tests.sh`), not the whole suite. This is
on purpose:

- The whole suite, built and run for every pull request, took 15 minutes
  and more (53 minutes when it ran in one job, #650), and a test failing
  by chance anywhere held every pull request, whatever it changed.
- Work reaches `main` through the sprint branches: an agent's lot is
  merged into `sprint/<N>` without a pull request, and **every push to a
  sprint branch runs the whole suite**, as every push to `main` does. The
  sprint's one pull request to `main` comes from a branch whose head has
  already passed everything. The whole suite is therefore the gate of
  what is merged; the pull request's selection is a fast first answer,
  not the only one.
- When the selection would not be enough, the pull request runs
  everything, as `main` does (built once, in four jobs): when it changes a
  test harness (`tests/common`, `tests/levels`, `tests/fakes`),
  `Cargo.lock`, the workspace's `Cargo.toml`, `rust-toolchain.toml` or
  nextest's configuration, or carries the label `full-tests`. A line
  `Tests: NAME, NAME` in its description adds test files.

A fix outside a sprint (one branch, one pull request to `main`) is the one
case where the whole suite first runs after the merge: give it the
`full-tests` label when it touches more than its own tests show.

### A test that fails by chance

CI's profile (`[profile.ci]` in `.config/nextest.toml`) runs every test
whatever fails before it (`fail-fast = false`): one failure used to stop
its shard, and the next run found the next one. It retries a failed
test once (`retries = 1`), so that no pull request waits on a chance
failure; but a test that passes at its second try has failed once, and
nextest reports it FLAKY in the run's log. A suite that hides it gets worse
without anyone seeing, so:

- A test reported FLAKY in a run's log, or that fails on `main` or a sprint
  branch and passes when run again, **is flaky**, whatever the reason looks like. It gets an issue the same
  day, with the run's link and what the test said.
- While the issue is open the test is quarantined: a line of
  `default-filter` in the CI profile, with the issue's number. The default
  profile still runs it locally.
- The fix says what made it fail by chance (what it waited for, in what
  order, on what clock) and takes it out of quarantine; it passes
  `scripts/dev/stress.sh` first (below). "It passed again" closes
  nothing.

**Once a week**, not before each pull request, a timer runs
`~/github/hocus-panda-tools/weekly-stress hocus-panda`: every test file
changed in the last 7 days, 20 times in a row under load, and lists the
tests CI's runs of those 7 days reported FLAKY; its report is in
`~/.local/state/hocus-panda/weekly-stress/`. Each test it names gets an
issue and the quarantine above. Local runs before a pull request did not keep
CI green (28 failed runs from 2026-11-20 to 11-27, on tests stressed
here first), and cost a third of the agents' build time.

**By hand**, to reproduce a chance failure or to show that its fix holds,
`scripts/dev/stress.sh` runs the tests a nextest filter
selects 20 times in a row (`-n` for more), on two cores (`-c 0-1`) beside
two busy loops pinned on the same cores (`-l`), four at a time as on CI
(`-j`), without retries, and stops at the first failure, which it prints.
It builds first, unloaded (the tests and `cargo programs`), and stops its
busy loops by their PIDs however it ends. Name the test with the others of
its file beside it to load the machine as the suite does. A test of sound
runs with `-r`: without real-time priority, as on CI's runners (an account
in the `audio` group has it, and the tests' PipeWire then runs its graph
where no busy loop delays it: #1044 failed on CI and never here):

```sh
scripts/dev/stress.sh 'test(=today::a_line_opens_its_call_else_the_calendar_on_its_event_and_more_the_calendar)'
scripts/dev/stress.sh -n 40 'package(hocus-compositor) & test(/^today::/)'
scripts/dev/stress.sh -r -l 3 'test(/^voice::the_call_hears/)'
```

A test the fix of a chance failure touches passes it before and after in
the pull request's description: the failure it showed (when it shows
one), then its 20 runs.

A laptop with many cores hides what CI's four shared ones show. To see a
chance failure before CI does, run on few CPUs: the suite as CI runs it
(`NEXTEST_TEST_THREADS=4 taskset -c 0-3 cargo nextest run --workspace
--profile ci`), or one file's tests harder than CI does
(`NEXTEST_TEST_THREADS=8 taskset -c 0-1 cargo nextest run --profile ci
--stress-count 8 -E 'test(/^today::/)'`). A test that fails there and
nowhere else often shows a race of the program's, not of the test: the
shell started slowly reads its day before its bar has a size, say (#769).

What made tests fail by chance so far, to look for first:

- **A fixed wait, then a look**: `wait(hp, 2 s)` before reading what
  another program drew. Wait for what is looked at instead
  (`Headless::dispatch_until`, `drawn_layers`, `at_rest`), and fail when
  it never comes.
- **A count read too late**: "one more commit than now" read after the
  thing that draws was asked for; the commit came in between, and the
  wait runs to its end. Read the count first.
- **A line of a program's log that is not always written**: a line said
  only when a state changes is never said when it started that way. Wait
  on the compositor's state where there is one; else on a line said every
  time.
- **Two things that come in either order**, looked at in one go after the
  first came.
- **The machine**: its uptime (an agent cannot be backdated before boot:
  hold the compositor's clock and step it, `Headless::step`), its time
  zone and language (the tests and every program they start get `TZ=UTC`
  and `LANG=C.UTF-8` from `.cargo/config.toml`; a test of another
  language gives it to the program it starts), its minute (a program
  showing the real time draws when it changes, whenever the test runs:
  `common::clear_of_the_minute`), its speed (times measured on the wall
  clock: hold the clock).
- **A whole wait spent to see that nothing comes**: read what is shown
  once the shell rests instead.

A test never passes without testing: it fails, saying what it needs, when
a program it runs is missing (`common::missing`), ours (`cargo programs`)
or the system's (D-Bus, PipeWire and its tools, ffmpeg, Mesa's software
GLES and Vulkan drivers: CI installs them). The six tests of what CI does
not install (Xwayland, kitty, foot, AT-SPI's launcher and Python binding)
are left out of CI's profile by name.

### The package

`package` builds what the maintainer installs: the release build of the
four programs with `--locked`, the .deb (`packaging/deb/build.sh`), and
`packaging/deb/check.sh`, which fails when the package holds other files
than [packaging/README.md](../packaging/README.md) lists. The .deb is kept
as the run's artifact for a week.

### smithay's debug assertions

`Cargo.toml` builds smithay without its debug assertions, because a client
can trip some of them and end a debug session. Once a week, on `main`,
`weekly.yml` runs the whole suite with them on (through cargo's
configuration file: a profile's per-package settings cannot be set by an
environment variable): what they say of the compositor's own use of
smithay is read then, and a failure there is an issue to open, not a
broken build.

### Ignored advisories

Each advisory ignored in `deny.toml` has an owner, the day it was ignored
and a day to look at it again. On that day the line goes, or the date is
pushed with a reason.
