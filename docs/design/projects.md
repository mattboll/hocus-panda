# Project desktops — specification (#789, draft for review)

Status: draft, not approved. The mockup is the "Bureaux projet" design
canvas (<https://claude.ai/artifact/8cocKvgYxdwBufi8qZK9yQ>; sources in
the maintainer's `hocus-panda-tools/mockups/s20-projects`), boards 1 to 5
and 3b. Its notes list the small choices made for it and the open
questions (§13 here); nothing is built before they are answered and the
canvas approved.

One space per project: a desktop that has a name and a folder. Its
windows stay open while the user is elsewhere; closing the project saves
them, with what makes them useful again (a terminal's folder, a
browser's tabs, an agent's conversation), and opening it brings them
back. It builds on the desktops (windows.md §12), the overview (§12b) and
the last session's restore (§14, `session/restore.rs`).

Decided with the maintainer (2026-11-13):

- A desktop becomes a project from the overview ("En faire un projet":
  a name, a folder) and from the launcher ("projet hocus" opens or
  creates the project; recent git folders are suggested).
- Leaving a project for another keeps its windows open: it is a live
  desktop to come back to at once. Saving and bringing back happen when
  the user closes the project, and at log out and log in.
- Coming back: the applications in their places, the terminals in the
  project's folder, the browsers' tabs (read from the Firefox and
  Chromium windows on the project's desktop, reopened as addresses in a
  new window, no extension), and the agents' sessions (a terminal in the
  folder resuming the agent's last conversation, `claude --resume ID`),
  each in its place. The agents' ids and folders come from the hooks
  Hocuspanda already receives (`hocus agent-hook`, docs/agents.md).

## 1. What a project is

- **A name and a folder**, given to one desktop of one screen. The name:
  1 to 40 characters, unique among the projects (case and accents
  ignored). The folder: an absolute path to a directory; it need not be
  a git repository.
- **Its monogram**: two capitals from the name, the first letters of its
  first two words (split at `-`, `_`, `.`, spaces: `hocus-site` is HS),
  else its first two letters (`blog` is BL). Two projects with the same
  monogram keep it; the name tells them apart where there is room.
- **Open**: the project is a desktop. Everything on that desktop belongs
  to it, and only that: a window sent there joins it, a window sent away
  leaves it, a window "on all desktops" (#723) never belongs to one.
  Switching desktops changes nothing; its windows go on running.
- **Closed**: its windows are closed and saved (§6); it has no desktop.
  It is listed in the launcher and comes back when opened.
- A desktop is one project at most, a project one desktop at most.
- **Its name is the desktop's** while it is open: the bar's tiles and
  their list, Alt+Tab's other desktops' suffix (`Firefox · hocus-site`),
  the overview's label and screen readers say it instead of
  `[desktops] names` (6.14). Closed, the desktop is again "Bureau N" or
  its name from the file.
- **Its screen**: a project lives on the screen its desktop is on. That
  screen unplugged, its windows move as windows.md §12 moves them and the
  project goes with them, onto the desktop they land on, unless that one
  is a project already (then the project stays waiting for its screen
  with its windows, as they do). The screen back, it goes back with
  them.
- **The screens linked** (#947, windows.md §12, the default): a project
  is a desktop number on every screen. Its windows are those on desktop
  N of any screen, its name names desktop N on every screen, its pill
  and its monogram show on every screen's dots and row. Its list (from
  any row's tile) and its card (from any screen's thumbnail, or the
  launcher when closed) group its windows by screen, the bar's (the
  card's) screen first, each group under that screen's 6.9 name in
  capitals ("ÉCRAN DU PORTABLE", 10.5 px, 700, `text.faint`), none for
  a screen with no window there, its count every screen's together; the
  list then has no line saying which screen. Made from one
  screen's thumbnail, desktop N of every screen is the project; closing
  saves each window with its screen, reopening puts each back on its own
  (a screen missing then: the launcher's screen, on the same desktop);
  "the current one when empty" (§7) means empty on every screen.
  Unlinked, a project that spanned the screens stays on the screen
  holding most of its windows (ties: the primary), the others' windows
  staying open and leaving it. Linked with two projects on one number,
  the one of the screen under the pointer keeps it, the others staying
  on their screen alone until they close (`reach = "own-screen"` in the
  file).
- **A desktop taken out** (`[desktops] count`, the Settings' `desktop-remove`):
  the project goes with its windows to the desktop they go to, unless
  that one is a project: then it is closed first, as by its menu (§5),
  the Settings' question saying so.

## 2. Making a project

The form, the card and the confirmation are drawn at the text size
(`[appearance] text-scale`, 80 to 150 %, settings.md 6.2, #942), under their thumbnail or centred, inside the screen.

### 2.1 From the overview (board 1)

- Under the thumbnail the pointer rests on, of a desktop that is not a
  project, a button "En faire un projet" / "Make it a project" (26 px
  high, the accent's rim and tint, a folder-plus icon), in place of
  nothing: the number's line stays. On a project's thumbnail the label
  says its monogram, "1 · hocus-panda", its folder, and what it holds
  ("3 fenêtres · 7 onglets · 1 agent"); a click on its name opens its
  card (§4).
- The button opens a form under the thumbnail (400 px, the popovers'
  glass): "Faire du bureau 2 un projet", one line saying its windows stay
  where they are, then:
  - **Nom**: the shell's text field (#763), filled with the chosen
    folder's last part and following the folder until the user types in
    it.
  - **Dossier**, its recent git repositories (§2.3), one 42 px row each
    (folder icon, name, path in Martian Mono, when on the right); the
    first is chosen. "Choisir un autre dossier…" asks the desktop
    portal's file chooser for a directory on the bus given with
    `--session-bus` (as the capture's editor does), else turns into a
    field for a path.
  - "Annuler" and "Créer le projet". `Enter` creates, `Esc` cancels.
- Errors under the field: "Un projet s'appelle déjà « hocus-site »." /
  "A project is already named "hocus-site"."; "Ce dossier n'existe
  pas." / "This folder does not exist.".
- Created: the label changes at once, the bar's dot gets the monogram,
  and a toast says "Le bureau 2 est le projet « hocus-site »" / "Desktop 2
  is the project "hocus-site"". The overview stays open.
- By the keyboard: `Tab` reaches the button of the shown desktop's
  thumbnail after the windows (§12b's selection), `Enter` opens the form.

### 2.2 From the launcher (board 2)

- The field's first word `projet` or `project` (accents and case
  ignored), then a space, lists only projects and folders (5.7's `:`
  does the same for emoji): no application, no web row.
- **PROJETS**: the projects whose name contains the rest (all of them
  when it is empty), the open ones first, then the closed by when they
  were closed, newest first. A row (81 px, 5.2's card): the monogram on
  a 51 px badge (the accent's gradient when open, grey when closed), the
  name, a pill "ouvert" / "fermé", and a line: its folder, "sur le
  bureau 1" or "fermé hier à 18:40", and what it holds ("Firefox (9
  onglets), 2 terminaux, Claude Code"). The hint: "Entrée y va" /
  "Enter goes there" (open), "Entrée le rouvre" / "Enter reopens it"
  (closed). `→` on a closed one shows its card (§4).
- **DÉPÔTS GIT RÉCENTS**: the recent repositories (§2.3) whose folder's
  name contains the rest and that no project has, three at most: "Créer
  le projet « hocus-cli »", the path and "dernier commit il y a 2 h";
  hint "Entrée le crée".
- Nothing matches: "Aucun projet ni dépôt git pour « … »." / "No project
  or git repository for "…"."
- `Enter` on an open project goes to its desktop (as a tile's click);
  on a closed one, reopens it (§7); on a folder, makes a project of it
  on the desktop §7 chooses, and goes there. The launcher closes.

### 2.3 Recent git repositories

Found off the loop, by a thread of the shell's, as the launcher or the
form opens, again only when the last look is a minute old:

1. the folders the terminals on that desktop are in (the form only),
   "ses terminaux y sont" / "its terminals are there";
2. the folders the agents' hooks named in the last 30 days (§8.1), kept
   in `$XDG_STATE_HOME/hocuspanda/folders` (one line each: the path, the
   last time, wall clock), 200 at most;
3. the directories holding a `.git` under `$HOME` two levels down, and
   three levels under `~/github`, `~/gitlab`, `~/src`, `~/code`,
   `~/projects`, `~/dev`, `~/work`, `~/git`: no symbolic link followed,
   no hidden directory, `node_modules` or `target` entered, 4000
   directories at most.

Each is a repository's top (the folder holding `.git`, a file for a
worktree); sorted by the newest of `.git/logs/HEAD` and `.git/index`
(a worktree's own in the main repository's `.git/worktrees/`), which is
"when" ("dernier commit il y a 2 h": from that time, wall clock). A
project's folder is not listed.

## 3. On a project (boards 3, 3b)

- **The mini form's dots** (§5 of bar.md): a project's dot carries its
  monogram, Manrope 800 at 7.5 px, `#0B1020` on the accent (the current
  desktop), `text` on the others. Nothing else changes in the mini form.
- **The full form**: over the tiles, a line for the project shown on
  that screen: a 14 px folder in the accent's text colour, its name (13
  px, 700), under it its folder (Martian Mono 10.5 px, `text.faint`, cut
  with "…" at its start). Its height is kept on a desktop that is not a
  project, so that nothing moves as desktops switch. A project's tile
  carries its monogram at its bottom right (7 px, 800, on the accent in
  the current tile, on `rgba(14,17,28,0.85)` in the others). With several
  screens' rows (8.4) only the bar's own screen has the line.
- **Switching**: the dots at the top of the screen (windows.md §12) have
  under them, 10 px down, the project arrived on: a pill (30 px,
  `rgba(14,17,28,0.88)`, the bar's rim), its monogram, its name (13.5 px,
  700), its folder (12 px, `text.faint`); it fades with the dots. None
  for a desktop that is not a project.
- **The list** of a project's tile or dot (3.9b) is 300 px wide (240 for
  the others): its monogram, its name and "3 fenêtres" on the first line,
  its folder under it, its rows (each window's icon and title, and on
  the right what it adds: "7 onglets", the terminal's folder, "agent au
  travail"), then a divider and "Fermer le projet…" (§5).
- **Screen readers**: "Bureau 2, projet hocus-site, 3 fenêtres" /
  "Desktop 2, project hocus-site, 3 windows".

## 4. What a project holds (board 5)

One card, the same in three places: under a project's thumbnail in the
overview (a click on its name), for a closed project in the launcher
(`→` on its row), and summed up in the closing's confirmation (§5). Open,
it says what is there now; closed, what will come back.

- Its monogram, name, a pill ("ouvert · bureau 1" / "fermé"), its folder,
  since when it is open or when it was closed.
- **FENÊTRES**: a sketch of the desktop (the bar's tiles' drawing, 160
  × 100), and each window: its icon, title, where it is ("moitié
  gauche", "plein écran", "flottante").
- **TERMINAUX**: each terminal window's folder, its program.
- **ONGLETS · FIREFOX · 7** (one section a browser window): each tab's
  title and host, four, then "3 de plus".
- **AGENTS**: each agent's panda in its state, its tool, its
  conversation's first prompt (the hook's `UserPromptSubmit`, the first
  of its session, cut at 60 characters), and, closed, the command that
  will resume it.
- **TÂCHES · N** (#1016, spec #1003 §4.2): the project's tasks not
  ticked (those with its label), in the user's order, the "En cours"
  column's first when that column is set; N is their count, and the
  section is hidden when N is 0. Four rows, then "N de plus" / "Moins",
  as the tabs. A row is its title on one line, cut with an ellipsis, and,
  when an agent works on it, the agent's panda (20 px) and "Claude · au
  travail" in its mood's colour, as the task's line says it; no check
  box, no due date. A click on the panda goes to the agent's window, as
  the task line's panda does; on the title, the tasks' popover opens on
  that task, its detail open. A closed project's card shows its tasks
  too; the closing's confirmation (§5) does not change.
- "Les fenêtres privées ne sont jamais lues ni gardées." / "Private
  windows are never read nor kept."
- "Fermer le projet…" (open) or "Rouvrir" (closed).

The shell gets, for the card, the titles and the hosts of the tabs, never
their whole addresses (§10).

## 5. Closing a project (board 4)

- **Where**: "Fermer le projet…" in its list in the bar and on its card
  (§4); `project-close NAME` on the control socket (what the shell
  sends, and the tests).
- **The confirmation**: a dialog centred on the project's screen, as the
  session menu's (7.4), over a dim (`rgba(7,9,15,0.45)`): its monogram
  badge, "Fermer le projet hocus-site ?", its folder; "Ses fenêtres se
  ferment. Quand tu le rouvres, tout revient à sa place :" and what will
  come back, one row each (an application and its tabs' count, a
  terminal and its folder, an agent "qui reprendra sa conversation").
  Then, in the waiting state's amber, what closing interrupts, when
  something does: an agent at work or waiting ("Claude Code travaille
  encore : fermer interrompt sa réponse en cours."), a terminal running
  a program other than its shell ("npm run dev s'arrête ; son terminal
  reviendra dans le dossier, sans relancer la commande."). "Annuler" and
  "Fermer le projet"; `Enter` closes it, `Esc` cancels.
- **Then**, in order:
  1. the windows' snapshot is taken on the loop (§6), and the folders,
     tabs and agents are read by a worker (§8), which sends them back;
  2. each window is asked to close, as `Super+Q` does (its effects
     included); a window that asks something (an editor's "save?")
     keeps the project open until it closes; one still there 30 s after
     the request stays, on what is then a plain desktop, and the toast
     names it;
  3. once they went, the project's file is written (§9), with the
     browsers' tabs read in step 1, while their windows were open (§8.3:
     a browser writes a window it closed seconds later, and its file
     keeps earlier windows closed; #913);
  4. the desktop is a plain desktop again, its dot loses the monogram,
     and a toast says "hocus-site est fermé, ses 3 fenêtres gardées." and
     "Super+Espace, « projet hocus-site » : il revient." The screen stays
     on that desktop.
- An agent's terminal closing ends the agent; its conversation is
  already on disk (Claude Code and Codex write it as it goes), which is
  what resuming needs.

## 6. What is saved of a window

The session's own record of a window (windows.md §14, `SavedWindow`):
its application's desktop entry, its app id, its screen with that
screen's size and work area, its desktop, where it floats, its state,
kept above, its opacity. Not saved, as there: dialogs, the Settings, the
shell's surfaces, windows whose application has no desktop entry (the
confirmation lists those as "ne reviendra pas" / "will not come back").
A project adds, per window, what it is (§8):

- a **terminal**: its folder;
- a **browser** window: its tabs, in order, which one is selected, which
  are pinned;
- an **agent's** terminal: the agent's tool, session id, folder and
  transcript's path.

## 7. Reopening a project

- **From**: the launcher (`Enter` on its row, §2), its card's
  "Rouvrir"; `project-open NAME` on the control socket.
- **Which desktop**, on the screen the launcher is on: the current one
  when it is empty, else the first empty one, else one added after the
  last (`[desktops] count` is not changed: the desktop added is the
  session's, taken out when the project closes) up to nine; with nine
  full, the launcher's toast says "Plus de bureau libre : ferme un
  projet ou une fenêtre." / "No free desktop: close a project or a
  window." and nothing opens. The strip slides there first.
- **What starts**, as the last session's restore starts it (§14: off
  the loop, as session children, the windows matched by app id in order
  to the saved places, each taking its place before its first frame, on
  that desktop):
  - each **application** once, from its desktop entry;
  - each **terminal** window on its own, its folder given (§8.2);
  - each **browser** window with its tabs (§8.3);
  - each **agent** in a terminal of its own, resuming (§8.1).
- **Patience**: 30 s after the last start, the places not taken are
  dropped. The project's file is removed once everything came back or
  was dropped; until then a log out loses nothing.
- **Said**: when everything came back, nothing (the windows say it).
  Otherwise one notification (5.3), the project's monogram as its icon,
  "hocus-site est revenu, sauf …", naming what did not, three at most,
  then "et 2 autres": "Slack n'a pas pu être rouverte." (§14's
  sentence), "La conversation de Claude Code n'a pas pu reprendre. Son
  terminal est ouvert dans hocus-site.", "Les onglets d'une fenêtre de
  Firefox n'ont pas pu être lus." The project's folder gone: its
  terminals and agents open in `$HOME`, and the notification says "Le
  dossier ~/github/hocus-site n'existe plus."

## 8. How each kind of thing comes back

All of this is read by a worker thread, never on the loop: the loop
hands it the windows' snapshot (ids, app ids, titles, client pids) and
gets owned results back through a channel. Nothing is read at rest:
only when a project closes, when the session saves (its 3 s after a
change, windows.md §14; the tabs, agents and herdr sessions only at
log out, for the windows of every desktop since #967), and when a card
opens.

### 8.1 Agents (lot D)

- **What the hooks give**: every Claude Code and Codex hook's JSON has
  `session_id`, `cwd` and `transcript_path`. Today `hocus agent-hook`
  sends the session id as the agent's key and the folder's last part as
  its name. It will add two tab-separated parts to its line
  (docs/agents.md, "The line"): `cwd PATH` and `transcript PATH`. The
  compositor keeps them with the agent (the first `cwd`, as for its
  name), never logs them.
- **Which agents belong to a project**: those whose window (docs/agents.md:
  the first window above the agent's process; of a terminal process with
  several windows, the one its last prompt was typed in, bar.md "Several
  agents in one terminal process") is on its desktop. An
  agent in one of herdr's panes is its herdr session's: the project whose
  desktop holds that session's terminal owns the session and its agents
  (§13 E, "One herdr session per project" below).
- **Saved**: tool, session id, folder, transcript's path; and the
  terminal it ran in (that window's desktop entry), at that window's
  place. Its terminal window is saved as the agent's, not as a plain
  terminal.
- **Brought back**: if the transcript's file is gone, or the tool's
  program is not on the `PATH`, the terminal opens in the folder and the
  notification says the conversation could not resume. Else the terminal
  opens in the folder running the tool's command through the user's
  shell, so that leaving the agent leaves a shell there (`$SHELL -c
  'claude --resume ID; exec $SHELL'`; the id checked as letters, digits
  and `-` before):

  | Tool | Command | Its folder |
  |---|---|---|
  | Claude Code | `claude --resume SESSION_ID` | the session's `cwd` (Claude Code finds a session by its folder) |
  | Codex | `codex resume SESSION_ID` | the session's `cwd` |

  Lot D checks against the current Codex that its hooks' `session_id` is
  the id `codex resume` takes; if not, the id is the one in its
  transcript's file name (`rollout-…-ID.jsonl`).
- **Came back**: the agent's `SessionStart` hook with that session id
  (Claude Code's `source` is `resume`) within 30 s; its row and its
  panda come back in the bar. Not heard in 30 s: counted as not resumed,
  its terminal left as it is.

### 8.2 Terminals (lot B)

- **A terminal** is a window whose desktop entry has `Terminal` in its
  `Categories`, or whose app id is in the table below.
- **Its folder**: the client's process (the Wayland client's credentials;
  X11's `_NET_WM_PID`), its children that lead a session of their own on
  a controlling terminal (the shells; kitty's `kitten` helpers, on its
  own terminal in the folder it started in, are not, #967), and the
  `/proc/PID/cwd` of the program in each one's foreground, else its own. One shell: its folder. A
  terminal serving several windows from one process (`footclient`'s
  server, kitty's single instance, `gnome-terminal-server`, wezterm's
  mux) cannot tell which shell is whose: each of its windows gets the
  folder of the shell started last whose folder is inside the project's
  folder, else the project's folder. A window with tabs or splits comes
  back as one window, in its first shell's folder.
- **The program it runs**: the shell's foreground process group, from
  `/proc/PID/stat`'s `tpgid`: when it is not the shell's, the program's
  name is what the confirmation says will stop (§5). It is never
  started again.
- **Brought back**: the terminal's desktop entry, with its folder as the
  process's working directory, and its own option where it has one:

  | Terminal (app id) | Folder | Command (§8.1) |
  |---|---|---|
  | foot, footclient | `--working-directory=DIR` | `-- CMD…` |
  | kitty | `--directory DIR` | `CMD…` |
  | Alacritty | `--working-directory DIR` | `-e CMD…` |
  | org.wezfurlong.wezterm | `start --cwd DIR` | `-- CMD…` |
  | com.mitchellh.ghostty | `--working-directory=DIR` | `-e CMD…` |
  | org.gnome.Terminal | `--working-directory=DIR` | `-- CMD…` |
  | org.gnome.Console | `--working-directory=DIR` | `-- CMD…` |
  | org.gnome.Ptyxis | `--working-directory=DIR` | `-x CMD` |
  | org.kde.konsole | `--workdir DIR` | `-e CMD…` |
  | xfce4-terminal | `--working-directory=DIR` | `-x CMD…` |

  Another terminal gets the working directory alone; an agent needing a
  command in one it cannot give it to opens in the first of the table
  found on the `PATH`.

### 8.3 Browser tabs (lot C)

No extension, nothing in the browser changed: its own session files,
which it keeps for its crash recovery.

- **Which windows**: the windows on the project's desktop whose desktop
  entry is Firefox's (`firefox`, `org.mozilla.firefox`, `firefox-esr`,
  the Flatpak's) or a Chromium's (`chromium`, `google-chrome`,
  `brave-browser`, `vivaldi`, `microsoft-edge`).
- **Firefox**: its profiles (`profiles.ini`, `installs.ini`) in
  `~/.mozilla/firefox`, `$XDG_CONFIG_HOME/mozilla/firefox` (newer
  Firefox), the Flatpak's `~/.var/app/org.mozilla.firefox/.mozilla/firefox`
  and the Snap's `~/snap/firefox/common/.mozilla/firefox`; the profile
  running is the one whose `lock` names this machine. Its file is
  `sessionstore-backups/recovery.jsonlz4`: mozLz4 (the 8 bytes
  `mozLz40\0`, the size as 4 little-endian bytes, one LZ4 block), JSON
  inside: `windows[]`, each `tabs[]`, each `entries[]` and `index` (from
  1: the entry shown, its `url` and `title`), `pinned`; the window's
  `selected` (from 1). Firefox writes it at most every 15 s
  (`browser.sessionstore.interval`), a window it closed too (2 to 15 s
  after), which then goes to `_closedWindows` with its tabs, beside
  earlier ones: the tabs are read while the window is open, and matched
  with the file's open windows only (#913).
- **Chromium**: the profile last used (`Local State`'s
  `profile.last_used`, else `Default`) in `~/.config/<browser>`; its
  newest `Sessions/Session_*` file: SNSS (the 4 bytes `SNSS`, a version,
  then commands, each a 16-bit size, an 8-bit id and a pickle), read for
  the tabs' windows and order, their navigation entries (address,
  title), the selected entry and tab, the tabs and windows closed, as
  Chromium's `components/sessions` (BSD) writes them. It writes them a
  few seconds after a change, but a page's title only as it rebuilds the
  file (at its start): a tab shown since has none there (#913, as Chrome
  154 writes it).
- **Matching a window to the file's**: the window's title is its shown
  tab's ("hocus-site · Accueil — Mozilla Firefox", "… - Chromium");
  without the browser's suffix it is matched with each of the file's
  open windows' selected tab's title; two alike are told apart by their
  size. Those left (a Chromium's titles missing, a title changed since
  the last write) by elimination: the browser's windows wherever they
  are, when as many are left as the file's open ones, the order they
  opened in against the file's. A window its project came back with
  and not in the file (closed again before its browser wrote it: Firefox
  writes at most every 15 s, #976) keeps the tabs it came back with, if
  it shows one of them, that one selected. A window not matched otherwise
  comes back without its tabs (a new window), and the notification says
  so. The journal says, for each browser window a closing reads, how
  many tabs and from where (the file, by title or by elimination; the
  tabs it came back with), or why none (a private window, no profile, no
  file, not among the file's open windows: how many it has, written how
  long before); never an address or a title.
- **Links open in the project shown** (#1014): a link opened through
  `xdg-open` goes to the browser's window on the desktop shown, or a new
  one there; never to another project's window, which stays where it is
  with its tabs (windows.md §4).
- **What is not read**: private and incognito windows (neither browser
  writes them), a page's form data, history, cookies. A tab's history is
  not kept, only its address.
- **Brought back**: the browser's desktop entry with the addresses, one
  new window holding them as tabs in order: Chromium's `--new-window
  URL…` does; for Firefox, lot C finds the call that does on the
  current version (`--new-window` with several addresses), and if none
  does, the first address opens the window and the others follow it
  with `--new-tab`, one at a time, each once the window has the
  previous one. The selected tab is selected again where the browser
  allows it; pinned tabs come back as tabs.
- **The browser's own restore**: Firefox's "Ouvrir les fenêtres et
  onglets précédents" and Chromium's "Continuer là où vous en étiez"
  reopen every window themselves when they start. At log in, a browser
  set to (Firefox's `prefs.js` `browser.startup.page` = 3, Chromium's
  `Preferences` `session.restore_on_startup` = 1) is started once
  without addresses, as §14 does now, and its windows are matched to the
  saved places by their titles (§13, D). Reopening a closed project
  always gives the addresses: its windows are gone from the browser's
  session. Not always (#915): a project closed less than 15 s before log
  out is still open in Firefox's file, which reopens its window at log
  in. Such a window, one that no saved place took and that shows the tab
  a closed project's window showed (and no window of the last session
  did), is asked to close at once, as its ✕ would; reopening the project
  brings its tabs back as before. Unsure, it stays.

### 8.4 Applications

The last session's restore, unchanged: the desktop entry starts once
for all its windows, which take their places in order by app id.

## 9. Where it is kept

`$XDG_STATE_HOME/hocuspanda/`, written by a thread through a temporary
file, as `session` is; created `0700`, its files `0600`:

- `projects` (TOML), the list: for each project its `id`, `name`,
  `folder`, when it was made, opened and closed (RFC 3339, local time:
  the user reads them), and `open` with its screen's identity and desktop
  while it is open.
- `projects.d/ID.toml`, a closed project's contents. `ID` is its name in
  lower case, other characters `-` (`hocus-site`), `-2` and on when
  taken; it stays when the name changes.

  ```toml
  [[window]]
  entry = "org.mozilla.firefox"
  app-id = "org.mozilla.firefox"
  screen = "BOE NE160QDM 0"
  screen-size = [2560, 1600]
  area = [0, 0, 2364, 1600]
  place = [8, 8, 1180, 1584]
  state = "left"
  [window.browser]
  kind = "firefox"
  selected = 1
  [[window.browser.tab]]
  url = "http://localhost:4321/"
  title = "hocus-site · Accueil"

  [[window]]
  entry = "foot"
  app-id = "foot"
  # …its place…
  [window.terminal]
  folder = "/home/alex/github/hocus-site"

  [[window]]
  entry = "kitty"
  app-id = "kitty"
  # …its place…
  [window.agent]
  tool = "claude-code"
  session = "3f6c2a1e-9b0d-4c55-8e21-7d0a94c1b2e6"
  folder = "/home/alex/github/hocus-site"
  transcript = "/home/alex/.claude/projects/-home-alex-github-hocus-site/3f6c2a1e-9b0d-4c55-8e21-7d0a94c1b2e6.jsonl"
  first-prompt = "refais la section du haut de l'accueil, plus courte"
  ```

  `desktop` is not kept: a project comes back on the desktop §7 chooses.
- **Log out and log in**: the session's file (windows.md §14) gains the
  same parts for the windows on an open project's desktop, and a
  `[[project]]` per open project (its `id`, screen and desktop). At log
  in, each comes back on its desktop with the session's windows, its
  terminals in their folders, its tabs and its agents resuming. With
  `[session] restore = false`, nothing comes back by itself: each open
  project is written as closed at log out, to reopen from the launcher.

## 10. Privacy

- The tabs' addresses may hold secrets (a token in a query, a private
  document's link). They are kept only in these `0600` files, on this
  machine, read only for the windows on a project's desktop; the log
  says how many tabs, never an address or a title; the shell gets titles
  and hosts for the card, never a whole address; nothing leaves the
  machine.
- Private windows are never read: the browsers do not write them.
- The agents' transcripts are never read: only whether the file is
  there. Their first prompt (§4) is the hook's, kept in the project's
  file.
- Forgetting a project (§13, G) removes its file.

## 11. Accessibility and motion

- The form, the confirmation and the launcher's rows by the keyboard
  (§2, §5); screen readers' names (§3); the confirmation's dialog is
  modal, its focus on "Fermer le projet".
- Reduced motion: the name under the dots and the toasts fade; the
  windows coming back open as they do without effects.

## 12. Tests

Headless, one scenario per criterion (`crates/hocus-compositor/tests/projects.rs`,
two screens where it matters), in the session restore tests' way: the
test's own program as the applications started again (a desktop entry
of a fake XDG tree), a `HOME` and an `XDG_STATE_HOME` of its own.

1. A desktop made a project (the line `project-make SCREEN DESKTOP NAME
   FOLDER`, as the form sends it): the `desktops` line names it, the
   list's title, Alt+Tab's suffix and the screen readers' name say it;
   a name taken is refused.
2. A window sent to the project's desktop belongs to it, one sent away
   does not; a window on all desktops never does.
3. Switching away and back: its windows are the same (ids), never
   asked to close.
4. Closing: each window asked to close; one that does not close in 30 s
   stays and is named; `projects.d/ID.toml` holds every window's place
   and state; the desktop is plain again.
5. Terminals: a terminal stand-in (the test's program with app id
   `foot`, a shell child `sleep` in a folder of the test's) is saved
   with that folder and reopened with `--working-directory=` that folder
   and as its working directory.
6. Browsers: a fake Firefox profile (`profiles.ini`, a lock naming the
   host, a `recovery.jsonlz4` the test compresses) and a fake Chromium
   `Sessions/Session_*` (a recorded SNSS file, committed with the test):
   each window matched by title, its tabs saved in order with the
   selected one; a private window's tabs absent; a stand-in browser on
   the `PATH` records the addresses it is given, in one new window.
7. Agents: hooks' lines with `cwd` and `transcript`; closing saves the
   session; reopening starts the terminal stand-in with `$SHELL -c
   'claude --resume ID; exec $SHELL'` in that folder (a fake `claude` on
   the `PATH` records its arguments and folder, then says `SessionStart`
   with `source` `resume`); the transcript removed: no command, and the
   notification says so.
8. Reopening chooses the current empty desktop, else the first empty
   one, else one more; nine full: refused, said.
9. What did not come back is named in one notification; everything
   back: no notification.
10. Log out with two open projects, log in: both on their desktops, their
    windows in place; `[session] restore = false`: both closed, listed.
11. The launcher (`tests/launcher.rs`, the real shell): "projet hoc"
    lists the open project first, the closed one, then the git
    repositories of a fake `HOME` (one with a newer `.git/index` first,
    none inside `node_modules`); `Enter` on each does what §2 says.
12. Nothing at rest: a project open and shown, no frame and no wake-up
    in half a second; no file read while nothing closes or saves.

Unit tests: the monogram, the name's rules, mozLz4 and the session JSON,
SNSS's commands, the matching by title, the terminals' table, the
desktop chosen, the git scan's limits, the files' round trip.

On screenshots, by the maintainer (`HOCUS_SHOTS`), not by new headless
tests: the overview's button, form and labels, the bar's dots, line,
list and the name under the dots, the launcher's rows, the confirmation,
the card, the toasts and the notification, against the canvas.

## 13. Open questions

Decided by the maintainer (2026-11-13):

- B. A new project opens a terminal in its folder only when its desktop
  is empty (made from the launcher onto an empty desktop); a desktop
  that already has windows gets nothing new.
- C. Yes: every terminal, on any desktop, comes back in the folder it
  was in at log in (the same mechanism as projects', lot B).
- D. A browser set to restore its own windows keeps doing so at log in;
  Hocuspanda opens no tabs twice and only puts each browser window back
  on its project's desktop. Hocuspanda reopens tabs itself when a
  closed project is reopened, and at log in only for a browser that
  does not restore its own session. A closed project's window such a
  browser reopens by itself at log in is closed at once (maintainer,
  2026-11-20, #915; §8.3).
- F. Yes: Settings › Desktops, « Retenir les onglets des projets », on
  by default. Private windows are never read either way.

With the canvas's approval, the maintainer took these defaults:

- A. The mini bar shows the monogram only; the full name shows as
  desktops switch.
- E. herdr: only its agents come back, not its session. Replaced on
  2026-11-19 by the maintainer's choice (#887): one herdr session per
  project, in one window on the project's desktop, attached to again as
  the project reopens (or at the next log in) while herdr's server still
  runs it, or still lists it stopped (#1042); its agents resumed each in
  a terminal of their own only when herdr no longer knows the session
  ("One herdr session per project", as built).
- G. Projects in the Settings (rename, change the folder, forget): not
  in this sprint.
- H. A tenth project when nine desktops are taken: a message says the
  nine desktops are taken and offers to close a project.
- I. The launcher finds a project by its name too ("hocus"), without the
  word "projet".

The small choices of the canvas's note "Petits choix faits pour la
maquette" are approved as drawn.

## 14. Lots

- **A, projects on desktops** (boards 1, 3, 3b): the model (a desktop's
  name and folder, `projects`), the overview's button and form, the git
  repositories (§2.3), the bar (dots, line, list, the name under the
  dots), names everywhere (§1, §3), the card while open. Tests 1 to 3,
  12.
- **B, closing and reopening, applications and terminals** (boards 2,
  4, 5): the confirmation, the save, the terminals (§8.2), the reopening
  (§7) with the session restore's starts, the notification, the
  launcher's `projet` rows, log out and log in. Tests 4, 5, 8 to 11.
- **C, browser tabs** (§8.3): Firefox's and Chromium's files, the
  matching, the addresses given back. Test 6.
- **D, agents' conversations** (§8.1): the hook line's `cwd` and
  `transcript` (docs/agents.md), the resume commands, their coming back
  heard. Test 7.

A comes first; B needs A; C and D need B and not each other.

## As built

### Lot A, projects on desktops (2026-11-13)

- **The model** (`crates/hocus-compositor/src/projects.rs`): a project is
  open on one desktop of one screen, by the screen's identity; its file,
  `$XDG_STATE_HOME/hocuspanda/projects`, is read once as the compositor
  starts and written by a thread of its own (the directory `0700`, the
  file `0600`), which also looks at a new project's folder. A project
  open at log in comes back on its desktop of its screen, the session's
  restore putting its windows back (the session file's `[[project]]` and
  `[session] restore = false` come with lot B). Desktops taken out or
  fewer in the file: a project goes with its desktop; landing on another
  project's, it is no longer open (lot B closes it first, with its
  confirmation). A screen unplugged: the project waits for its screen.
- **Made** by the overview's form (`project-make` on the link) or the
  Settings' line: `project-make SCREEN DESKTOP NAME FOLDER`, its parts a
  tab apart when the name or the folder holds spaces, answered
  `{"project-made": {"id", "name", "screen", "desktop"}}` or
  `{"refused": …}`.
- **Its name everywhere**: the bar's `desktops` line (`projects`, per
  screen), its tiles' and dots' monograms, the full form's line (its room
  kept while the bar's screen has a project, so that nothing moves as
  desktops switch; none on a screen without one), the list (300 px, the
  monogram, the folder), screen readers ("Bureau 2, projet hocus-site, 1
  fenêtre"), Alt+Tab's suffix, the overview's label (monogram, "1 ·
  name", folder, "3 fenêtres · 1 agent"), the radial menu, the agents'
  `list_desktops`, and the pill under the dots as desktops switch.
- **The overview**: "En faire un projet" under the thumbnail the pointer
  rests on (and `Tab` past the windows); the form and the card are the
  shell's surfaces (`crates/hocus-shell/src/project/`), drawn on the
  popovers' glass, holding the keyboard over the overview; a press beside
  them closes them, the overview closing too. The form's repositories
  (§2.3) are looked for on a thread of the shell's, four shown; the
  terminals' folders come from the windows whose app id is in §8.2's
  table; the agents' folders' file is read, which lot D writes. Made, the
  launcher's toast says so.
- **The card** while open: the header, the desktop's sketch and its
  windows with where each is, the private windows' line. Its terminals
  and "Fermer le projet…" came with lot B; its tabs and agents, and the
  list's details per window, come with lots C and D.
- **Tests** (`crates/hocus-compositor/tests/projects.rs`): 1, 2, 3 and
  12. Screenshots: `HOCUS_SHOTS=… cargo nextest run -p hocus-compositor
  projects_shots:: --run-ignored only`.

### Lot B, closing and reopening, applications and terminals (2026-11-14)

- **Closing** (`crates/hocus-compositor/src/project_life.rs`): "Fermer le
  projet…" in the list of a project's tile or dot (under a divider) and
  on its open card asks for the confirmation (`ToCompositor::ProjectCloseAsk`):
  the project's windows are read off the loop first (the projects'
  thread: each window's desktop entry, a terminal's folder and program,
  §8.2), then the shell's dialog (`hocus-project-close`, 480 px, centred
  on the project's screen) shows what comes back (an application and how
  many windows, "Un terminal dans hocus-site", "… ne reviendra pas" for a
  window without a desktop entry) and, in amber, an agent working or
  waiting on the desktop and each terminal's foreground program. The
  compositor draws its dim (`rgba(7,9,15,0.45)`) under it; from the
  overview, the overview closes first. `Enter` closes, `Esc` cancels, the
  keyboard rests on "Fermer le projet". Confirmed (`ProjectClose`, or
  `project-close NAME` on the Settings' line), the windows' places are
  taken on the loop, read off it, and each window is asked to close as
  `Super+Q` does; the project waits for them, 30 s at most; one still
  there stays, on what is then a plain desktop, and the toast names it.
  Those that closed are written to `projects.d/ID.toml` (`0600`), the
  project is closed, a desktop the session added for it taken out, and a
  toast says "hocus-site est fermé, ses 3 fenêtres gardées." then, fainter,
  "Super+Espace, « projet hocus-site » : il revient." (at the board's own
  size, not the launcher's × 1.5).
- **The saved format** (§9): a window is the session's `[[window]]` with a
  `[window.terminal]` table (`folder`); lots C and D add `[window.browser]`
  and `[window.agent]` beside it. The session's file gains `[[project]]`
  (`id`, `screen`, `desktop`) for each open project.
- **Terminals** (`crates/hocus-compositor/src/terminals.rs`): a window
  whose entry has `TerminalEmulator` in its categories, or whose app id is
  in §8.2's table. The client's children with a controlling terminal are
  its shells (`/proc/PID/stat`, `cwd`); one window of its process: its
  first shell; several (a terminal's server): the last started inside the
  project's folder, else that folder (outside a project, the last
  started). The foreground program is `tpgid`'s command line when it is
  not the shell's group. Every terminal on any desktop is saved with its
  folder by the session's thread (§13, C), read again as the session
  ends; started again with its folder as its working directory and the
  table's option.
- **Reopening** (`project-open NAME [SCREEN]`, the launcher, the closed
  card's "Rouvrir"): the current desktop when free (no window of its own,
  not a project, nothing coming back to it), else the first free one,
  else one more (the session's, `[desktops] count` in the file
  untouched), nine at most; none free, `ProjectNoRoom`: the launcher opens
  again saying "Plus de bureau libre : ferme un projet ou une fenêtre.
  « blog » attend un bureau libre." in amber over the open projects, whose
  `Enter` is then "Entrée le ferme…" (their confirmation) (§13, H). The
  screen switches there, then the windows come back through the session
  restore's machinery, generalised (`session/restore.rs`, `Comeback`):
  each application once, each terminal in its folder (its folder gone:
  `$HOME`), the windows matched by app id in order to their places on that
  desktop, 30 s of patience; the project's file goes once everything came
  back or was dropped. What did not come back is one notification, its
  image the project's monogram (`image-data`, drawn by the compositor):
  "blog est revenu, sauf Slack", its body the session's sentence ("Slack
  n'a pas pu être rouverte.") and "Le dossier ~/code/blog n'existe plus."
  when the folder went; three names at most, then "et 2 autres".
- **The launcher** (board 2): `projet` / `project` then a space lists
  "PROJETS" (open first by desktop, then closed newest first) and "DÉPÔTS
  GIT RÉCENTS" (three, the shell's thread, none a project's folder), no
  application nor web row; nothing found says so. A project's name alone
  finds it too, its row before the applications (§13, I). `Enter`: an
  open one's desktop (`ProjectGo`), a closed one reopens (`ProjectOpen`),
  a repository becomes a project (`ProjectNew`) on the desktop §7
  chooses, named after its folder, a terminal opening in it when that
  desktop is empty (§13, B). `→` on a closed one shows its card, centred.
  The compositor tells the shell the projects (`projects` line) as it
  connects and as they change: a closed one's windows are what will come
  back.
- **The card** (board 5), open and closed: the sketch draws every window
  at its place and size, back to front, each in its rim (the focused one
  in the accent) with its icon; "TERMINAUX" lists each terminal's folder
  and application; "Fermer le projet…" (open) or "Rouvrir" (closed, the
  accent). Closed: grey badge and pill "fermé", "fermé hier à 18:40" /
  "fermé le 2 novembre".
- **Log out and log in** (§9): `[session] restore = true`, the projects
  stay open in their file and their windows come back on their desktops
  with the session's (terminals in their folders). `false`: as the next
  session begins, each project still open is closed, its windows of the
  session's file (on its screen and desktop) its contents; done then
  rather than at log out, so that a session that ended without logging
  out (a crash) closes them too.
- **A screen unplugged** (§1): a project goes with its windows onto the
  same-numbered desktop of the screen they go to, unless that one is a
  project (it then waits for its screen); the screen back, it goes back
  (`away-from` in the projects' file).
- **Not in this lot**: the list's per-window details ("7 onglets", a
  terminal's folder, "agent au travail") — a terminal's folder there would
  be read as the list opens, which §8 does not allow; the tabs (C), the
  agents' rows, resume commands and the confirmation's "qui reprendra sa
  conversation" (D).
- **Tests** (`crates/hocus-compositor/tests/projects.rs`): 4
  (`closing_saves_the_windows_that_close_and_leaves_a_plain_desktop`), 5
  (`a_terminal_comes_back_in_its_shells_folder`: the test's own program
  as `foot`, its shell a `sleep` on a pty of its own), 8
  (`reopening_takes_the_current_empty_desktop_else_the_first_else_one_more`),
  9 (`what_did_not_come_back_is_named_in_one_notification`, a
  notifications server on a bus of the test's), 10
  (`log_out_and_in_brings_the_open_projects_back_or_closes_them`), 11
  (`the_launcher_lists_projects_then_repositories_and_enter_does_each`, the
  real shell: here rather than in `launcher.rs`, beside the projects'
  harness), and the screen's
  (`a_project_follows_its_windows_to_another_screen_and_back`).
  Screenshots: `HOCUS_SHOTS=… cargo nextest run -p hocus-compositor
  projects_shots::closing_and_reopening --run-ignored only`.

### Lot C, browser tabs (2026-11-14)

- **Read** (`crates/hocus-compositor/src/browsers.rs`), on the projects'
  thread as a card or the confirmation opens and as a project closes, on
  the session's thread as it ends (the windows on a project's desktop):
  Firefox's profile locked by a live process (`lock`'s `IP:+PID`), else
  the one whose session was written last; its
  `sessionstore-backups/recovery.jsonlz4` (else `sessionstore.jsonlz4`),
  mozLz4 decoded by an LZ4 block reader of our own (no dependency), its
  `windows` and `_closedWindows`, a window with `isPrivate` left out.
  Chromium's (`chromium`, `google-chrome`, `brave-browser`, `vivaldi`,
  `microsoft-edge` app ids) last used profile and newest
  `Sessions/Session_*`, its SNSS commands read for windows (normal ones),
  tabs, their navigations, the shown entry and tab, pinned, tabs and
  windows closed. A window's title without its browser's suffix is
  matched with each open file window's shown tab's title, then the
  nearest size; a window the file says closed is never matched. Those
  left by elimination (#913): the browser's other windows, on every
  desktop, are matched with them, and when as many of its windows as of
  the file's open ones are left, they pair in the order they opened (the
  windows' ids, the file's order); else none is guessed. A title saying
  private (Private Browsing, Navigation privée, Incognito, InPrivate) is
  never matched and its window keeps no tabs. Each browser's profile is
  remembered by the thread, for a read once its lock went (Firefox
  quit). The log says how many tabs, never an address nor a title.
- **Closing** reads the tabs with the other windows, while they are open,
  and keeps that (#913). It read the files again a second after the
  windows went, the closed windows first, and that replaced the first
  read: Firefox had not written the window closed yet (it writes every
  15 s), so an earlier copy closed with the same tab shown (one tab, left
  by a reopening) was taken, and every reopening kept one tab. Chromium
  writes no title for a page shown since its start, so its windows were
  never found; they are now by elimination. The confirmation's count is
  what the same reading finds.
- **Saved** as `[window.browser]` (`kind`, `selected` from 1, `[[window.browser.tab]]`
  `url`, `title`, `pinned`); a window not found keeps `kind` alone.
- **Brought back**: one start a window holding its addresses (those with
  a scheme, never an option, 200 at most): Chromium's `--new-window
  URL…`; Firefox's `--new-window URL` for one, the addresses alone for
  several, which Firefox's `nsDefaultCommandLineHandler` opens together
  in one new window when there is more than one (checked in
  `BrowserContentHandler.sys.mjs`). The selected tab is not selected
  again (no browser takes it on its command line). A window not found
  comes back as a new window and the notification says "Les onglets d’une
  fenêtre de Firefox n’ont pas pu être lus." At log in, a browser whose
  preferences reopen its own session (§13 D) starts once without
  addresses; a window that shows a saved tab's title as it maps takes that
  place, else the first of its application's.
- **The setting** `[desktops] remember-tabs` (Settings › Desktops,
  « Retenir les onglets des projets », on): off, nothing is read and
  browsers come back as plain applications.
- **Log out keeps every window** (2026-11-19). Log out asked each window
  to close, so a browser closed its windows one by one: Firefox keeps all
  but the last in its `_closedWindows`, as windows the user closed, and
  its own restore at log in brought one back. Now log out never asks a
  browser's windows (§8.3's app ids) to close: its process is sent
  `SIGTERM` once, as systemd ends a session's processes, and its windows
  go with it (`leave/mod.rs`). Chromium quits as asked, every window
  saved. Firefox's handler of `SIGTERM` is not installed (Mozilla's bug
  2086801): it ends abruptly, its recovery file (written every 15 s)
  holding every window, which it reopens itself at the next start unless
  `browser.sessionstore.resume_from_crash` is off; so a Firefox whose last
  session ended so (`sessionCheckpoints.json` without
  `sessionstore-final-state-write-complete`; without it, a recovery file
  and no `sessionstore.jsonlz4`) counts as reopening its own windows, as
  its start page 3 does, and is given no addresses. The compositor's own
  process (a test's windows) is never signalled.
- **Every browser window's tabs at log out**: the session's thread reads
  them for every browser window as the session ends, not only those on a
  project's desktop (with `remember-tabs`, whose label says "des projets"
  but which covers these too), and the session's file is the user's
  alone (`0600`). At log in, 10 s after a browser reopening its own
  windows showed its first, its saved windows not back come back from
  these tabs, each a new window, in their places (`session/restore.rs`,
  `comeback_browser_grace_over`); the browser counts as back once all its
  windows are. A Firefox that asks whether to restore
  (`about:sessionrestore`, after abrupt ends too close together) may then
  open them twice if the user also accepts.
- **A closed project's window the browser reopens** (#915, 2026-11-20):
  a project closed less than 15 s before log out is still open in
  Firefox's recovery file, so its crash resume brings that window back
  at log in, on the first desktop, and reopening the project opened it a
  second time. While a browser started at log in reopens its own windows
  (30 s from its start, `session/ghosts.rs`), each of its windows that no
  saved place took is looked at as it maps and as its title changes:
  one whose shown tab's title is that of a closed project's kept window
  (its tabs read), and none of the last session's windows of that
  browser showed that tab, is asked to close, as its ✕ would
  (`browsers::ghost_of`; the log says "a closed project's window that
  the browser reopened is closed", with the project and the app). A
  window without its page's title, a private one, one a saved place took,
  or any while one of the session's windows of that browser was saved
  without its tabs, stays: a window closed by mistake is worse than one
  twice. Reopening the project gives its addresses, as before.
- **The card** lists "ONGLETS · FIREFOX · 7" per browser window, each
  tab's title and host (the shell never gets an address), four, then "3
  de plus" / "Moins"; the confirmation says "Firefox, avec ses 4
  onglets".
- **Tests**: test 6
  (`projects::a_projects_browsers_come_back_with_their_tabs`: a fake
  Firefox profile and the committed SNSS file
  `tests/data/Session_13400000000000000`, built by
  `browsers::tests::snss_file`, `HOCUS_SNSS_WRITE=1` writes it again);
  #913's (`projects::a_browser_window_keeps_its_open_tabs_never_an_earlier_closed_copys`,
  `projects::a_chrome_window_whose_titles_its_file_lacks_keeps_its_tabs`,
  the latter on `tests/data/Session_chrome_untitled`, a file Chrome 154
  wrote, its pages local, in a profile of its own); #915's
  (`projects::a_closed_projects_window_its_browser_reopens_at_log_in_is_closed`,
  `projects::a_window_its_browser_reopens_showing_no_closed_projects_tab_stays`);
  unit tests for mozLz4, the session JSON, SNSS, the matching, a closed
  project's copy, the addresses given, the profile found.

### Lot D, agents' conversations (2026-11-14)

- **The line** (docs/agents.md): `hocus agent-hook` adds `cwd PATH`,
  `transcript PATH` (absolute paths) and, for `UserPromptSubmit`, `prompt
  TEXT` (one line, 60 characters), each after a tab
  (`hocus_agents::Conversation`, whose `Debug` says none of them). The
  compositor keeps the first `cwd`, the last transcript and the first
  prompt with the agent, never logs them, and writes the first `cwd` to
  `$XDG_STATE_HOME/hocuspanda/folders` (the projects' thread; 200 lines,
  30 days), which lot A's form reads.
- **Which agents**: Claude Code's and Codex's whose window, found as the
  bar finds it (above their process, else herdr's terminal's for an agent
  in one of its panes), is on the project's desktop. herdr's own session
  never came back; each of its hook agents came back in a terminal of
  its own at its window's place (§13 E, replaced on 2026-11-19: "One
  herdr session per project" below).
- **Saved** as `[window.agent]` (`tool`, `session`, `folder`, `transcript`,
  `first-prompt`) with the terminal's entry and place, no
  `[window.terminal]`: as the project closes, and at log out for the
  windows on a project's desktop (on every desktop since #967,
  windows.md §14 "Terminals").
- **Brought back** (`crates/hocus-compositor/src/resume.rs`): the terminal
  in the folder, its table's command (`terminals::with_command`, §8.2:
  `-- CMD…`, `-e CMD…`, `-x CMD…`, kitty's bare, Ptyxis' one quoted word)
  running `$SHELL -c 'claude --resume ID; exec $SHELL'` (`codex resume
  ID`); the id letters, digits and `-`, not starting with `-`. Codex's
  hooks' `session_id` is not documented as the id `codex resume` takes
  (its hooks' page shows `thr_…` ids): the UUID at the end of its
  transcript's name (`rollout-…-ID.jsonl`) is taken when it is one, else
  the session's id. Its folder or transcript gone, its program not on
  the `PATH` (`[agents]`' places' `PATH`, else the compositor's), or a
  terminal the table does not know: the terminal opens in the folder alone,
  and the notification says "La conversation de Claude Code n’a pas pu
  reprendre. Son terminal est ouvert dans hocus-site." (the summary "…
  sauf une conversation"). **Came back**: any hook of that session within
  30 s (the first a resumed Claude Code sends is `SessionStart`, `source`
  `resume`); else counted as not resumed, its terminal left as it is.
- **Its program off the session's `PATH`** (2026-11-19): a session a
  display manager starts has a `PATH` of its own, without the folders the
  user's shell adds; Claude Code's installer puts `claude` in
  `~/.local/bin`, which such a `PATH` lacks, so no conversation resumed.
  The program is now looked for where the agent's own process found it
  (its `PATH` in `/proc/PID/environ`, read off the loop as its hooks are
  heard, kept as `[window.agent]`'s `program`), then on the session's
  `PATH`, then in the home's usual folders (`~/.local/bin`, `~/bin`,
  `~/.npm-global/bin`, `~/.bun/bin`, `~/.volta/bin`, `~/.cargo/bin`, nvm's
  Node versions'). Found off the session's `PATH`, its folder goes first
  on the command's: `$SHELL -c 'PATH='DIR':"$PATH" claude --resume ID;
  exec $SHELL'`. The user's login shell is not asked: its `PATH` often
  lacks what an interactive shell's rc file adds. The notification says
  why: "… n’a pas pu reprendre : elle n’est plus sur le disque." (its
  transcript gone), "… : claude est introuvable. Son terminal est ouvert
  dans hocus-site ; tape claude --resume ID pour la reprendre." (its
  program nowhere).
- **The confirmation** says "Claude Code, qui reprendra sa conversation",
  its panda as its icon, instead of the terminal's row; **the card**'s
  "AGENTS" shows each agent's panda in its state, "**Claude Code** · «
  first prompt »", its session and folder (open) or "reprendra : claude
  --resume …" (closed), and its state ("au travail", "en pause").
- **Tests** of 2026-11-19: `projects::an_agent_whose_program_is_only_in_the_homes_bin_resumes_at_log_in`,
  `projects::logging_out_asks_a_browser_to_quit_never_its_windows_one_by_one`
  (a stand-in with two windows in one process ends on `SIGTERM`, none
  closed alone; the session saved has its tabs off a project's desktop),
  `projects::a_window_its_browser_does_not_reopen_comes_back_with_its_tabs`;
  unit tests `resume::tests::its_program_is_found_off_the_sessions_path`,
  `a_process_finds_its_program_in_its_own_path`,
  `browsers::tests::a_firefox_that_ended_abruptly_reopens_its_windows_itself`.
- **Tests**: test 7 (`projects::an_agents_conversation_resumes_in_its_terminal`:
  the terminal stand-in runs what follows `--`, a fake `claude` on the
  agents' `PATH` writes its arguments and folder and says `SessionStart`
  through `hocus agent-hook`; a project whose transcript is gone); unit
  tests for the id check, Codex's id, the command per terminal, the line's
  conversation, the folders' file.

### One herdr session per project (#887, 2026-11-19)

The maintainer runs several Claude Code sessions per project in herdr and
does not want one terminal window each. herdr's named sessions (`herdr
--session NAME`, `herdr session attach NAME`) outlive their clients and a
log out. The maintainer's choice replaces §13 E for this case.

- **Followed**: every running herdr session, not only the default one
  (`hocus-agents::herdr::start_sessions`): the default one behind its
  socket (`$XDG_CONFIG_HOME/herdr/herdr.sock`, or `HERDR_SOCKET_PATH`),
  each named one behind `$XDG_CONFIG_HOME/herdr/sessions/NAME/herdr.sock`
  (herdr's "Socket API"), their directory watched with inotify for the
  sessions made later. Each agent is tied to its session; a pane's id is
  its session's own.
- **Its window**: herdr's clients are told apart by their command line
  (`herdr`, the default session; `herdr --session NAME`, `herdr session
  attach NAME`; a `herdr` command over the socket or a `--remote` client
  shows no local session). A session's window is that of the nearest
  process above its clients that has windows: the only one; of a terminal
  process with several, the one in which an agent of that session last
  had a prompt typed (#881's rule, the session's), else one titled after
  that session ("herdr session attach NAME"), else one titled herdr, else
  the most recently focused (bar.md 4.3c). The bar's go-to brings it and
  selects the agent's pane on that session's socket.
- **Belongs to a project** when that window is on its desktop, and so do
  its agents. Saved (as the project closes, and at log out) as the
  window's `[window.herdr]`: `session`, and `[[window.herdr.agents]]`, the
  conversations of its agents that hooks told (each as `[window.agent]`
  says it), for the fallback. No `[window.agent]` for them: one terminal,
  not one per agent. A terminal whose shell runs herdr's client in its
  foreground as it is read then is saved with the session that client
  shows, whether or not herdr's follower listed it (#967, windows.md §14
  "Terminals"). Closing the project closes the terminal, which only
  detaches herdr's client: the agents go on in herdr's server.
- **Brought back** (as the project reopens, at log in): the terminal at
  the window's place, in its folder, running `$SHELL -c 'herdr session
  attach NAME; exec $SHELL'` (`herdr` alone for the default session),
  `herdr` looked for as an agent's program is (§8.1, 2026-11-19), when the
  session's socket answers, and as well when it does not but `herdr
  session list` still lists the session, stopped (its server ended, a
  reboot; #1042, 2026-12-17): herdr 0.8 keeps such a session, and
  attaching starts it again with its tabs, each agent resuming its own
  conversation, so Hocuspanda resumes none. herdr's list is read off the
  loop, on the thread that brings the windows back, given 3 s. **The
  session gone** (herdr no longer lists it: it was deleted) or herdr
  nowhere: the window's place is taken once for each of its agents, each
  resumed in a terminal of its own as before (§8.1); without any, a
  terminal in its folder. Making the session again and resuming the
  agents in its panes was not cheap (herdr's API would have to start each
  in a pane of a new session): terminals.
- **Tests** (`tests/projects.rs`, fake herdrs on sockets of the test's,
  their clients in a `/proc` of its own):
  `projects::each_herdr_sessions_agents_are_in_its_own_terminals_window`,
  `projects::a_project_keeps_its_herdr_session_and_attaches_to_it_again`,
  `projects::a_herdr_session_gone_resumes_its_agents_each_in_a_terminal`,
  `projects::a_stopped_herdr_session_is_attached_to_and_resumes_no_agent`;
  unit tests `herdr::tests::a_clients_session_is_read_off_its_command_line`,
  `herdr::tests::herdrs_sessions_are_listed_stopped_or_running`,
  `restore::tests::a_herdr_sessions_terminal_reads_back_and_starts_once`.
- **Not built**: the confirmation and the card name herdr's agents as
  before ("Claude Code, qui reprendra sa conversation"), not the session.

### Tasks on a project's desktop (#1015, 2026-12-15)

A task's project is its tasks' source's label named as the project. On a
project's desktop, the bar's tasks group and the tasks' popover show that
project's tasks ("Ici · Tout" in the popover), and a task added there
gets its label (docs/design/bar.md, "Projects" in the tasks' group). The
shell reads the project shown from the `desktops` line
(`desktops::project` of the screen's current desktop) and the projects
to offer from the compositor's `Projects` rows, the open ones first.

