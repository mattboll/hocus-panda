# The Settings (6.1)

Status: built 2026-11-04 (issue #401), from the approved mockup
([variant A, the sidebar](https://claude.ai/artifact/Xy4WWrPSZyzYJ9QyjqcqSo))
and the spec in the issue's last comment. This page says what was built
and how; the spec stays the reference for what is not built yet.

The maintainer decided on 2026-11-04:

- variant A, the sidebar;
- each change is saved at once, with an "Annuler" toast and `Ctrl+Z`;
- an unreadable `config.toml` turns the Settings read-only and offers to
  take back the last version that read; nothing is overwritten without the
  user;
- the search finds French and English words and the file's keys;
- 18 sections in 5 groups (6.12 and 6.14 to 6.17 have their own tickets;
  Accessibilité came with the accessibility issues, #422 to #424);
  Performances (#655) made them 19.

6.1 is the app's frame: the window, the sidebar, the home, the search, the
toast with its undo, the file's reading, writing and watching, the model
the sections' tickets fill, and the Énergie page as the first filled-in
example. The other sixteen pages show their title, their line and "À
venir".

## The program

- `hocus-settings [SECTION]` (crate `crates/hocus-settings`), an
  application window of its own, a Wayland client drawn with iced as the
  shell is (tech-choices, decision 2), with the bar's tokens (bar.md §13)
  and its fonts (Manrope, Martian Mono, carried in the binary). App id
  `hocus-settings`. 1100 × 760, 860 × 560 at least, placed by the
  compositor (the centre of the screen under the pointer). It asks for the
  compositor's decorations (xdg-decoration, #603): under Hocuspanda that is
  no title bar but the grip at its top edge (windows.md §7: a drag moves
  the window, a double click maximises or restores it); its own header
  moves it too. Its ✕ closes it, as do `Esc` and `Ctrl+W` (see
  "Closing").
- It draws on the GPU with wgpu, preferring the integrated one
  (`WGPU_POWER_PREF=low`), or on the CPU with tiny-skia when wgpu offers
  only a software adapter, as the shell chooses (its `renderer.rs`).
- **Opened from** the launcher ("Réglages" / "Settings",
  `packaging/hocus-settings.desktop`, shown in the Hocuspanda session), from
  the bar's user popover ("Réglages", above "Se déconnecter"), and with
  `hocus settings [SECTION]` (`--join SSID` on `network`: that network's
  sheet, 6.6). Sections by their names on the command line:
  `appearance`, `wallpaper`, `bar`, `agenda`, `screens`, `sound`,
  `camera`, `keyboard`, `mouse`, `network`, `bluetooth`, `desktops`,
  `applications`, `notifications`, `agents`, `captures`, `power`, `account`,
  `date-and-time`.
- **One window at a time.** The first listens on
  `$XDG_RUNTIME_DIR/hocus-settings-<WAYLAND_DISPLAY>`. A second launch
  hands it its section and its activation token (`XDG_ACTIVATION_TOKEN`,
  which the compositor gives the programs it starts for the user) and the
  network `--join` names (in hexadecimal, a name may hold spaces) and the
  Bluetooth device `--pair` names (its address), then ends. The first opens that section and asks for the focus with the token
  over xdg-activation, on the connection winit drew the window on (winit
  has no focus request on Wayland: `src/activate.rs`, the crate's FFI
  boundary).
- **Its file** is the one the compositor read: the compositor sets
  `HOCUS_CONFIG` for every program it starts (empty: no file, and the
  window says "Aucun fichier"); started from elsewhere,
  `$XDG_CONFIG_HOME/hocuspanda/config.toml`.

## The window

As the spec's "The window (variant A)": the sidebar (240, its header, the
search field with "Ctrl F" or its ✕, "Accueil", the five groups' labels
and their sections, the current one green), the content's header (where we
are, "Enregistré" / "Lecture seule" with its dot, ✕), and the page under
it, 720 wide at most, padded 6 40 72 32. All 23 sections fit 760 px
without scrolling (the sidebar's rows 28 px tall since Accessibilité
came, 27 px since Performances came, 26 px since Agir sur le bureau came,
24 px since Caméra came, 23 px since Notifications came).

**The home**: the initial on the accent's gradient (52 px), "Bonjour
Alex", the line; six cards (Écrans, Son, Réseau, Bluetooth, Énergie,
Apparence), each opening its section; "CHANGÉS RÉCEMMENT" (the last three
changes: the setting, its value, "à l'instant", "il y a 5 min", "à 13:12",
"hier", "à la main" for one read from the file); "LE FICHIER", its path,
the line, and "Ouvrir le fichier" (`xdg-open`). The user's name is
`HOCUS_USER_NAME`, else their account's full name, else their login.

**A section's page**: its title (22, 700), its line, then its groups: the
label (11.5, 700) on a 28 px line, a segmented control on its right when
the group's rows hold one value per power source, and a card of rows (54
px at least, the name 14/600, the line under it, the control on the
right; 1 px dividers 16 px in). Controls: the switch (40 × 22, its knob
sliding in 160 ms), the menu (32 high, 158 wide at least; its list 38 px
under the button's top, its right on the button's, a check on the current
choice, 140 ms fade and 4 px slide; it closes on a choice, `Esc` or a
click elsewhere), the slider (220 wide, the green track, its value in
Martian Mono; written 450 ms after it stops moving), the segmented
control. A control that does not apply now (the slider while its switch is
off; everything while the file does not read) is drawn at 45 % and inert.

## Words

Every program's words, the Settings' and the shell's alike, are in the
catalogue of `crates/hocus-words` (decision 0006): `words/en.toml`, the
reference, and one file for each other language (`words/fr.toml`). The
build compiles them into `hocus_words::<section>::<KEY>` and
`hocus_words::<section>::<key>(lang, …)`; `hocus_words::Lang` is the one
language type.

**To add a string**: add its key to `en.toml` and to every other file,
in the section of the code that says it (`[settings.appearance]`,
`[shell.lock]`, `[perf.signal]`). A plain text becomes a constant
(`hocus_words::shell::lock::PASSWORD.get(lang)`, a `Text`; the Settings'
tables hold them as they are). One placeholder, `{name}`, is a parameter
(`words::found_in(lang, dir)`); several are the fields of a struct named
after the key, so none can be swapped
(`words::now_shows(lang, words::NowShows { left, now, then, title })`);
`{{` and `}}` are braces. A count is `{ one = "…", other = "…" }` and its
function takes `n`: `one` is 1 in English, 0 and 1 in French. A list
(`["lundi", …]`) is the same length in every file. A text made in code
from the catalogue's is `Text::per_lang(|lang| …)`; a name the same in
every language, `Text::same(…)`. The build stops on a key a file lacks or
has too many of, and on a placeholder English does not have.

**To add a language**: copy `en.toml` to `words/<code>.toml` (`de`), set
its `[language]` table (`code`, `variant = "German"`, `name =
"Deutsch"`, `plural`: `n=1`, `n<2` or `none`), translate every value.
`Lang::German` exists from then on, chosen by a locale starting with its
code or by `[locale] language = "de"`; nothing else changes. CI proves
it: `HOCUS_WORDS_TEST_LANGUAGE=1 cargo check --workspace --all-targets`
builds everything with a third language, `xx`, English's words in a file
of its own. City and country names, and XKB's layouts' names, come from
their own tables: a language they lack says them in English.

## Énergie (6.10)

Built 2026-11-06 (issue #410), from the approved spec (the issue's last
comment) and its mockup's variant A: 7.2's order on the page, with a
timeline; the power mode here too; one "lid closed" choice for both
sources. `src/power.rs` (the rows, the timeline's steps, the battery's
words), `src/power_bus.rs` (the system bus), `src/app/power_page.rs` (the
page). The compositor acts on every key, live (docs/design/idle.md).

**The page**, under its title and its line ("Quand l'écran s'assombrit,
se verrouille et s'éteint, quand l'ordinateur se met en veille ; le
couvercle, le bouton d'alimentation et l'économie d'énergie."):

1. **The battery's card**, read only: the battery drawn to its level
   (green, amber at 20 % or less, peach at 10 % or less; a bolt on AC),
   "82 %", 3.7's line ("Sur batterie · 3 h 40 restantes", "Branché · en
   charge, plein dans 25 min", "Branché, plein", "Branché, ne charge pas"),
   and on the right "État de la batterie : 91 % de sa capacité d'origine"
   when UPower knows it. Without a battery: "Sur secteur", "Cet ordinateur
   n'a pas de batterie : un seul jeu de délais, pas de couvercle.", a bolt.
2. **ÉCRAN ET VEILLE**, the segmented control on its line (with a battery
   only; it starts on the source UPower says, else the kernel's supplies):
   "Assombrir l'écran après", "Éteindre l'écran" (its line "Après
   l'assombrissement, …" with locking off; inert while the dim is
   "Jamais"), "Mettre en veille après", then **the timeline** in the same
   card: a dot a step with its time above (Martian Mono) and its name
   under ("dernière activité", "assombri", "verrouillé", "écran éteint",
   "en veille" or "pas de veille"), in order, not to scale (12 % at least
   apart; labels kept clear of each other), a step that is off not drawn,
   a sleep sooner than the dim first. It follows the source and every
   change, without motion; it is not in the `Tab` order.
3. **VERROUILLAGE**, "Super+L verrouille à tout moment" on its line (the
   `lock` shortcut as bound): "Verrouiller après l'assombrissement",
   "Verrouiller avant la mise en veille".
4. **COUVERCLE ET BOUTON** (6.1's rows), "BOUTON" and the button's row
   alone without a lid (UPower's `LidIsPresent`; without UPower, a battery
   means a lid). Without logind on the bus, the lid's and the button's
   lines say "Le système décide (logind indisponible)." in amber.
5. **ÉCONOMIE D'ÉNERGIE**: "Mode d'énergie" ("Nouveau"), its line "Le même
   que dans le panneau de la batterie.", a segmented control "Économie |
   Équilibré | Performance" (`←`/`→`); a mode the machine lacks drawn faint
   and inert with 3.7's line; performance held back: its reason. Without
   power-profiles-daemon: "Les modes demandent le service
   power-profiles-daemon, absent de cet ordinateur." in amber, the control
   inert, and the automatic saver and its slider inert, its line "Elle
   passe par les modes : sans eux, rien à allumer.". Without a battery,
   the mode alone.
6. **BATTERIE** (with a battery; issue #896, the approved mockup's
   section): "Limiter la charge à 80 %", its line "La batterie s'use
   beaucoup moins vite quand l'ordinateur reste souvent branché", then
   "Charger à 100 % une fois", its line "Pour une journée loin d'une
   prise ; la limite revient une fois débranché" and its button "Charger
   à 100 %" (inert while the limit is off; lifted, its line "Limite levée :
   la batterie charge jusqu'à 100 %, et la limite revient une fois
   débranché" and the button inert). When no battery has the threshold
   (`charge_control_end_threshold` in `/sys/class/power_supply`,
   `HOCUS_POWER_SUPPLY_DIR` in tests), the switch's row is greyed whole
   with "Ce portable ne permet pas de limiter sa charge" and the button's
   row is not there.

The keys:

| Row | On AC | On battery |
|---|---|---|
| Assombrir l'écran après | `[idle] delay` (seconds, or `"off"`) | `[power.battery] idle` |
| Éteindre l'écran | `[power.ac] screen-off-after` (`"30s"`) | `[power.battery] screen-off-after` (`"10s"`) |
| Mettre en veille après | `[power.ac] suspend-after` (`"never"`) | `[power.battery] suspend-after` (`"15m"`) |
| Verrouiller après l'assombrissement | `[power] lock-on-idle` | |
| Verrouiller avant la mise en veille | `[power] lock-before-sleep` | |
| Couvercle fermé | `[power] lid` (`suspend`, `lock`, `screen-off`, `nothing`) | |
| Rester allumé avec un écran branché | `[power] lid-ignored-when-docked` | |
| Bouton d'alimentation | `[power] power-button` (`ask`, `suspend`, `power-off`, `nothing`) | |
| Limiter la charge à 80 % | `[power] charge-limit` (`false`) | |

**The charge limit** (#896) is the battery's own threshold, kept by its
firmware: the compositor sets `charge_control_end_threshold` to 80 while
`[power] charge-limit` is on, 100 when it goes off, as the session starts
and as the file changes, through the package's helper
(`pkexec /usr/libexec/hocuspanda/charge-limit 80|100`, packaging/README.md;
crate `hocus-charge`); where the firmware refuses an end above its start
threshold, the start goes to 75 first (95 with 100, so that a battery at
80 % charges). A value the batteries hold already is not written again.
Only on a virtual terminal (the session's battery is the machine's), or
with a helper given (`HOCUS_CHARGE_HELPER`, run as itself; the tests' fake
sysfs). "Charger à 100 %" asks the compositor on the Settings' line
(`charge-full-once`): 100 % until UPower says the machine is on battery,
then 80 % again; the lift is kept in `$XDG_STATE_HOME/hocuspanda/
charge-lifted` meanwhile, so a restart keeps it, and the line says
`{"charge": {"lifted": …}}` back. The shell is told the limit that holds
(`ToShell::ChargeLimit`): the bar's battery gauge marks 80 %, and its
popover says "Branché, limité à 80 %" (bar.md, 3.7).
| Économie d'énergie automatique | `[power] auto-saver` | |
| Sous ce niveau de batterie | `[power] auto-saver-below` (5 to 50) | |
| Mode d'énergie | power-profiles-daemon's `ActiveProfile`, not the file | |

- **6.1's files**: where `[power.battery] idle` is absent the page shows
  `[power.battery] screen-off`; where `[power] lock-on-idle` is absent,
  `[power.*] lock-after` (off only when every source it names says
  `"never"`), as the compositor reads them. The page writes only the new
  keys; the old ones stay as they are.
- **The system bus** (`power_bus`), on a thread of its own: UPower's root
  (`OnBattery`, `LidIsPresent`), its display device (`IsPresent`,
  `Percentage`, `State`, `TimeToEmpty`, `TimeToFull`), the battery
  device's `Capacity`; power-profiles-daemon's `ActiveProfile`, `Profiles`,
  `PerformanceDegraded`; whether `org.freedesktop.login1` has an owner.
  Read as it starts and on a `PropertiesChanged` under
  `/org/freedesktop/UPower` or an owner's change; only what changed goes
  to the window. Without a system bus nothing is known: no amber lines.
- **The power mode** chosen: asked of power-profiles-daemon, toasted "Mode
  d'énergie : Économie" with "Annuler", `Ctrl+Z` and `Ctrl+Shift+Z` as a
  file's change.
- Search: the rows' words and the spec's ("rideau", "dpms", "auto-lock",
  "profil", "santé", "seuil"…), and the battery's health, the power mode
  and the charge limit as rows outside the file.

Tests: `crates/hocus-compositor/tests/settings_power.rs` (a fake UPower,
power-profiles-daemon and logind on a private system bus): the page in
7.2's order and its timeline following the delays and the source; locking
off and the dim never; the power mode, its toast and `Ctrl+Z`; without
power-profiles-daemon; without a battery; without logind; a file 6.1
wrote; at rest, nothing drawn.

## Son (6.5)

Built 2026-11-05 (issue #405), from the approved mockup
([variant A](https://claude.ai/artifact/LBfcAFNRETnVMi6Kj4HThi)) and the
spec in the issue's last comment. The maintainer decided on 2026-11-05:

- variant A: two groups of ticked rows, the output's then the input's,
  then the applications;
- no `[sound]` table in `config.toml`: PipeWire remembers everything
  (since #897, the table holds only `boost`, below);
- the microphone's meter listens while the input group is on screen, and
  the bar's in-use sign shows "Réglages" meanwhile;
- the alert sound and volume above 100 % stay out until their ticket (no
  "PLUS TARD" group).

**The page**, under its title and its line ("Les sorties, les entrées et
leurs profils ; le volume de chaque application."):

- **SORTIE**: the outputs' card, one row each in PipeWire's order (the
  sink's node id), the row one button: a 32 px tile (blue for the one in
  use) with the popover's icon (speaker, headphones, screen), the name
  (`node.description`, as the popover says it), a line of what it is
  ("Intégrés au portable" for a built-in or PCI device, "Bluetooth" with
  " · mode appel" in call mode, "Écran externe", "USB", else its device's
  description), its own volume ("45 %", "muet"), and the green check on
  the one in use. A click makes it the default (`wpctl set-default`),
  which keeps its own volume. Then the chosen output's card: its caption,
  "Volume" (mute button, 220 px slider of the sound's gauge, the value;
  0–100 %, applied as it moves, moving it unmutes), "Profil" (a menu when
  its device has more than one profile, its "Off" never offered; else the
  profile as text, "Le seul que propose cet appareil."; no row for a sink
  of no device), "Balance" ("G" … "D", −100 to +100 by tens, its fill
  from the centre; inert for a mono output) with "Tester" on its row.
  Under it, in a card of its own (#897, approved 2026-11-20): the switch
  "Autoriser plus de 100 %" / "Allow more than 100 %", its line "Jusqu'à
  150 %, pour une vidéo ou un appel trop faible. Le son peut grésiller.",
  `[sound] boost` (off by default), the next `Tab` stop after "Tester". On,
  the bar's sound gauge and its popover's master slider go to 150 % for
  every output (bar.md §4.2, §9); off, an output above 100 % comes back
  to 100 %. The page's own volume sliders stay 0–100 %.
- **ENTRÉE**: the same for the sources, "coupé" for a muted one; a
  Bluetooth headset in high quality whose microphone is not there yet is
  listed as "Micro du casque" ("… · le passe en mode appel (HFP)"): it
  switches the headset to its call mode's profile, then makes its source
  the default once it comes; choosing another input then takes the
  headset back to the profile it was in, if the page switched it. The
  input in use says " · Visioconférence l'utilise" (in `#F5A35B`) while an
  application records it. Its card: "Volume", and "Niveau": 24 segments
  of 7 px, 2 px apart, blue to `#8FB3FF`, the top tenth `#F5B44A`, empty
  while muted. The note under it.
- **APPLICATIONS**, "2 en cours" on the label's right: one row per
  application playing or recording now (grouped as 3.4b; a new one joins
  at the bottom, one goes with its last stream; none of the meter's own),
  its letter tile in the bar's colours, "Joue sur …" (+ " · enregistre
  …"), a menu ("Suit la sortie", with the output in use's name, then each
  output; `pw-metadata … target.object SERIAL`, `-d` to follow the default
  again), its mute button and a 140 px slider. None: "Aucune application
  ne joue de son." and its line. The note under it.

**What lives where.** Nothing of the page is in `config.toml`; the header
keeps "Enregistré". Choices (an output, an input, a profile, an
application's output) toast with "Annuler" and join `Ctrl+Z` with the
file's changes ("Sortie : Casque", "Musique joue sur Casque", "Annulé : la
sortie revient à Haut-parleurs.", the row lit); volumes, mutes and the
balance are heard at once, with no toast and no undo. Changes from
elsewhere (the popover, the keys) show as PipeWire says them. An output of
a device that goes while in use toasts "… déconnecté : le son passe par
…"; one that comes toasts that the sound goes back to it (with "Garder
…") or stays where it is (with "Passer à …").

**How it reads and writes.** The crate `hocus-sound` (no smithay, no
iced), shared with the bar: its follower runs `pw-dump --monitor` on a
thread of the Settings' own and sends the window what the page lists
when it changes; its setter's thread runs `wpctl` (`set-default`,
`set-volume`, `set-mute`, `set-profile`), `pw-cli set-param ID Props '{
channelVolumes: [ … ] }'` (the balance: the louder side at the volume;
and a volume on an output whose balance is not centred, which `wpctl`
would centre) and `pw-metadata` (an application's output), what was asked
meanwhile taken together. `pw-dump` says a metadata key taken away as an
update listing nothing: the metadata is then read again whole with
`pw-metadata -n default`. Before PipeWire 1.0.9 (Ubuntu 24.04 has 1.0.5),
`pw-dump` writes a metadata change out only at the graph's next change;
after writing an application's output, the setter runs `pw-metadata -n
default` once more, a client connecting after the write, so that the
page shows the output chosen at once.

**The meter** is a `pw-record` of the input in use (`target.object` its
serial, 16 kHz, one channel), its node `hocus-settings-meter` and its
application "Réglages" (given in `PIPEWIRE_PROPS`: PipeWire 1.0's
`pw-record` ignores `-P`), started and read on a thread of its own (raw
where `pw-record` has `--raw`, else past its container's header): the peak of each 33 ms on a
scale of decibels from −60, held and falling over 300 ms, sent only when
it changes (silence sends nothing). It runs while the page shows the
input group within the page's viewport and the microphone is not muted;
it stops when the page changes, the microphone is muted or the window
closes. Its capture stream, linked from the source, is what the bar's
in-use sign lists (5.12).

**"Tester"** plays, with `pw-play --target`, the freedesktop sound
theme's `audio-channel-front-left` then `-right` when installed, else a
0.4 s tone of 660 Hz on one channel then the other; each side 0.9 s, its
dot lit and its words ("À gauche…", "À droite…"); once in the middle on a
mono output.

**The search** finds the page's settings (`model::Outside`, settings that
live outside the file: their page draws their row `row:{id}`): "Sortie",
"Volume de la sortie", "Profil", "Balance", "Tester les haut-parleurs",
"Entrée", "Volume du micro", "Niveau du micro", "Volume des
applications", with the spec's nearby words; "casque" finds Sortie and
Entrée by « casque ».

**The keyboard**: the outputs' group is one `Tab` stop (`↑`/`↓` move the
ring, `Space`/`Enter` choose), then the mute button, the slider (`←`/`→`
5 %, `Page Up`/`Page Down` 25 %, `Home`/`End`), the profile's menu, the
balance (`←`/`→` 10), "Tester"; the input the same way; then each
application's menu, mute and slider.

**The home's card** says the output in use and its volume
("Haut-parleurs · 62 %").

## Bluetooth (6.7)

Built in parts from 2026-11-05 (issue #407), from the approved mockup
([variant A](https://claude.ai/artifact/TJuioNUbbBZY96NtB2m5Lx#bluetooth))
and the spec in the issue's last comment. The maintainer decided on
2026-11-05: variant A; the computer is visible to other devices only while
the page is open (no "Visible" switch); forgetting a device asks first;
the bar's "dans les Réglages" rows open this page and pair there. Built
in two parts: the switch, the paired devices, the devices around and
pairing without a code; then the "⋯" menu, the code and PIN sheets and
the bar's hand-off.

**The page**, under its title and its line ("Associer un appareil, avec ou
sans code ; le connecter, le renommer, l'oublier."), the words, icons,
order and battery colours of the bar's popover (bar.md §9):

- **The switch's card**: a 32 px tile (green while on), "Bluetooth", its
  line "Visible sous le nom « portable-alex » tant que cette page est
  ouverte." (the adapter's `Alias`), the switch (`Powered`). Turned off:
  the toast "Bluetooth coupé" with "Annuler", which joins `Ctrl+Z`.
- **MES APPAREILS**, "4 associés" on the label's right: those connected
  (the last connected first), then the others by name. Each row: its
  kind's tile (green while connected), its name (`Alias`), its line
  ("Connecté", "Connectée" for a mouse, a speaker, a gamepad or a tablet,
  " · batterie 82 %" from `Battery1`, the battery in `#F7B98A` at 15 % or
  less; "Pas connecté", " · se connecte seul quand il s'allume" for a
  trusted mouse, keyboard or gamepad; "Connexion…" with a spinner), and
  "Connecter" / "Déconnecter". A device that does not answer says the
  popover's "Il ne répond pas. Vérifie qu'il est allumé et à portée."
  under its row until the page is left. None: "Aucun appareil associé."
- **AUTOUR**, "Recherche…" with a spinner on the label's line for the
  search's first 10 s: the devices around, not paired, named, the
  strongest first, held in place while the pointer is over them, the
  keyboard is on them or something runs (newcomers join at the end). Each
  row: its tile, its name, its kind ("Écouteurs", "Casque", "Enceinte",
  "Souris", "Clavier", "Manette", "Téléphone", "Tablette", "Ordinateur",
  else "Appareil"), " · un code sera à vérifier" for a phone, a tablet or
  a computer, and "Associer": pair, trust, connect (the bar's); meanwhile
  its line says "Association…" with a spinner and the other rows are
  inert; paired, it moves to MES APPAREILS, connected. A pairing that
  fails (or asks a code, until the sheets come) says the popover's
  "L'association a échoué. Mets l'appareil en mode association et
  réessaie."; one the device gave up, "L'appareil a annulé
  l'association."; one the user cancelled says nothing. None: "Aucun
  nouvel appareil trouvé." The note under it.
- **The "⋯" menu** of a paired device (6.1's menu, 210 px, while
  Bluetooth is on): "Renommer…" (the name becomes a 240 px field, selected;
  `Enter` sets `Alias`, `Esc` lets it go, empty gives back its own name;
  toast "Renommé : « … »." with "Annuler"), "Se connecter seul" (checked
  when `Trusted`; toast "« … » se connecte seul." / "… ne se connecte plus
  seul." with "Annuler"), a divider, "Oublier cet appareil" (`#F7B98A`):
  the 400 px sheet "Oublier « … » ?", "Annuler" / "Oublier" (`#F2945B`),
  then `RemoveDevice`, the row goes, toast "« … » oublié." without
  "Annuler", which `Ctrl+Z` skips.
- **The sheets of a pairing** (440 px, over a scrim), by what BlueZ asks
  the page's agent: a number to compare (`RequestConfirmation`: the code
  in Martian Mono 34 as two groups of three, "Il reste 57 s", "Annuler",
  "Le code est le même"; the device's kind named: "le téléphone",
  "l'ordinateur", "la tablette"); a code to type on the device
  (`DisplayPasskey`: six 36 × 46 cells, those typed lit green, "3 chiffres
  tapés sur 6", "Annuler", which cancels the pairing; `DisplayPinCode` the
  same without the count); a PIN or a passkey to give (`RequestPinCode`,
  `RequestPasskey`: the "Code PIN" field, its hint, "Annuler", "Associer");
  a device pairing by itself (`RequestAuthorization`: "« … » veut
  s'associer à cet ordinateur.", "Refuser", "Associer"). `Enter` accepts,
  `Esc` cancels; BlueZ's `Cancel` closes the sheet. A device that starts
  the pairing while the page shows reaches the same sheets. Only the
  countdown draws, each second, while its sheet shows.
- **PLUS TARD**, inert with the amber chip: "Nom de l'ordinateur" (the
  adapter's `Alias`) and "Recevoir des fichiers".
- **Off**: the line "Coupé. Tes appareils restent associés : ils
  reviennent quand tu le rallumes."; MES APPAREILS at 45 % and inert;
  AUTOUR not drawn, no search. **Blocked** (`PowerState` "off-blocked",
  rfkill): the line "Bloqué par l'interrupteur sans fil ou le mode avion."
  in `#F7B98A`; the switch asks BlueZ, which refuses, and it stays off.
  **No adapter, or no BlueZ**: the info box "Aucun adaptateur Bluetooth.
  …", nothing else.

**What lives where.** Nothing of the page is in `config.toml`: BlueZ
keeps the pairings, the names and the trust; the header keeps
"Enregistré". Changes from elsewhere (the bar's popover, a device coming)
show without a toast.

**How it reads and asks.** The crate `hocus-bluetooth` (no smithay, no
iced), shared with the bar, which moved its BlueZ thread there: on a
thread of the Settings' own, it reads BlueZ's objects with
`GetManagedObjects`, then follows `InterfacesAdded`/`Removed`,
`PropertiesChanged` under `/org/bluez` and BlueZ's owner, nothing polled,
and sends the window what the page shows when it changes; what the page
asks goes to that thread, and calls that wait on a device run aside
(`Connect` 20 s at most, `Pair` 30 s, a minute from its start once a code
shows, then given up). While the page shows in the open window:
`StartDiscovery`, the adapter `Pairable` and `Discoverable` (BlueZ's
`DiscoverableTimeout` left as it is, and `Discoverable` set again when the
timeout ends it), and the Settings' agent (`org.bluez.Agent1`,
`KeyboardDisplay`) registered and made BlueZ's default
(`RequestDefaultAgent`), so that a device pairing by itself reaches the
page. The agent waits for the user's answer without holding the thread,
and lets through only the device the page pairs, or one the user
accepted. Leaving the page or closing the window: `StopDiscovery`,
`Discoverable` false, `UnregisterAgent`; as the program ends it waits half
a second at most for them. The bar's agent (`NoInputNoOutput`) stays, not
the default. A device that never answers the question is refused once its
minute is over. Without a system bus, the thread says so once; only what
changed reaches the window.

**From the bar.** The popover's rows "dans les Réglages" (a phone, a
tablet, a computer, a device whose pairing asked a code) start
`hocus-settings bluetooth --pair ADDRESS` and close the popover; the page
opens (or comes forward, `--pair` going with the second launch) and pairs
that device as soon as BlueZ lists it. The popover's last row, "Réglages
du Bluetooth…", opens the page.

**The search** finds "Bluetooth" (bt, sans fil), "Mes appareils" (casque,
écouteurs, souris, clavier, enceinte, manette), "Associer un appareil"
(appairer, jumeler, ajouter, code, pin), "Oublier un appareil", "Renommer
un appareil", "Se connecter seul" (the paired devices' card lights) and
"Visible" (découvrable; the switch's card), in both languages.

**The keyboard**: the switch, then MES APPAREILS and AUTOUR, one `Tab`
stop each; `↑`/`↓` move the ring, `Enter` or `Space` acts on the row's
button; on a paired device `Shift+F10` or the menu key opens its menu,
`F2` renames it, `Delete` asks to forget it.

**The home's card** says "2 appareils connectés", "Aucun appareil
connecté", "Coupé", or "Aucun adaptateur".

## Réseau (6.6)

Approved 2026-11-05 (issue #406), from the mockup
([variant A](https://claude.ai/artifact/TJuioNUbbBZY96NtB2m5Lx#reseau)) and
the spec in the issue's last comment. The maintainer decided:

- variant A: the saved networks on a sub-page, the forms in a sheet over
  the page;
- airplane mode turns off Wi-Fi **and** Bluetooth (and mobile broadband),
  then turns back on what was on before, not everything;
- the networks around are listed on the page too;
- VPN in v1: a WireGuard or OpenVPN file imported, no form.

Built in three parts: airplane mode, the Wi-Fi, the network in use, the
saved networks, the networks around and a WPA network's sheet (#654);
the hidden network, the 802.1X and WEP sheets, the cable, `--join`
(#661); the VPNs, the bar's popover's "dans les Réglages" rows and
"Réglages du Wi-Fi…", the bar's airplane mode (the third).

**The page**, under its title and its line ("Le Wi-Fi et ses réseaux
enregistrés, les réseaux masqués et d'entreprise, le câble, les VPN et le
mode avion."); rows with a 32 px tile (green for what is on or connected,
blue for airplane mode on):

- **Mode avion**, a card of its own: "Coupe le Wi-Fi et le Bluetooth ; un
  câble reste branché." and its switch; on, the line turns `#F5C46E`
  ("Activé : le Wi-Fi et le Bluetooth sont coupés.") and the tile blue.
  Without `/dev/rfkill`, the row is inert and says so.
- **WI-FI**: the switch (`WirelessEnabled`; "Aucune carte Wi-Fi." without
  an adapter; "Bloqué par l'interrupteur sans fil." and inert when a
  switch blocks the radio; in airplane mode "Coupé par le mode avion.
  L'allumer ici le rallume seul.", and turning it on unblocks the Wi-Fi's
  radio alone); the network in use (its signal, "Connecté · WPA2 · 5 GHz ·
  signal fort", "Adresse … · par la box …", the sign-in page's amber line
  behind one), "Déconnecter" and "Détails" (the sub-page, this network
  unfolded); "Réseaux enregistrés" with their count and a chevron;
  "Réseau masqué" ("Un réseau qui ne dit pas son nom : on le tape pour le
  rejoindre.") and its "Rejoindre…", while the Wi-Fi is on.
- **RÉSEAUX DISPONIBLES** while the Wi-Fi is on: "Recherche…" with a
  12 px spinner while a scan runs; one 46 px row per network around but
  the one in use, strongest first (3.5's list), the order held while the
  pointer is over the list or the keyboard is in it; its lock, its line
  ("WPA2", "WPA3", "Ouvert · une page de connexion peut s'afficher",
  "Entreprise (802.1X) · …", "WEP · …" in `#F7B98A`, " · enregistré"),
  "Se connecter" (open or saved: joined at once, the row says
  "Connexion…" with a spinner, the others inert) or "Se connecter…" (the
  sheet). The note under it.
- **CÂBLE**, with an Ethernet device: "Câble", its line the device
  ("Adaptateur Ethernet USB" when its sysfs path is on USB, else "Port
  Ethernet") and its state ("· débranché", "· connecté"); its value
  "Débranché", or green "Connecté · 1 Gb/s · 192.168.1.30" (`Speed` of
  `Device.Wired`, the IPv4 address). No control.
- **VPN**: a row per NetworkManager VPN connection (`vpn`, `wireguard`),
  by name: a shield tile (green while on), its name, its line ("WireGuard
  · coupé", "OpenVPN · off", green "Connecté depuis 09:12 · WireGuard ·
  10.8.0.6": since when the page's thread saw it on, the address of its
  IPv4 configuration; "Connexion…" with a spinner; failed, in `#F7B98A`,
  "La connexion a échoué : <why>", NetworkManager's reason in words, until
  it is tried again), a 30 px "⋯" and its switch (`ActivateConnection`
  with no device, `DeactivateConnection`). The "⋯" menu: "Renommer…" (the
  name becomes a field: `Enter` writes `connection.id`, `Esc` gives up),
  "Se connecter seul" (ticked, `connection.autoconnect`), a divider,
  "Supprimer" (`#F7B98A`: deleted at once, "VPN « Travail » supprimé."
  with "Annuler", which gives it back with its settings and the secrets
  that read, on again if it was). Then "Ajouter un VPN" and "Importer un
  fichier…": the portal's chooser (`*.conf`, `*.ovpn`), then `nmcli
  connection import type wireguard|openvpn file PATH` on the page's
  thread (NetworkManager's own importers and plugins), the connection then
  made not to connect by itself (`Update2`); toast "VPN « Travail »
  ajouté." with "Annuler" (deleted: "Annulé : VPN « Travail » retiré.", not
  redone). An OpenVPN file with a bare `auth-user-pass` opens a sheet for
  the user name and the password first, saved with it (`vpn.data`
  `username`, `password-flags` 0, `vpn.secrets` `password`). A plugin
  missing: "Le module OpenVPN de NetworkManager n'est pas installé
  (network-manager-openvpn)."; another refusal: "NetworkManager n'a pas
  importé le fichier : …".

**The saved networks' sub-page**: "‹ Réseau", its title and line, one row
per saved Wi-Fi connection, the one in use first, then by
`connection.timestamp` ("Connecté maintenant · WPA2", "Il y a 2 h ·
WPA2", "Hier", "Il y a 12 jours · ouvert", "Jamais utilisé"). A click
unfolds one: "Se connecter seul" (`connection.autoconnect`), "Mot de
passe" (dots; the eye reads it with `GetSecrets`, never before; "Changer…"
makes the field editable, `Enter` saves it, `Esc` gives up), the 802.1X
identity, the details of the one in use (address, gateway, DNS, MAC
address, band and speed), "Oublier ce réseau". Forgetting deletes the
connection at once (left first if in use), toasts "« Café Lomi » oublié."
with "Annuler", and joins `Ctrl+Z`: the undo gives the connection back
with its settings, its UUID and the secrets that could be read
(`AddConnection`), and joins it again if it was in use ("… revient, sans
son mot de passe." when a secret did not read).

**The sheet**: a 460 px panel (the mockup's `#1d2333 → #171c29`, top to
bottom) over a `rgba(7,9,15,0.62)` scrim, "Se connecter à « … »" or
"Rejoindre un réseau masqué", its
fields by kind; the keyboard starts in the first empty one, what is typed
before a field takes the keyboard goes in it, `Tab` goes through the
fields and the buttons and never out:

- **WPA, WPA3**: "Mot de passe" (dots, its eye), 8 characters at least.
- **WEP**: "Mot de passe": 5 or 13 characters, or 10 or 26 hexadecimal
  digits, sent as a key (`wep-key-type` 1), anything else as a passphrase
  (2); `key-mgmt` `none`.
- **802.1X**: its line ("Un réseau d'entreprise ou d'école : …"),
  "Méthode" (PEAP, TTLS, TLS) and "Authentification interne" (PEAP:
  MSCHAPv2, GTC; TTLS: PAP, MSCHAPv2, MSCHAP, CHAP; none for TLS) side by
  side, "Identifiant", "Mot de passe" (PEAP, TTLS) or "Certificat
  personnel" and "Clé privée" (the portal's file chooser, `*.pem`,
  `*.crt`, `*.key`…) and "Mot de passe de la clé" (TLS), "Certificat de
  l'autorité" ("Ceux du système": `system-ca-certs`; "Choisir un
  fichier…": the chooser, the file's name then shown; "Ne pas vérifier",
  with its amber line) beside "Domaine du serveur"
  (`domain-suffix-match`), its hint under them. Files go to
  NetworkManager as `file://` blobs; secrets with their flags 0.
- **Hidden**: "Nom du réseau" first, then "Sécurité" ("Aucune",
  "WPA/WPA2 personnel", "WPA3 personnel", "WPA/WPA2 entreprise", "WEP"),
  then that kind's fields; joined by its name (`802-11-wireless.hidden`),
  no access point given.

The menus are the sheet's own (6.1's look, the green tick, under their
button or over it when the window ends first; `Esc` closes one first).
"Annuler" and "Se connecter" (green once what is needed is filled in;
`Enter` in a field connects). While it connects: "Connexion…" and a
spinner, the fields inert; refused: "Mot de passe incorrect. Vérifie-le
et réessaie.", the password's rim `#F2945B`, the sheet kept, the line
gone once the password is edited; another failure: "La connexion a
échoué. Réessaie."; joined: the sheet closes. Everything is sent in one
`AddAndActivateConnection`, its secrets saved with it; a connection added
that fails is deleted (3.5's).

**`--join SSID`** (the bar's popover's "dans les Réglages" rows; its
"Réglages du Wi-Fi…" opens the page): the page, then that network's sheet once NetworkManager lists it
(joined at once if it is open or saved); a second launch with it brings
the window forward on that sheet.

**What lives where.** Nothing in `config.toml`; the header keeps
"Enregistré". The connections live in NetworkManager; airplane mode in
rfkill, what was on before it in `$XDG_STATE_HOME/hocuspanda/airplane`.
Airplane mode, the Wi-Fi's switch and a network forgotten toast with
"Annuler" and join `Ctrl+Z`; connecting and disconnecting say themselves
on their rows. Changes from elsewhere (the popover, nmcli) show without a
toast. A change NetworkManager refuses toasts "Le système a refusé :
<its message>" when polkit refused it, else "NetworkManager n'a rien
changé : …"; the page keeps what NetworkManager says.

**How it reads and writes.** The crate `hocus-network` (no smithay, no
iced), the bar's NetworkManager follower moved out of the shell: a thread
of the Settings' own reads NetworkManager whole, then follows its signals,
and keeps the devices' IP configurations and the saved connections'
settings (never their secrets); the page gets its details
(`View::details`) when they change. Its asks: `RequestScan` each time the
page shows; `WirelessEnabled`; 3.5's joins; `Disconnect`; `Update2` (to
disk) for `connection.autoconnect` and a password, NetworkManager keeping
the secrets an update leaves out; `GetSecrets` for the eye and before a
`Delete`; `AddConnection` to give one back. **The radios**:
`hocus_network::rfkill` reads `/dev/rfkill` (the session's user has it
through logind's seat access) on a thread of its own, the radios said as
it opens then each change (a hardware key's too); airplane mode is every
Wi-Fi, Bluetooth and mobile broadband radio blocked; turning it on writes
which of those kinds were on, then blocks each kind
(`RFKILL_OP_CHANGE_ALL`); off unblocks those kinds only (all of them when
the file names none). NetworkManager and BlueZ follow rfkill by
themselves; the Bluetooth page's code is not touched.

**Without NetworkManager** on the system bus: 6.1's amber banner
"NetworkManager ne répond pas", the rows "Inconnu" at 45 %, inert; the
page fills in when NetworkManager gets an owner.

**The search** finds "Mode avion", "Wi-Fi", "Réseaux enregistrés",
"Réseau masqué", "Réseau d'entreprise" and "WEP" (the networks around),
"Câble" and "Adresse IP" (the network in use's row) by the spec's words.

**The keyboard**: the switches, "Déconnecter", "Détails", the saved
networks' row, "Rejoindre…", then the networks around as one `Tab` stop (`↑`/`↓`,
`Enter` or `Space` connects); on the sub-page "‹ Réseau", the saved
networks as one stop (`↑`/`↓`, `Enter` unfolds, `Delete` forgets), then
the unfolded one's switch, eye, "Changer…" and "Oublier". The sheet keeps
`Tab` among its fields and its buttons (its menus are the mouse's); `Esc`
closes its menu, then it.

**The home's card** says the connection in use: "Wi-Fi · Maison",
"Câble", "Hors ligne", "Mode avion".

## Écrans (6.9)

Built 2026-11-05 (issue #409), variant A of the
[mockup](https://claude.ai/artifact/NpviTjpi82usEsSWkM9XFA): the
arrangement on top. The maintainer decided: variant A; rotation drawn but
"Plus tard", with no effect; the scale written at once with "Annuler",
the resolution and the refresh rate through the 15 s "Garder ?"; VRR an
on/off switch, off by default. `src/screens.rs` (the compositor's line,
the arrangement's geometry, the page's settings for the search) and
`src/app/screens.rs` (the page, its drawing, its menus, the dialog): the
page draws itself, its keys holding a screen's name.

**The compositor is the source.** The window opens a line of the
compositor's control socket (`HOCUS_SOCKET`, `msg screens`) on threads of
its own; the compositor writes the screens on it as one JSON line each
time they change (a screen plugged or unplugged, the file read again, a
trial, the lid, the primary screen), then a trial's seconds left.
`hocus msg outputs` prints the same JSON once. Each screen: its connector,
whether it is built in, its size in mm, its modes (width, height, mHz,
native), its mode, its scale and whether the file sets it, the scale it
takes by itself, its logical place and size, VRR offered and on, on, plugged,
lid closed, primary, the file's mode and whether the screen offers it; a
screen unplugged this session is listed with its place and when. Nothing
comes from the session bus.

**The page**: "Écrans", its line; DISPOSITION with "Identifier", the
drawing (196 high, a dot every 14 px; each screen at its logical size,
0.1 px per logical px at most, centred; its number's disc, its name, its
mode, its scale when the file sets one; the bar's strip on the primary
screen, 196 or 56 logical wide; dashed for a screen off, unplugged or
behind its closed lid) and its line; the notes of a screen missing (blue);
the chosen screen's group (its number, its name in capitals, "Principal",
its connector, size and density), its rows "Utiliser cet écran",
"Résolution" (native first), "Fréquence" (inert with one rate), "Échelle"
("Automatique (100 %)", 100 to 200 %; "Comme 2048 × 1280", its density,
the bar's mini form under 1796 logical), "Fréquence variable (VRR)"
(inert when not offered), "Rotation" ("Plus tard", inert); TOUS LES
ÉCRANS with "Écran principal" (Automatique or a screen) and, with two
screens on or more, "Deux écrans" (mirroring, below);
ÉCLAIRAGE NOCTURNE (#436): "Éclairage nocturne" (a switch, "Des couleurs
plus chaudes le soir, moins de lumière bleue."), "À partir de" (18:00 to
23:30, every half hour), "Jusqu'à" (05:00 to 09:30) and "Température"
(a slider, 2500 to 6000 K by 100, "3500 K"), the last three inert while
it is off: the model's rows, written at once by the file's worker.
Screens are numbered 1 for the
built-in panel, then by connector, and named "Écran du portable", "Écran
externe 34 pouces" (its EDID's size), or "Écran 2" when its size is not
known.

**Identifier** (#927, approved 2026-11-23, mockup s32-half-built): for
3 s, the drawing shows its numbers large, and each screen on shows its
number in its middle (Manrope SemiBold 168 px), its name and resolution
under it ("Écran du portable · 2560 × 1600", 22 px, dim), in a rounded
glass box (`rgba(14, 17, 28, 0.94)`, the magnifier's pill's: the
mockup's 78 % let a window's text show through, with nothing blurred
behind; a 1 px rim at 14 % white, radius 36, its shadow 0 14 40 at
45 %). The Settings say what each screen shows on their line (`identify
[{"output":"eDP-1","number":1,"words":"…"}]`), so that the screens and
the drawing never disagree; the compositor draws it over the windows and
the bar, on the screen only (never in a capture, a recording or a
share), taking neither the keyboard nor the pointer. It fades in and out
in 200 ms, at once with reduced motion; a click let go anywhere, or
`Esc`, sends it away early, and still goes where it was going; a second
"Identifier" counts the 3 s again, without going out
(`crates/hocus-compositor/src/identify.rs`). Nothing draws at rest.

**Dragging** a screen (4 px before it counts) shows where it lands, a
dashed green outline: on the side of the other nearest its centre (the
centres' offset over half their summed sizes, the larger axis wins),
flush, at least 200 logical px shared, caught by aligned edges or
middles within 120 logical px. Let go, it slides there in 200 ms (none
with reduced motion) and both screens' places are written, normalised
so that the smallest x and y are 0; dropped where it was, nothing is
("Lâché à sa place : rien ne change."). A click chooses a screen; `Tab`
reaches each, `Enter` or `Space` chooses it, the arrows put it on that
side of the other, tops or lefts aligned. A size changed (mode, scale)
while the file places the screens writes the places too, keeping the
side and the alignment.

**Tried first**: a resolution or a refresh rate (a new size keeps the
rate when it has it, else takes its highest) is asked of the compositor
(`try NAME mode=WxH@HZ`), which applies it without the file and counts 15 s
on its own clock: the dialog over the window shows the seconds it is told
(a ring, "Garder cette résolution ?", what the screen shows now and what
it goes back to, "Revenir", "Garder" with the focus; `Tab` between them,
`Esc` reverts), and the header says "À confirmer" with an amber dot.
Nothing pressed, `Esc`, "Revenir", or the window gone (its line closes):
the compositor takes it back and nothing is written. "Garder" keeps it
(`keep ID`) and writes `mode`, with the toast "Gardé : 2560 × 1080 à 60 Hz
sur l’écran externe 34 pouces" and its "Annuler", which goes straight
back.

**Written at once**, with the toast's "Annuler" and `Ctrl+Z`: a place,
the scale, the primary screen, VRR, a screen turned off or on. "Annuler"
takes each key back as the file had it: a key the file did not hold is
taken out, with its table when that one is left empty and has no comment
(the file then is byte for byte what it was). These keys go through the
file's worker together (`Ask::Keys`), as 6.1's do one by one.

| Row | Key |
|---|---|
| Disposition | `[outputs.NAME] position = [x, y]`, every screen plugged |
| Utiliser cet écran | `[outputs.NAME] enabled = false` (on: taken out) |
| Résolution, Fréquence | `[outputs.NAME] mode = "2560x1600@60"` |
| Échelle | `[outputs.NAME] scale` (Automatique: taken out) |
| Fréquence variable (VRR) | `[outputs.NAME] vrr = true` (off: taken out) |
| Écran principal | `[panel] output` (Automatique: taken out) |
| Éclairage nocturne, Quand, À partir de, Jusqu'à, Température | `[night-light] enabled`, `schedule`, `from`, `to`, `temperature` |

**ÉCLAIRAGE NOCTURNE / NIGHT LIGHT** (#436; when, approved 2026-11-23,
mockup s32-half-built, #929): the switch; "Quand", a segmented control,
"Avec le soleil" (the default) / "Heures fixes", `[night-light] schedule
= "sun" | "hours"`. With the sun, a row says today's hours at the
weather's place, "Coucher 17:12 · lever 07:58", and under it "À
Saint-Étienne, le lieu de la météo" (a polar day or night: "Le soleil ne
se couche pas aujourd’hui", "… ne se lève pas …"); without a place, "Choisis un lieu dans
Météo", "En attendant, aux heures ci-dessous." and the link "Météo ›",
with the two hours' rows under it, which apply meanwhile. With the fixed
hours, "À partir de" and "Jusqu'à" (every half hour). Then
"Température". The rows after the switch are inert while it is off.
`src/app/screens/night.rs` draws the group; the log's
`screens.night` says its rows and the sun's row.

**With two screens or more** (#417, windows.md §12 "Sets of screens"),
the place, the mode, the scale, VRR and the primary screen are the set
in use's: written into its `[[screen-sets]]` table (`[screen-sets.outputs.
"IDENTITY"] position`, `mode`, `scale`, `vrr`; the set's `primary`, an
identity), made with its `screens` when its first key is written and
taken out when "Annuler" leaves nothing but them. "Utiliser cet écran"
stays `[outputs.NAME] enabled`. With one screen, `[outputs.NAME]` as
above: those stay the defaults every set starts from.

**ENSEMBLES D'ÉCRANS / SCREEN SETS** (#417, the s8a mockup's state 4),
under the arrangement's notes, once more than one set is known: a card, a row per set the compositor
knows (those seen, kept in the state directory, and those in the file;
its line's `sets`), the one in use first and lit (the accent at 12 %, a
1 px ring at 40 %, radius 9). Each row: an icon of its screens' shapes
(each a 1.5 px outline, radius 3; the laptop 20 × 13, the others by
their proportions, 22 to 34 wide, bottoms aligned, 58 × 30 in all), its
name in 13.5 px semibold ("Portable + écran 27 pouces", the laptop
first then the largest; "Portable seul"; "écran externe" when a size is
not known) and its line in 12 px: "Maintenant" for the set in use, with
"· nouveau, sa disposition sera gardée" while the file has no table for
it; else when it was last in use ("Aujourd'hui, 09:12", "Hier, 18:04",
the weekday within a week, else the date); then "· 2 fenêtres
l'attendent" when windows wait for one of its screens. The others end
with a "⋯" button whose menu says "Oublier cet ensemble" / "Forget this
set": the compositor forgets it (`forget-set`, a tab before each of its
screens' identities) and its table leaves the file, with the toast
"Ensemble oublié : …" and its "Annuler" (the table back). Under the
rows, 12 px faint: "Chaque ensemble garde la place des écrans, leurs
résolutions, leurs échelles et l'écran principal." The search finds it
("oublier", "disposition", "screen sets"). Each screen of the line also
says its identity (`key`).

**The compositor follows the file** (`crates/hocus-compositor/src/
displays.rs`): the one watcher of the file (`reload.rs`, 6.12's) hands
the loop what it says, and the loop takes `[outputs]` and `[panel]
output` from it at once (windows.md §13). A file that does not read changes nothing.

**A screen missing**: unplugged, its dashed ghost stays at its place,
"Débranché · sa place est gardée", not chosen, with a note ("Écran
externe 34 pouces débranché à 14:02 — Sa place (…) et ses réglages sont
gardés…"); off by the file, dashed "Éteint", still chosen and dragged,
with its note; the lid closed over the built-in panel with another
screen on, dashed "Couvercle fermé", its rows inert, with its note. The
last screen on cannot be turned off (its switch is inert), and the
compositor keeps one on whatever the file says. A file whose places
overlap or leave a screen apart: the compositor puts them left to right
and the page says so.

**The search** finds the page's rows by their words and keys
("Disposition des écrans", "Identifier les écrans", "Utiliser cet écran",
"Résolution", "Fréquence", "Échelle" by « hidpi », "Fréquence variable
(VRR)", "Rotation", "Écran principal", "Deux écrans" by « miroir », « recopier », « projecteur »,
"Éclairage nocturne"); they are model settings whose `Places::Page` say
their keys (`outputs.NAME.scale`) but are not slots of the file.

**Mirroring** (#931, windows.md §12 "Mirroring"): the row **"Deux
écrans"** ("Plusieurs écrans" with three or more), a segmented control
"Étendre | Recopier", its line "Chaque écran a ses fenêtres.", mirrored
"L’écran externe 55 pouces montre l’écran du portable."; not shown with
one screen on. Under it while mirrored, **"Montrer"**: a menu of the
screens on, the shown one ticked, which swaps it at once. "Écran
principal" is inert while mirrored, its value the shown screen, its line
"Celui qui est montré."; a mirror's "Échelle" and VRR are inert, its
scale's line "Celle de l’écran du portable.". The drawing shows one box
at the shown screen's size, "1 · 2", "Les deux écrans", "Même image",
the bar's strip, the other screen an outline 10 px right and 8 px up
behind it; nothing drags, and under it "Chaque écran garde sa place pour
la suite.". The choice is the compositor's, kept with the set of screens
in its state file, not config.toml: the page asks over its line, `mirror
IDENTITY` or `extend`, and the screens' JSON says `"mirrors": "eDP-1"`
for a mirror and the set's `"shown"`. Toasted "Recopie : l’écran du
portable sur l’écran externe 55 pouces" or "Recopie arrêtée", with
"Annuler" and `Ctrl+Z`.

"Identifier" mirrored says "1 · 2", "Les deux écrans · Même image" on
the screen shown, so on both.

Not built here (to confirm): a drop that would split three screens or more
(only two are drawn against each other); the mockup's strip of the day
under the night light's rows (the hours it warms drawn on a sky), left
out until the maintainer asks for it.

## Souris et pavé tactile (6.12)

Built 2026-11-05 (issue #446), variant A of
[the mockup](https://claude.ai/artifact/8huWi8Vafj8QZgLrCUT9aF), from the
spec in the issue's last comment. The maintainer decided: two groups,
the touchpad then the mouse, then the gestures, then a test area; the
gestures as switches on this page; "Coupé quand une souris est branchée"
kept, off by default; tap to click on by default.

- `src/mouse.rs` holds the rows, `src/app/mouse.rs` lays the page out
  and keeps the test area's state, `src/devices.rs` follows the devices.
- Under the title, a line links to Apparence et langue for the cursor's
  theme and size (6.2's keys; nothing is duplicated here).
- **PAVÉ TACTILE**, `[touchpad]` (every device that taps): Vitesse du
  pointeur `speed`, Toucher pour cliquer `tap-to-click`, Toucher puis
  glisser `tap-and-drag` (at 45 % while tap is off), Clic droit en
  appuyant `right-click` (`"two-fingers"` or `"corner"`; without the key,
  the touchpad's own, which the row shows), Désactivé pendant la frappe
  `disable-while-typing`, Défilement naturel `natural-scroll`, Défiler
  `scroll` (`"two-fingers"` or `"edge"`), Coupé quand une souris est
  branchée `off-with-mouse`.
- **SOURIS**, `[pointer]` (every other pointer): Vitesse du pointeur
  `speed`, Accélération `acceleration` (`"adaptive"`, `"flat"`),
  Défilement naturel `natural-scroll`, Gaucher `left-handed`.
- **GESTES DU PAVÉ TACTILE** (hidden without a touchpad; 6.13 below):
  since #893 a summary of what the gestures do, set in the shortcuts
  ("Gestures and corners" below), then what is left to applications.
- The speeds are a bipolar slider "Lente … Rapide" (172 wide, a tick at
  the middle, the fill from the middle to the knob, no number), written
  as decimals from -1.0 to 1.0 450 ms after it stops; the toast and the
  search say très lente, lente, moyenne, rapide, très rapide. `←`/`→`
  move it a tenth, `Page Up`/`Page Down` a half, `Home`/`End` to its ends.
- The toast adds the device: "Défilement naturel, pavé tactile : oui".
- **The devices** are the compositor's: the window follows `hocus msg
  input-devices follow` on `$HOCUS_SOCKET` on a thread of its own. Each
  group's label line names its device by kind and bus, never its
  vendor's name: "Intégré au portable", "Souris USB", "Souris Bluetooth",
  "2 souris". With no mouse the group is one line, "Aucune souris
  branchée" and that its settings stay in the file; with no touchpad, the
  same, "Aucun pavé tactile", and no gestures. With `off-with-mouse` on
  and a mouse plugged, the touchpad's line says "Coupé : une souris est
  branchée" in amber. A row no device plugged can take (edge scrolling on
  a pad without it, a choice of right click on a pad with one way) is at
  45 %, "Pas sur ce pavé tactile". Started outside Hocuspanda, the window
  knows no device and shows every row.
- **ESSAYER ICI**: a list of 16 lines to scroll and a target to click.
  The label line says what was recognised: "Reconnu : pavé tactile" for
  a finger's pixels, "Reconnu : molette de la souris" for a wheel's
  notches (Wayland's axis source, as winit gives it); under the list, the
  direction in force for that device; under the target, the last press
  ("Clic droit", with ": boutons inversés pour un gaucher" when
  left-handed is on); a double click (the toolkit's time) lights its dot
  for 1.4 s. Nothing done there is written.

**The compositor's side.** `Config` gains `pointer` and `touchpad`
(kebab-case; a key not known refuses the file as elsewhere, a value that
does not read is logged and its default applies). The tty backend gives
them to each libinput device as it is plugged in (`input_devices.rs`;
tap with the left-right-middle map), skipping and logging what a device
cannot take, and again to every device when the file changes: a thread
of the compositor's follows `config.toml` with inotify and sends the loop
what it now reads (`reload.rs`; a file that does not read changes
nothing). `hocus msg input-devices` says each device, what it can and
what it was given; `--follow` stays and says each one plugged, changed or
unplugged (`hocus_link::input`). Headless and winit have no libinput:
tests plug devices of their own, which keep what they would be given.

Choices made here (to confirm on the machine): the dashed rims of the
empty groups and of the target are drawn solid (iced draws no dashes);
a USB mouse is "Souris USB" (a wireless receiver is not knowable); the
list's lines read "Ligne N de la liste".

### The gestures' group (6.13)

Built 2026-11-06 (issue #447), variant A of the mockup, from the spec in
the issue's last comment; every question answered with its
recommendation (the launcher grows with four fingers and opens on
release; switching desktops stays three fingers only; the gesture always
follows the fingers). The compositor's side is launcher.md's "6.13, as
built". Since #893 the two switch rows below are a summary of what the
gestures do, set in the shortcuts (6.8, "Gestures and corners"), its
four-finger gestures greyed in the shortcuts' picker on a three-finger
touchpad; the note of what is left to applications stays.

- **The touchpad gestures group** ("GESTES DU PAVÉ TACTILE"), after the
  mouse group, hidden without a touchpad. On its label line's right,
  "Sur ce pavé : jusqu'à N doigts": the
  largest of the touchpads' finger counts, said by the compositor as
  `fingers=N` on each device's line of `hocus msg input-devices`. A
  touchpad's count is the most touches it senses (the largest
  `BTN_TOOL_*TAP` key its evdev capabilities set, read from sysfs as it
  is plugged), not libinput's tap finger count, which stops at three
  where the same touchpad swipes with four (#720). A gesture seen with
  more fingers raises it, and the compositor says the device again, so a
  gesture the touchpad has been seen doing is never greyed out. A
  touchpad whose count is not known says none, and nothing is greyed.
- Three rows of 68 px, each with a 64 × 44 finger diagram on its left
  (a touchpad's outline, white 8 px dots, a dashed green trail): three
  fingers sideways ("Trois doigts de côté", `[touchpad] swipe-desktops`),
  four fingers up or down ("Quatre doigts vers le haut ou le bas",
  `[touchpad] swipe-launcher`, with its blue "Nouveau" chip; down opens
  the overview since 8.5 A, its diagram still the fingers going up), and what is left to
  applications ("Ce qui reste aux applications", always "Toujours"), a
  note (`Kind::Note`): not a setting,
  never focused, never written. Under the card, the line on natural
  scrolling and reduced motion.
- **The diagrams** move in a 1.8 s loop (the mockup's `side3`, `up4` and
  pinch, its curve applied between keyframes as CSS does), drawn on a
  canvas, only while the group's card is in the page's view, the window
  has the focus (iced's `Focused`/`Unfocused`) and motion is not reduced;
  otherwise the dots stand at the trail's middle and nothing draws.
- **A touchpad that senses fewer fingers**: three, the four-finger row at
  45 %, inert, "Pas sur ce pavé tactile : il ne sent que trois doigts.";
  two or fewer, both rows so. The value stays written for another pad.
  A compositor that does not say the count, or a touchpad whose count
  is not known (`fingers=0`), leaves both rows as they are.
- The search finds the three rows by « geste », « swipe », « doigts »,
  « lanceur », « bureau », « pincer » and their keys. « geste » then
  lists Keyboard and shortcuts' "Bureau de gauche" and "Bureau de droite"
  (what three fingers sideways do), which have the word too: a shortcut
  found by a nearby word comes after the settings so found (#681).

## Clavier et raccourcis (6.8)

Built 2026-11-05 (issue #408), variant A of
[the mockup](https://claude.ai/artifact/K49KfhL6QjVzEfBo1kc5oB), from the
spec in the issue's last comment. The maintainer decided: the shortcuts
on a sub-page with their own search; while a shortcut is recorded the
Settings ask the compositor to suspend the desktop's own shortcuts
(keyboard-shortcuts-inhibit); "Rétablir" takes the line out of the file,
so that the default applies and follows future defaults; a family of
nine is one folded row that unfolds.

- `src/keyboard.rs` holds the rows and the 66 actions of `shortcuts.rs`
  (each a setting of its own: the search, the undo and the file's
  watching are 6.1's), `src/keys.rs` the chords as written, shown and
  recorded, `src/xkb.rs` XKB's registry (`evdev.xml`) and its French
  catalog, read on a thread; `src/app/keyboard_page.rs` lays out both
  pages.
- **The page**: DISPOSITIONS (each layout of `[keyboard] layouts`, its
  chip, its name, ↑, ↓, ✕; the system's when the file names none, the
  first change writing the list; "+ Ajouter une disposition" opens the
  registry's search, accents and case aside, `Enter` adding the first,
  `Esc` closing; "Changer de disposition", `grp:` of `[keyboard] options`,
  at 45 % with one layout), RÉPÉTITION DES TOUCHES (`repeat_delay` 100 to
  1000 ms by 50, `repeat_rate` 5 to 60 /s, and a field to try them),
  TOUCHES SPÉCIALES (Verr. Maj., `caps:`; Touche Compose, `compose:`,
  Verr. Maj. at 45 % while Compose takes it; Verr. Num. à l'ouverture,
  `[keyboard] numlock`), RACCOURCIS (one row, "N modifiés", that opens
  the sub-page). The options a menu does not own stay in the line, in
  their place.
- **The sub-page** ("Réglages › Clavier et raccourcis › Raccourcis",
  "‹ Clavier et raccourcis" back): its search (names in both languages,
  nearby words, the keys as shown and as XKB names them, the file's
  key), "64 raccourcis · N modifiés", "Tout rétablir"; FENÊTRES, BUREAUX,
  BARRE ET LANCEUR, CAPTURES, SESSION, TOUCHES MULTIMÉDIA, then FIXES.
  Each row: its keycaps, "+", and once changed a green dot, "Par défaut :
  …" and "↺ Rétablir". Desktops 1 to 9, send to and take to are one row
  each ("Super + 1 … 9", or "Propres à chaque bureau" once they differ),
  "Les 9" / "Replier"; a search shows the members.
- **Recording**: a click on a combination (or "+") records the next one
  pressed, the modifiers shown as they are held. The window holds the
  keyboard-shortcuts-inhibit protocol meanwhile (`src/activate.rs`, on
  the window's own connection, on a thread), so `Super+L` reaches it
  instead of locking. `Esc` cancels, `Backspace` removes the combination.
  Refused, in the row: a key that types without Super, Ctrl or Alt,
  `Ctrl+Alt+F1`…`F12`, one the action has, `Super+Space` while it
  switches the layouts. A combination another action holds opens the
  amber box under the row: "Super + L sert déjà à « Verrouiller la
  session ». Le remplacer le lui enlève.", "Remplacer" (both lines
  written, one toast, its "Annuler" taking both back) or "Annuler".
- Chords are written as the compositor reads them: Super, Ctrl, Alt,
  Shift, then the XKB name (`Super+Shift+E`, `Super+period`, `Print`);
  the top row's digits whatever the layout.

### Gestures and corners (as built, #893)

- **In the file**, beside the keys in the action's line:
  `overview = ["Super+W", "corner:top-left", "swipe:4:down"]`; tokens
  `corner:top-left|top-right|bottom-left|bottom-right` and
  `swipe:3|4:left|right|up|down` (`hocus_config::triggers`, shared by
  the compositor and the Settings). Defaults (`packaging/config.toml`):
  `desktop-left` `swipe:3:right`, `desktop-right` `swipe:3:left` (the
  strip follows the fingers: right brings the desktop on the left, as
  before), `launcher` `swipe:4:up`, `overview` `corner:top-left` and
  `swipe:4:down`, `all-desktops` `corner:top-right` and `swipe:3:down`
  (#944; three fingers up close every desktop while it shows, built in).
  A default gives way to a line the file writes: a corner or a swipe a
  written line names is that action's, whatever the order. The older
  `[touchpad] swipe-desktops` (three fingers down too), `swipe-launcher`
  and `[overview] hot-corner` are still read, no longer written: false,
  each takes its defaults away from an action whose line the file does
  not write; "Rétablir" then writes the line whole.
- **The sub-page**: after its keycaps, a row shows a chip a trigger,
  blue with its fingers drawn ("3 doigts ←") or amber with its screen
  ("Coin ◤"), each with its ✕. "+" opens a picker under the row, three
  tabs: Touches (recording, as above), Coin (the four corners), Geste
  (3 and 4 fingers × the four ways), Geste first. An item another action
  holds is greyed with its name, and picked asks first in the picker's
  amber box ("3 doigts ↑ sert déjà à « X ». Le donner à « Y » le lui
  enlève.", Remplacer writing both lines as one change, or Annuler);
  this action's own says "déjà ici"; the bar's own corner (the top-left
  one with the bar on the left; the top-right one is never the bar's,
  #944) says "la barre"; on a touchpad sensing three fingers the
  four-finger ones say "pas sur ce pavé". `Esc` closes the box, then the
  picker. The search finds them ("3 doigts", "coin", "haut"); the count
  line adds "N gestes et coins"; "Rétablir" and "Tout rétablir" bring
  them back with the keys.
- **Elsewhere**: Souris et pavé tactile's gestures group says what they
  do, a line a finger count and an axis ("3 doigts ← → : Bureau de
  droite, Bureau de gauche", "3 doigts ↓ : Tous les bureaux") and Bureaux
  et fenêtres' overview group what the corners do ("Coin ◤ : Vue
  d’ensemble", "Coin ◥ : Tous les bureaux"), each with "Changer dans les
  raccourcis ›", which opens the sub-page.
- **The compositor**: a swipe with a binding decides as before
  (`gestures.rs`); the desktops follow when the fingers go the strip's
  way, the launcher along its swipe's way (back the other way while
  open), the overview opens at once; any other action runs once as the
  fingers lift, past a third of the launcher's travel; a swipe no action
  takes is the application's. The corners (`hot_corner.rs`) keep #727's
  rules for each corner. Tests: `shortcuts::tests`, `tests/gestures.rs`,
  `tests/overview.rs`, `tests/all_desktops.rs`,
  `tests/settings_keyboard.rs`.

**The compositor's side.** `reload.rs` follows `[shortcuts]` and
`[keyboard]` too: the new shortcuts at once; new layouts or options make
a keymap compiled on the configuration's thread (XKB reads its files
there), which the loop takes in and the shell is told again (a keymap XKB
refuses is logged, the old one stays); the repeat is given to clients
again. `[keyboard] numlock = true` locks Num Lock in the keymap's state as
the session opens. The keyboard-shortcuts-inhibit global is served: an
inhibitor is granted at once, and while the surface holding the keyboard
has one, no shortcut runs (the virtual terminals' switch stays).

Choices made here (to confirm on the machine): layouts move with ↑ and
↓, not by dragging; the add popover opens in the card, under its row,
rather than floating; the Super+Space choice of the switch menu stays
choosable (refused when recording, not greyed in the menu); with no file
options the menus show "none", not the system's options; the keycaps'
2 px bottom is a shadow; a layout's line says its XKB code, not
"AZERTY"; Num Lock's LED on a physical keyboard follows on the first
key; the window's keyboard reaches combinations by the mouse only (not
`Tab`); on the CPU at scale 2 the sub-page takes a few seconds to draw
its 64 rows the first time.

## Apparence et langue (6.2)

Issue #402, variant A, as the issue's last comment specifies it;
decided 2026-11-05: dark and light themes in v1, the whole desktop
following; the 12/24 h and date formats here, once for the desktop; an
accent among six chosen hues and the wallpaper's. Section `appearance`
(`hocus settings appearance`), PERSONNALISATION's first row. Every change
applies at once to the whole desktop, the Settings window first: the
window is the preview.

| Group | Row | Control | Key |
|---|---|---|---|
| THÈME ET COULEUR | Thème | segmented "Sombre \| Clair \| Givre \| Matrix" | `[appearance] theme = "dark" \| "light" \| "frost" \| "matrix"` |
| | Couleur d'accent (its line starts with the colour's name) | six 24 px round swatches, the themed theme's own (Givre's ice blue, Matrix's phosphor green) first while it is chosen (or while it is the accent), the chosen one ringed (2 px of the window, 2 px in its colour; the accent's ring while it holds the keyboard) | `[appearance] accent = "green" \| "blue" \| "violet" \| "rose" \| "teal" \| "wallpaper" \| "ice" \| "phosphor"` |
| TEXTE | Taille du texte ("Le bureau et les applications") | slider, 80 % to 150 % by 10 | `[appearance] text-scale = 1.0` (0.8 to 1.5) |
| CURSEUR | Thème du curseur | menu: "Celui du système", then each Xcursor theme installed | `[appearance] cursor-theme` (`""`: the system's) |
| | Taille du curseur | a 72 × 72 preview of the arrow at that size, then segmented "24 \| 32 \| 48 \| 64" (a value off the four shows as a fifth segment) | `[appearance] cursor-size` |
| MOUVEMENT ET LISIBILITÉ | Accessibilité ("Les mouvements réduits, la transparence réduite, le contraste élevé et la loupe.") | link "Accessibilité ›" | the Accessibility page's |
| LANGUE ET FORMATS | Langue | menu "Celle du système (français)", "Français", "English" | `[locale] language = "system" \| "fr" \| "en"` |
| | Date | menu, each choice with today's date beside it: "En toutes lettres" (jeudi 5 novembre), "Abrégée" (jeu. 5 nov.), "En chiffres" (05/11/2026), "Année d'abord" (2026-11-05) | `[locale] date = "long" \| "short" \| "numeric" \| "iso"` |
| | Heure | segmented "14:05 \| 2:05 PM" | `[locale] time = "24h" \| "12h"` (none: the session's locale decides, 12 hours in the English of the countries that write it so) |
| | L'horloge de la barre | link "La barre ›" | (6.4's `[panel.clock]`) |
| EFFETS · LE FOND D’ÉCRAN | Neige qui tient ("Elle tombe, se pose sur les fenêtres et la barre, et glisse quand on secoue une fenêtre."), Aurore en musique, Pluie sur la vitre, Bassin de koïs, Lucioles du soir, La lumière du jour, Bureaux en profondeur (each with its line) | switch | `[effects] snow`, `aurora`, `rain-on-glass`, `koi`, `fireflies`, `daylight`, `depth` |
| | Quand (under Pluie sur la vitre, #814; inert while the rain is off, and without a place, its line then "Choisis un lieu dans Météo") | segmented "Toujours \| Seulement quand il pleut" | `[effects] rain-when = "always" \| "raining"` |
| EFFETS · LES FENÊTRES | Fermer en flammes ("La fenêtre qu’on ferme brûle de bas en haut, à la place de l’animation de fermeture."), Éclats de verre, Fenêtres en gelée, Guirlande sous la fenêtre active, Guirlande en haut de l’écran (#813) | switch | `[effects] flames`, `shatter`, `jelly`, `garland`, `garland-top` |
| EFFETS · LES MOMENTS | Tests au vert : feu d’artifice, Bonne nouvelle d’un agent : confettis | switch | `[effects] fireworks`, `confetti` |
| EFFETS · LES AGENTS | Les agents en créatures | switch | `[effects] creatures` |

- **The effects** (#434, #793, [effects.md](effects.md)): Settings ›
  Appearance › Effects is the page's last four groups, as the summary
  board "Les quatorze effets" groups them; all off by default, all
  built (the moments last, #810 and #811). An effect not built yet would
  show "Bientôt" beside its name, its row inert (drawn at 45 %, its
  switch taking no click).
- **The keyboard**: 6.1's; the segmented controls and the swatches move
  and choose with `←` and `→`; the link opens with `Enter`.
- **The search** finds the rows by the spec's nearby words and their keys
  (`theme`, `accent`, `text-scale`, `cursor-size`…).
- **The language** (`src/lang.rs`: the catalogue's words, decision 0006): the window and the
  shell switch at once; `[locale] language` wins over `LC_ALL`,
  `LC_MESSAGES` and `LANG` for the desktop's own words, and is given as
  `LANGUAGE` to programs started afterwards.
- **The formats**: the compositor gives the shell `locale LANGUAGE DATE
  TIME` as the file changes; the bar's clock (over 12 hours "AM"/"PM" in
  the seconds' place: "2:25 PM"), its date line, the calendar's times, the
  next meeting's card, Today, the reminders and the lock's clock follow.
- **Text size** (#928, mockup s32 "La taille du texte partout"), at
  once: the Settings window, and the shell's bar, its popovers (its
  tooltips, tray, reminders and peeking panda with it), the launcher and
  the notifications' bubbles are drawn that much larger, everything in
  them alike (iced's scale factor), the bar widening with its text: the
  room kept for it, its glass and halo, and the popovers' and bubbles'
  corners, shadows and slides follow. The shell asks its surfaces'
  sizes, margins and input regions at it in one place
  (`hocus-shell/src/layer.rs`); the compositor says the bar's at it
  (`State::bar_width`, `bar_edge`). Applications are told it as GNOME's
  `org.gnome.desktop.interface` `text-scaling-factor` on the settings
  portal (1.3 for 130 %), which the desktop serves beside
  `org.freedesktop.appearance`.
- **Every surface** (#942, decided 2026-11-23) follows it too, by the
  same mechanism: every one of the shell's (`hocus_link::follow_text_scale`,
  the `hocus-` namespaces), so also the lock and the curtain before it,
  the authentication dialog, the capture's toolbar, thumbnail and
  annotator, the sharing's chooser, the actions palette, the emoji
  picker, the projects' form, card and confirmation, and the agents'
  tags, toasts and cards. Those placed by what the compositor says of the
  screen (a window's corner, a caret, the work area, the screen's height)
  take it in their own pixels first (`layer::from_screen`), so that they
  land where it says; what they tell it of a place on them is multiplied
  back (`layer::told`: the sharing's thumbnails). The compositor draws
  their corners, shadows and motion at it (`State::zoom_of`), and its own
  words at it too: every desktop's labels (#944), the capture's size
  over its area and its countdown.
- **A surface too large for its screen** (#942, decided by the
  maintainer 2026-11-27): one that would not show whole on its screen at
  the text size is drawn just as large as fits, never under 100 %: the
  text stays as large as can be, nothing is cut. One shared rule
  (`layer::fitting`, `layer::Fit`): the surface says what it needs of its
  screen at 100 % (its size with its edges), and the screen's size comes
  with what opens it, or, for a surface as large as its screen, as it
  opens. So are the emoji picker (its height with 8 px edges), the actions
  palette (64 px under the top, nine rows, 16 px under), the
  authentication dialog (its height with 8 px edges, inside the screen)
  and the lock (twice the clock's 330 px above the middle, and 24 more;
  the form and the pandas across): on a 1440 × 900 screen at 150 %, the
  picker is drawn at 145 %, the lock at 127 %.
- **GTK applications** (#942): besides the portal, which Flatpak's read,
  the session writes GNOME's `text-scaling-factor` in its own dconf,
  through `gsettings` on a thread of its own (`appearance/gnome.rs`), as
  it starts and each time the file changes the text size, so that
  ordinary GTK applications follow; accepted: a GNOME session of the same
  account takes it too. Only the session on a virtual terminal writes it
  (`Config::gnome_settings`); nested and headless compositors never do,
  and tests give a fake `gsettings` of their own.
- **Choices made here (to confirm on the machine)**: the cursor's preview
  is a drawn arrow, not the theme's image; a
  menu near the page's bottom opens over its button; the compositor's
  own rim around the focused window keeps the pandas' green.

### The themes and the accent

Issue #402, decided 2026-11-05: dark and light themes in v1, the whole
desktop following; an accent among six (bar.md §13 gives every value).

- **The keys**: `[appearance] theme = "dark" | "light" | "frost" |
  "matrix"` and `accent = "green" | "blue" | "violet" | "rose" | "teal" |
  "wallpaper" | "ice" | "phosphor"`; a word not understood refuses the
  file, as any key's.
- **Live**: `[appearance]` is followed as the file changes, through the
  compositor's one watcher (`reload.rs`, `appearance/mod.rs`): the theme
  and the accent go to the shell (`theme SCHEME ACCENT` on the line),
  which draws every surface again in them (the bar, its popovers, the
  launcher, the notifications, the lock screen, the authentication
  dialog, the capture's and the sharing's panels); reduced motion and
  reduced transparency to the bars and to what the compositor moves; high
  contrast (#423) with the theme (`theme SCHEME ACCENT WALLPAPER
  contrast`: its own tables of tokens, bar.md §13 "High contrast", no
  glass) and to the focused window's rim; the cursor's theme and size to
  the cursor (its theme's thread started again) and to the programs
  started afterwards.
- **The Settings window** reads the same keys with the rest of the file
  and draws in them as soon as the file changes: it is its own preview.
  Its toast stays dark in both themes. `high-contrast` too: the window
  draws the high-contrast tokens of its theme.
- **Applications** are told through the desktop's portal backend, which
  now serves `org.freedesktop.impl.portal.Settings` (version 2) beside
  the screen cast, on the same name (`hocuspanda.portal`;
  `hocuspanda-portals.conf` sends Settings to it, then to GTK's for the
  other namespaces): `org.freedesktop.appearance` `color-scheme` (1 dark,
  2 light), `accent-color` (the base, red, green, blue from 0 to 1) and
  `contrast` (1 with high contrast), each signalled with
  `SettingChanged` when it changes. GTK 4, libadwaita, Qt 6.5 and browsers
  read it; an application already open follows if it listens.
- **How the programs draw it**: their colours are `Ink`s (the shell's
  `theme.rs`, the Settings' `theme.rs`), constants that give their colour
  in the theme of the moment: a token, the accent, or a colour drawn for
  the dark theme that light reads by rule (bar.md §13). At rest nothing
  draws: a theme change is one message, each surface drawn once.
- **Choices made here**: the wallpaper's accent is the primary screen's
  wallpaper's (6.3, below; Nuit's `#7A96E0` by default); the windows' rims and grips, drawn over the wallpaper, keep
  their colours; the screen around a capture stays dimmed dark.
- **Givre and Matrix** (#740, #431, bar.md §13): themes of the shell's
  own; the window keeps the dark look, only its accent changes. A themed
  theme is **a layer over one's own look** (#998, decided 2026-12-04;
  mockup `s998`): it is never written into one's own keys, so trying
  themes loses nothing.
  - **The keys it lays**, a fixed list in `hocus-config` (Dark and Light
    lay none):

    | Key | Givre | Matrix |
    |---|---|---|
    | `[appearance] accent` | `"ice"` | `"phosphor"` |
    | `[windows] animation` | `"frost"` | `"rain"` |
    | `[wallpaper] picture` and every `[outputs.NAME] wallpaper` | `"aurora"` | `"rain"` |
    | `[effects] flames`, `shatter` (they close a window in the theme's place) | `false` | `false` |
    | `[effects] rain-on-glass`, `koi`, `aurora` (drawn opaque in the wallpaper's place) | `false` | `false` |

  - **What a key reads** under a themed theme: the theme's adjustment if
    `[themes.<theme>]` has one, else the theme's value above; every other
    key, one's own, as under Dark and Light. One function of
    `hocus-config` resolves it, and the compositor (closing effect,
    wallpaper, effects), the shell (accent) and the Settings read
    through it; nothing reads these keys directly.
  - **Choosing a theme writes `[appearance] theme`, nothing else**: no
    toast, the segment being its own undo. Leaving it shows one's own
    keys as they were; coming back shows its adjustments again.
  - **A change under a themed theme**, of a key it lays, is written in
    its section, with the same key names, by every writer (the
    Settings, `hocus`, the agents' `set_setting`; one function of
    `hocus-config` says where):

    ```toml
    [themes.matrix]
    effects.flames = true
    outputs."HDMI-A-1".wallpaper = "night"
    ```

    A value set back to the theme's removes its line, the last one its
    section. Any other key is one's own, shared by every theme.
  - **Not laid**, because they add to the look and hide nothing of it:
    snow, fireflies, daylight, desktops in depth, the garlands, jelly,
    the moments, the creatures; the plain colour, the fit, the lock's own
    picture, `[wallpaper] animate` and `on-battery` (the theme's
    background then drawn still). Reduced motion and high contrast win as
    they do. A picture of one's own is never replaced; one named in one's
    own keys or in a theme's section is in use for the gallery.
  - **The mark**: under Givre or Matrix, each row of a key it lays (the
    accent and the five effects on this page, "Ouvrir et fermer" on
    Desktops and windows, each screen's picture on the Wallpaper page)
    carries a `--dim` chip "pour Matrix"; adjusted, "ajusté pour
    Matrix", in the accent.
  - **The Theme row's line**, under its segments, while the theme has
    adjustments: "Ajusté pour Matrix : le fond de l’écran externe, Fermer
    en flammes. Rétablir Matrix", each name a link to its row; absent
    otherwise. "Rétablir Matrix" removes `[themes.matrix]`, with a toast
    ("Matrix rétabli : ses ajustements sont effacés.") and its "Annuler"
    (`Ctrl+Z`). The chips and the line are read from the file as it is:
    a section written by hand shows. The search finds the Theme row by
    "thème", "ajusté", "rétablir" while it has its line.
  - **From the earlier model**: once, at the session's start, an
    existing `$XDG_STATE_HOME/hocuspanda/theme-before` is taken over:
    under Givre or Matrix, each key it remembers is written back as
    one's own from it, and a key no longer holding the theme's value
    goes into the theme's section; then the file is removed (removed
    only under Dark or Light). `theme_proposes` and its toast go.

## Accessibilité (#422, #423, #424)

One page for whoever needs to see larger, see clearer or work without a
mouse (`hocus-settings accessibility`), in PERSONNALISATION after La
barre. Its rows were Appearance's (the motion and legibility switches)
and the magnifier's; the keys stay where they were in the file, and
Appearance keeps a link here.

| Group | Row | Control | Key |
|---|---|---|---|
| LOUPE | Loupe | switch | `[magnifier] enabled` ([accessibility.md](accessibility.md)) |
| | Zoom | menu "×1,5" to "×16", the keys' steps | `[magnifier] zoom` (1 to 16) |
| | La vue suit le pointeur | menu "Au bord", "Au centre", "Proportionnellement" | `[magnifier] follow-pointer` |
| | Suivre le clavier, Lissage | switches | `[magnifier] follow-keyboard`, `smooth` |
| VUE | Contraste élevé ("Le thème choisi renforcé : texte à 7:1, bords pleins, sans verre ; la couleur d'accent reste. Les applications le savent.") | switch | `[appearance] high-contrast` |
| | Transparence réduite; under high contrast, on and inert, "Comprise dans le contraste élevé." | switch | `[appearance] reduce-transparency` (the file keeps its own value) |
| | Mouvements réduits | switch | `[appearance] reduced-motion` |
| | Taille du texte et du curseur | link "Apparence et langue ›" | — |
| LECTEUR D'ÉCRAN | Lecteur d'écran ("Orca démarre avec la session. Super+Alt+S le lance ou l'arrête, même sur l'écran de verrouillage.") | switch | `[accessibility] screen-reader` ([screen-reader.md](screen-reader.md)) |
| CLAVIER | Aller dans la barre ("Super+B, puis Tab et les flèches ; Entrée ouvre, Échap revient.") | link "Clavier et raccourcis ›" | `[shortcuts] focus-bar` there |

- The page is generic (rows from `crates/hocus-settings/src/
  accessibility.rs`): a group is a `RowGroup`, its rows `Setting`s; a
  group added later (the screen reader's, #421) is a list of rows of its
  own, nothing else to change.
- The links from elsewhere to these rows (the bar page's transparency,
  the wobble's reduced motion in Bureaux et fenêtres) open this page with
  the row lit.
- The search finds them by their words: loupe, zoom, magnifier,
  contraste, contrast, transparence, mouvement, clavier, super+b.
- **Measured headless** (`crates/hocus-compositor/tests/
  settings_appearance.rs`, `the_accessibility_page_holds_the_view_and_
  high_contrast_holds_transparency_on`): the rows in order; high contrast
  written at once, the bar drawing it; reduced transparency then on and
  inert, the file without it. The model's groups and keys:
  `accessibility::tests`.

## Caméra (#619)

What the desktop does while an application uses the camera
(`hocus-settings camera`), in APPAREILS after Son. Its first rows are the
screen light's ([camera.md](camera.md)), then the Hocuspanda camera's
effects, as its window in the bar sets them (lot 2; the later lots' will
join them).

| Group | Row | Control | Key |
|---|---|---|---|
| LUMIÈRE D'ÉCRAN | Lumière d'écran ("Pendant un appel, le bord de l'écran de l'appel s'allume et éclaire ton visage. Jamais dans les captures, les partages ni les enregistrements.") | switch | `[camera] screen-light` (on) |
| | Chaleur ("La couleur de la lumière.") | segmented "Froide", "Neutre", "Chaude" | `[camera] screen-light-warmth` (`"neutral"`) |
| | Intensité ("Jusqu'où elle entre, et sa clarté. Auto suit la lumière sur ton visage pendant que la caméra Hocuspanda est lue.") | segmented "Auto", "Douce", "Moyenne", "Forte" | `[camera] screen-light-strength` (`"auto"`) |
| CAMÉRA HOCUSPANDA | Lumière ("Exposition, blancs et chaleur d'après l'image, et un léger débruitage.") | switch | `[camera] lighting` (on) |
| | Bandeau ("Ton nom en bas de l'image.") | switch | `[camera] banner` (off) |
| | Nom du bandeau ("Vide : le nom de ton compte.") | text | `[camera] banner-name` (`""`) |
| | Projet dans le bandeau ("Sous ton nom, le projet du bureau où tu es.") | switch | `[camera] banner-project` (on) |
| MICRO HOCUSPANDA | Voix ("Un micro « Hocuspanda » que toutes les applis voient : choisis-le dans l'appel. Le vrai micro n'est lu que pendant qu'une appli le lit.") | menu "Telle quelle", "Sans bruit", "Studio", "Panda", "Robot", "Grave" | `[voice] effect` (`"quiet"`; lot 5, [voice.md](voice.md)) |

- The page is generic (rows from `crates/hocus-settings/src/camera.rs`);
  off, the warmth and the strength are inert; the banner off, its name
  and project are. The compositor follows them live. The words are the mockup's ("Lumière d'écran", "Chaleur",
  "Intensité" and their choices); its icon a video camera.
- **Measured headless** (`crates/hocus-compositor/tests/
  settings_appearance.rs`, `the_camera_page_writes_the_screen_light_s_keys`):
  the rows in order and their defaults; Lumière off, the banner on (its
  project's row no longer inert) and its project off written; "Chaude"
  and "Forte" written; the switch off written, the two others inert, and
  a call's light on the screen gone. The model's keys: `camera::tests`.

## Météo (#814)

The weather in the bar (`hocus-settings weather`), in PERSONNALISATION
after La barre; approved with the bar's weather (issue #814, bar.md
"Weather").

| Group | Row | Control | Key |
|---|---|---|---|
| LA MÉTÉO | Montrer la météo ("Dans « Aujourd’hui » de la barre, et sous l’horloge en forme mini") | switch | `[weather] enabled` (on: shown once a place is set) |
| | Lieu ("Une ville, un village") | a field that finds a town by its name, what it found listed under it (name over region and country), a click (or `Enter`, the first) choosing one | `[weather] place`, `latitude`, `longitude`, written together (`""`, `0.0`) |
| | Unités | segmented "°C · mm \| °F · in" | `[weather] units = "metric" \| "imperial"` |

Under the rows, the plain note: "D’où vient la météo. Hocuspanda demande
la prévision à Open-Meteo toutes les 30 minutes, avec les coordonnées de
la ville choisie, rien d’autre. Pas de compte. Sans réseau, la barre
garde la dernière prévision et dit son heure."

- **The field** (`app/weather_page.rs`) asks Open-Meteo's geocoding 300
  ms after the last key, on a blocking task, the typed name alone leaving
  the machine (`HOCUS_WEATHER_PLACES=FILE` reads a saved answer instead,
  for tests); a place chosen is one change, with its toast and its undo.
- **Measured headless** (`tests/settings_weather.rs`): "sa" typed lists
  the three Saint-Étienne and the first chosen writes its name and where
  it is, the file's other lines kept; the rain's "Quand" inert without a
  place, then "Seulement quand il pleut" written. Unit tests for the keys
  a place writes and the rows' defaults.

## Agenda et tâches (#926)

Approved 2026-11-23 (mockup s31-agenda). The calendars and the tasks'
board the bar shows, chosen at any time (`hocus-settings agenda`): Day.1's
step 3 (bar.md, "Day.1"), as a page. Today's and To do's switches stay
on La barre, whose "Agenda et tâches ›" leads here.

- **AGENDAS** ("★ : compte pour la prochaine réunion, les rappels et
  Super+J" on its right): one card per Google account `[day]` names,
  its head row a 32 px "G" tile (`#8FB3FF` on 16 %), the address (13.5
  px, 700) over its state (12 px): a green dot and "Google Agenda · à
  jour" (then "il y a N min", from the page's own read), or an orange dot
  and what is wrong in `#F7B98A` with what fixes it: "L'accès a expiré :
  reconnecte le compte dans les comptes en ligne." (Online Accounts'
  `AttentionNeeded`, with "Ouvrir les comptes en ligne"), its calendar
  off, no longer in Online Accounts, "Les agendas de ce compte ne se
  lisent pas. Réessaie." (with "Réessayer"). "Retirer" (quiet) on its
  right. Then its calendars, 36 px lines 14 px in: the 16 px box, the
  16 px swatch, the star (filled `#F5C46E`, else outlined; at half
  strength on a calendar unticked), the name (13 px; `text.dim`
  unticked), "lecture seule". The swatch unfolds the eight colours under
  its line (20 px, 6 apart, 52 px in, the chosen one ringed); a click
  chooses and folds. An account not read (expired) shows its calendars
  as the file names them, still to be changed.
- **The accounts to add**: Online Accounts' Google accounts with their
  calendar on that `[day]` does not name, a card each, "Dans les
  comptes en ligne, pas encore dans la barre" and "Brancher" (green when
  no account is in the bar): its calendars read, then written as Day.1
  writes them at first (ticked as the account marks them, every star
  lit). Under the cards: "Un autre compte Google s'ajoute dans les
  comptes en ligne de GNOME ; il apparaît ici tout seul." and "Ouvrir
  les comptes en ligne" (`gnome-control-center online-accounts`, inert
  without it). No account at all: a card "Google Agenda" saying "Ajoute
  un compte Google dans les comptes en ligne" (or "Comptes en ligne de
  GNOME absents") with that button.
- **TÂCHES**: the board's card, its head a "P" tile (`#6CC287`), the
  board's name over "Planka · host · N cartes à faire" (or the refusal,
  step 2's words), "Changer de tableau…" and "Retirer"; then "Colonne des
  tâches" ("Ce que la barre liste dans « À faire »"), "Colonne en
  cours" ("Où va une tâche qu'un agent prend", #1016), "Colonne des
  terminées" ("Où va une tâche cochée"), "Ajout dans" ("Où va une tâche
  ajoutée avec +"), each a menu of the board's columns, unfolded under
  its row (28 px items, the chosen one checked); "Ajout dans" follows
  the tasks' column until chosen apart. "Colonne en cours" starts at
  "Aucune", its menu's first item (`doing` left out of `[[day.tasks]]`):
  then a task an agent takes stays where it is. "Changer de tableau…" unfolds,
  under the rows, "Adresse du tableau" and "Jeton d'accès", step 2's
  help line, "Annuler" and "Se connecter" (green, inert until both hold
  something), with step 2's errors; a server's address alone lists its
  boards to choose. Without a board: "Sur cet ordinateur" ("N tâches,
  tant qu'aucun tableau n'en fournit") and "Brancher un tableau
  Planka…", which unfolds the same fields.
- **Written**: each change at once, by the file's worker, as Day.1
  writes it (`hocus_day::edit`: the account's whole `[[day.calendars]]`,
  the first `[[day.tasks]]`; the file's other lines kept), toasted with
  "Annuler" (and `Ctrl+Z`): what the worker found is put back as it was,
  in its place. "Retirer" takes the entry out (the account stays in
  Online Accounts). A board's token is kept by `hocus_day::secrets` under
  the board's account before the file names it, never in the file. The
  compositor sees `[day]` change and tells the shell, which starts its
  accounts again from the file (`DayAsk::Reconfigure`; the same `[day]`
  starts nothing); an account no longer named has its cache forgotten.
- **Off the window's thread**: Online Accounts is followed on the session
  bus the compositor gives the programs it starts
  (`DBUS_SESSION_BUS_ADDRESS`), from the page's first showing; the
  calendars (`hocus_day::goa::calendars`), the board
  (`planka::find_board` with the kept token), a pasted token's check and
  the local list's count run on blocking tasks.
- **The search** finds the page by "agenda", "calendrier", "couleur",
  "Planka" (three rows outside the file: the calendars, a calendar's
  colour, the tasks' board).
- **The home's cards** (the same ticket): Écrans and Apparence say their
  real state (above, "Choices made here").
- **Not built**: the page's own keyboard stops (`Tab` reaches iced's
  fields only); the menus unfold under their rows, as in Day.1's step 3,
  not floating over the page as the mockup draws them.
- **Measured headless** (`tests/settings_agenda.rs`), the real window,
  Online Accounts on a private bus, a Calendar API and a Planka server on
  127.0.0.1: a calendar unticked, its star put out and recoloured
  rewrites its account's entry, the file's other lines kept; an account
  connected, removed, and back with "Annuler"; the board's columns,
  adding following the tasks' until chosen apart, then taken out. Unit
  tests: the entries written, taken out and put back (`hocus_day::edit`),
  the shared choices (`hocus_day::choice`).

## Fond d'écran (6.3)

Built 2026-11-05 (issue #403), variant A of the mockup, the gallery, from
the spec in the issue's last comment. The maintainer decided: Nuit (the
desktop's background so far) plus Brume, Aube and Forêt, the same recipe
in other colours; a picture chosen in the file chooser is copied into
`~/.local/share/hocuspanda/wallpapers`; a background per screen or for
all; the lock screen shows the desktop's wallpaper darkened by default,
as before; the plain colour is six swatches; pictures are decoded on a
thread, never on the compositor's loop. Section `wallpaper` (`hocus
settings wallpaper`), PERSONNALISATION's second row. `src/wallpaper.rs`
(the keys, the page's settings for the search, its thread),
`src/portal.rs` (the file chooser), `src/app/wallpaper_page.rs` (the
page).

| Group | What | Key |
|---|---|---|
| APERÇU | segmented "Tous les écrans \| Chaque écran"; the screens side by side, bottoms aligned, each with its background and the bar's strip on the primary, "Écran du portable · Nuit" under it; with "Chaque écran" a click chooses the screen the gallery applies to (green ring) | `[wallpaper] per-screen = false` |
| FONDS | "Pour tous les écrans" / "Pour l’écran du portable"; tiles: Nuit, Brume, Aube, Forêt ("Nouveau"), Pluie, Étoiles and Aurore ("animé", #433, #740), Couleur unie, one's own pictures (✕ removes), "Choisir une image…" | `[wallpaper] picture = "night" \| "mist" \| "dawn" \| "forest" \| "rain" \| "stars" \| "aurora" \| "plain" \| PATH`, or `[outputs.NAME] wallpaper` with per-screen |
| | Remplissage (a picture of one's own): "Couvrir l’écran", "L’image entière", "Centrer, sans agrandir" | `[wallpaper] fit = "cover" \| "contain" \| "center"` |
| | Couleur unie (the plain background, or around a picture not covering): six 24 px swatches, Nuit, Ardoise (default), Bleu profond, Sapin, Terre, Graphite | `[wallpaper] color = "#1b2233"` |
| ANIMATION (#433) | Animer le fond, "La pluie à 15 images par seconde, les étoiles à 20, l’aurore à 10.": switch; Sur batterie: menu "Ralentie (moitié)" (default), "Arrêtée", "Comme sur secteur"; then the line of when it stops by itself (a fullscreen window, the background more than 90 % covered, the screen locked or off, the power saver, reduced motion, 2 min without input; still under the bar) | `[wallpaper] animate = true`, `on-battery = "half" \| "still" \| "full"` |
| ÉCRAN DE VERROUILLAGE | the lock's drawing (its source, the veil, the clock), a radio list: "Le fond du bureau, assombri" (default), "… flouté", "Une autre image"; then "Image du verrouillage", a list of the same backgrounds and "Choisir une image…" | `[wallpaper] lock = "dimmed" \| "blurred" \| "picture"`, `lock-picture` |

- **Writing**: a tile, the scope and the lock's picture are keys the page
  writes itself (one toast, "Annuler", `Ctrl+Z`: "Fond d’écran : Brume",
  "Fond de l’écran externe 34 pouces : Forêt", "Annulé : le fond revient
  à Nuit."); the fit, the colour and the lock are the window's rows.
  "Chaque écran" the first time writes each plugged screen's `wallpaper`
  from `picture`; "Tous les écrans" keeps them in the file for later.
- **Choisir une image…**: `org.freedesktop.portal.FileChooser.OpenFile`
  on the session bus (`DBUS_SESSION_BUS_ADDRESS`), from the page's
  thread: titled "Choisir une image pour le fond" (or "… pour le
  verrouillage"), modal, a filter "Images (JPEG, PNG, WebP)" on their
  three types, the pictures' folder (`XDG_PICTURES_DIR`, else
  `~/Pictures`) as `current_folder`. Chosen, the file is checked (its
  size read from its header), copied into
  `$XDG_DATA_HOME/hocuspanda/wallpapers` under its name ("NAME (2).jpg"
  when another file has it; the same file chosen again is not copied
  twice), and its copy written with `~/`; the green line says "Copié dans
  ~/.local/share/hocuspanda/wallpapers/Montagne.jpg". Not a picture:
  "Montagne.jpg ne s’ouvre pas comme une image.", nothing written.
  Cancelled: nothing. No portal: a toast says so.
- **One's own pictures** are the folder's JPEG, PNG and WebP files, in the
  order added. ✕ (or `Delete` on its tile) is refused while it is in use
  ("Montagne.jpg sert encore : choisis d’abord un autre fond."); else the
  copy is deleted, with "Annuler" (its bytes are kept until the window
  closes).
- **A hand-edited value**: a path that does not read draws Nuit (the
  compositor's journal says why) and the page says, in `#F7B98A` above
  the gallery, "Dans le fichier : « ~/Images/Ancienne photo.jpg »,
  introuvable ; Nuit s’affiche. Choisis un fond pour remplacer cette
  ligne."; no tile is chosen. A path outside the folder is used where it
  is. An unknown word, or a colour not `#RRGGBB`, refuses the file in the
  compositor and is "non compris" on the page, as 6.1's.
- **The keyboard**: the scope (`←`/`→`), each screen with "Chaque écran"
  (`Space`), the gallery as one stop (arrows move the ring, row by row;
  `Space`/`Enter` choose; `Delete` removes one's own), the fit's menu, the
  swatches (`←`/`→`), the lock's choices (arrows), the lock's picture
  (`Space` opens its list).
- **The search** finds "Fond du bureau", "Fonds fournis", "Fonds animés"
  ("animé", "pluie", "étoiles"), "Choisir une image", "Un fond par
  écran", "Remplissage", "Couleur unie", "Animer le fond", "Sur batterie"
  ("batterie"), "Écran de verrouillage" and "Image du verrouillage" by the
  spec's nearby words and their keys.
- **The accent "wallpaper"** is the primary screen's wallpaper's: Nuit's
  `#7A96E0`, Brume's, Aube's and Forêt's main glow's hue, the plain
  colour's, a picture's strongest hue, each lifted to the accents'
  lightness until its text reads at 4.5:1 (`AccentColours::lifted`). The
  compositor finds it as the primary's background is drawn and tells the
  shell (`theme SCHEME ACCENT WALLPAPER`, the three colours) and the
  portal; the window finds it from the file or its own thumbnail.

**How it is drawn.** `hocus_link::backdrop` takes a palette
(`Backdrop::Night`, `Mist`, `Dawn`, `Forest`: the same stops' places and
glows, other colours) and `hocus_link::wallpaper::render` draws any
background for a size: a built-in or the plain colour at a quarter of the
pixels, drawn stretched; a picture (the `image` crate's JPEG, PNG and
WebP, EXIF orientation applied) scaled and cropped to the screen's pixels
for its fit, on the colour for "contain" and "center". The compositor
(`src/wallpaper.rs`) asks it of a thread of its own for each screen whose
background, size or scale changed, as the screen is drawn next, and only
swaps the screen's buffer when it comes back: the previous stays
meanwhile (a screen's first frame draws a built-in at once, as before).
The shell draws the lock's on a thread of its own from `wallpaper` on the
line (each screen's picture, the lock's, the fit and the colour), the
window its thumbnails on the page's thread. At rest nothing is drawn.

**The wallpapers that move (#433).** Rain (cells of 14 × 22 logical px,
each column's head `#CCFFCC` moving one cell per frame, its tail
`#00F060` fading out in 6 steps, a glyph changing now and then, over
`#02040A` to `#050B1C`) and Stars (three planes, about 900 stars drifting
towards the viewer, the nearest some 6 px a second, twinkling, over a
night-blue haze) and Aurore (#740, Givre's: three veils, cyan, the
brightest ice blue and violet, drifting slowly sideways over a night sky
with a few stars, each fading softly below its wandering line and rising
above it in folds of uneven width and height, from one octave of smooth
noise rather than a regular pattern; 10 frames a second), in every theme;
the rain's colours are tokens a theme sets
(`hocus_link::moving::rain_colours`, phosphor green in every theme for
now). The compositor draws them with GLES shaders straight into the
screen's frame (`src/matrix.rs`, `src/moving.rs`), from their time alone;
rain 15 frames a second, stars 20, aurora 10, half (and so half the
pace) on battery, woken by one timer on the loop that sets itself again
at the running ones' fastest pace and goes when none runs, never a frame
queued per tick. The day's record (#655) is told when one starts moving
and when it stops (`WallpaperMoving`, `WallpaperStill`, with its word). Each screen decides alone: a moving wallpaper stops,
its last frame staying and going on from there, under a fullscreen
window, covered at 90 % or more by the windows shown, locked, off, under
the idle curtain, 2 minutes after the last input (until the next), in
power-profiles-daemon's power saver, with reduced motion, `animate =
false`, and on battery with `on-battery = "still"`. The glass (the
bar's, the popovers', the launcher's) blurs a still copy of the
wallpaper drawn by a second element of it, never the wallpaper's frames:
the copy is taken as the wallpaper starts, again when a surface with glass
appears (the bar, a popover, the launcher, the emoji picker) and every
2 minutes while it moves, one blur of each pane each time, so that the
glass never drifts far from what moves beside it. That still
copy only ever shows through the glass: beside a bar, in its gaps and
outside its rounded corners, and with no bar, the screen shows the moving
wallpaper (`tests/moving_wallpaper.rs`,
`the_still_copy_only_feeds_the_glass`, pixel for pixel against a screen
without a bar). Between its frames, the wallpaper is drawn again in each
place that changed over it, never over the bounds of those places: what
lies between them (the bar, its glass) is not drawn again, and would be
covered until the next frame, the bar flickering or gone a moment
(`the_bar_shows_whole_between_the_wallpapers_frames`; with the real shell
on wgpu, `tests/themed_bar.rs`: Givre's and Matrix's bars across the
wallpaper's frames, a window over them, desktop switches and a theme
switch). Without
GLES (pixman), and in the lock (the shell's), the Settings' tiles and the
preview, the still picture (`hocus_link::moving::still`, the same recipe
at a fixed moment) is drawn once on a thread, at the screen's pixels, as a
picture of one's own. The glyphs are the desktop's own drawings (46
half-width katakana, the digits and 8 signs on 5 × 7 dots, drawn
mirrored), one 64 × 64 atlas of 16 KB whatever the scale.

**A wallpaper that changes by itself (#894).** Approved 2026-11-20
(mockup section `t894`). Two more tiles in FONDS, after Couleur unie:

| Group | What | Key |
|---|---|---|
| FONDS | "Un dossier" (two of its pictures, one behind the other; chosen without a folder, the file chooser asks one first), "Jour et nuit" (the day's picture beside the night's), each "Nouveau" | `[wallpaper] picture = "folder" \| "day-night"`, or `[outputs.NAME] wallpaper` with per-screen |
| LE DOSSIER | the folder (`~/Images/Fonds`), "42 images", "Changer de dossier…" (the portal's file chooser, a folder: "Choisir un dossier d’images"); Changer d’image: "Toutes les 15 minutes", "Toutes les heures" (default), "Chaque jour", "À chaque ouverture de session"; Ordre: "Au hasard" (default) \| "Par nom"; Image suivante, "Aussi dans les actions (Super+P).", "Suivante" | `[wallpaper] folder`, `every = "15m" \| "1h" \| "1d" \| "session"`, `order = "shuffle" \| "name"`; a screen's own `wallpaper-folder` |
| JOUR ET NUIT | "Le jour · plage.jpg" and "La nuit · Nuit", each opening a list of the gallery's pictures and "Choisir une image…"; Bascule: "Lever 07:58 · coucher 17:12 à Saint-Étienne", "Avec le soleil"; without a place in Météo, "À heures fixes" and two rows, Le jour commence à, La nuit commence à (every half hour) | `[wallpaper] day = "dawn"`, `night = "night"`, `day-starts = "07:00"`, `night-starts = "20:00"`; a screen's own `wallpaper-day`, `wallpaper-night` |

- **The compositor** (`src/wallpaper/changing.rs`) lists a folder (JPEG,
  PNG and WebP by their names, its subfolders' too, hidden ones left out)
  on a thread of its own, which adds its folders to an inotify watch
  another thread reads: a picture added joins the round (by name in its
  place, shuffled among those still to come), one removed leaves it (the
  next shows if it was shown), listed again 400 ms after the last change.
  The round (`src/wallpaper/round.rs`: each picture once a round, a new
  round shuffled again, never the same picture twice in a row) and when
  it last changed are kept in `$XDG_STATE_HOME/hocuspanda/wallpaper.json`
  (written off the loop): the next session goes on where it was, at once
  if the interval passed meanwhile, "session" one picture on each time.
  One timer on the loop wakes it at the next change. Screens with the same
  folder show the same picture.
- **Day and night** (`src/wallpaper/day_night.rs`) switch at sunrise and
  sunset at `[weather]`'s place, computed by `hocus_link::sun` (NOAA's
  equations, refraction counted, no network; a polar day or night keeps
  one all day), else at `day-starts` and `night-starts`, on the wall
  clock, looked at again every 10 minutes at least.
- **Drawn**: the picture of the moment is drawn as any picture, on the
  wallpaper's thread; a folder's next one is drawn ahead and kept aside
  until it shows. A change fades the screen's previous background out
  under the new one, 2 s for a folder, 30 s for day and night; at once
  with reduced motion or on the CPU. The lock (the shell's) and the
  Settings are told the picture of the moment (`wallpaper`, and
  `wallpaper-now` on the Settings' line), so the lock shows it, dimmed
  or blurred as chosen; a `lock-picture` of `"folder"` or
  `"day-night"` shows every screen's wallpaper of the moment.
- **Image suivante**: the actions palette's "Image suivante" (Écrans,
  inert "le fond n’est pas un dossier" otherwise) and the Settings'
  button (`wallpaper-next [SCREEN]` on their line) show the folder's next
  picture now, the interval counted again from it.
- **Tested**: `tests/wallpaper_changes.rs` (a folder by name on a short
  interval, `Config::wallpaper_every`: its order, a picture added, one
  removed, the round kept; on GLES the fade halfway on the held clock),
  `tests/settings_wallpaper.rs` (a folder chosen in the test's portal,
  its keys written, its pictures counted and drawn, "Par nom"); unit
  tests of the round, the first change of a session, day and night, the
  sun at Paris's solstices and Tromsø's, the configuration's keys.
- **Choices made here** (to confirm on the machine): the tiles come after
  Couleur unie; without a place the two hours are two rows under
  Bascule rather than inside it; the day's picture is Aube by default;
  an empty folder, or none chosen, draws Nuit.

**The compositor follows the file**: `[wallpaper]` and `[outputs.NAME]
wallpaper` through `reload.rs`; a screen's `wallpaper` is not part of its
layout (a change redraws its background, never sets its mode). `~/` in a
path is the session's home.

Choices made here (to confirm on the machine): the file chooser gets no
parent window (the Settings have no xdg-foreign handle yet), so it is not
attached to the window; the lock's picture's list opens in the card under
its row rather than floating; the screens' and tiles' rounded corners are
their rims' (iced does not clip pictures to them); a tile is not lit under
the pointer; a picture removed is put back by "Annuler" but not by
`Ctrl+Shift+Z`; the preview's dashed outline of a screen unplugged is
solid (as 6.9's).

## La barre (6.4)

Issue #404, variant A (the rows, a live preview of the bar beside them),
as the issue's spec and its "Decided (2026-11-05)" specify it: the 12/24
h format is not here (it is 6.2's `[locale] time`, the preview follows
it); one form row per screen; the order of Today, To do and the agents is
a setting with ↑ and ↓; the windows' switch is here; every `[panel]` key
is followed live (bar.md "6.4, the bar followed live"). Section `bar`
(`hocus settings bar`), PERSONNALISATION's third row.

| Group | Row | Control | Key |
|---|---|---|---|
| EMPLACEMENT | Côté de l'écran ("Nouveau": 10.5/700, `#8FB3FF` on its 16 %, radius 5) | segmented "Droite \| Gauche" | `[panel] side` |
| | Sur quels écrans (its line: one screen plugged, the primary's name, or a bar per screen; link "L'écran principal se choisit dans Écrans ›") | menu "L'écran principal \| Tous les écrans" | `[panel] screens` |
| FORME ("Pleine 196 px · mini 56 px") | one row per screen known (plugged, unplugged with a form remembered, or with `panel-form` in the file), named as Écrans names it; its line says what applies now | segmented "Auto \| Pleine \| Mini" | `[outputs.NAME] panel-form` |
| | Changer de forme à la main (the shortcut as bound now; link to Clavier et raccourcis' row) | the shortcut | `[shortcuts] toggle-bar` (read only) |
| CE QU'ELLE MONTRE, DE HAUT EN BAS ("Un groupe vide ne prend pas de place") | L'horloge et la date, Micro, caméra ou écran en cours, Bureaux, connexions, niveaux, boutons du bas | "Toujours" | |
| | La prochaine réunion | switch | `[panel] meeting` |
| | Aujourd'hui, À faire, Les agents, in the file's order | ↑, ↓ (28 × 28, at 30 % and inert at an end), switch | `[panel] order`, `today`, `tasks`, `agents` |
| | Les fenêtres | switch | `[panel] windows` |
| L'HORLOGE | Les secondes | switch | `[panel.clock] seconds` |
| | Quand la minute change | menu: Compteur, Rouleau, Volet, Néon, Sans mouvement | `[panel.clock] transition` |
| | Police de l'horloge | menu: "Martian Mono (fournie)", then the installed monospaced families (`fc-list :spacing=mono`, on a thread as the program starts) | `[panel.clock] font` |
| | Couleur de l'heure | a 12 px swatch, menu: Blanc doux, Vert, Bleu, Ambre (each with its swatch); a colour of the file's own shows "Personnalisée · #3DFFA2" and stays until another is chosen | `[panel.clock] color` |

- **Under the title**: "La transparence de la barre et les mouvements
  réduits se règlent dans Apparence et langue ›", which opens 6.2 with
  its row lit.
- **A screen's form**: written at once as that screen's `panel-form`
  ("Forme de la barre, écran du portable : Mini", "Annuler"); the
  compositor forgets the form chosen there with a click. In automatic,
  the line says the width ("Automatique : pleine, l'écran fait 2560 px de
  large (pleine dès 1796).") or the click's choice ("Automatique : mini,
  choisie d'un clic sur son bord.") with "Revenir à la forme de sa
  largeur", which asks the compositor (`bar-auto NAME` on the screens'
  line) to forget it: nothing is written in `config.toml`. A screen with
  no bar now adds "La barre n'y vient que si l'écran principal
  s'éteint."; one unplugged is at 45 % and inert. The compositor's
  screens' line now says each screen's bar (`bar`) and the form chosen
  with a click (`bar_chosen`).
- **The order**: ↑ or ↓ writes `[panel] order` whole ("Ordre de la barre
  : À faire, Aujourd'hui, Les agents", "Annuler"). `Space` or `Enter`
  on a button moves its group; the keyboard stays on that button as it
  follows its row, and goes to the other one at an end. `Alt+↑` /
  `Alt+↓` on a group's switch moves it too.
- **Nothing to show**: without a calendar (`[[day.calendars]]`) the
  meeting's and Today's rows, without a task board (`[[day.tasks]]`) To
  do's, say in amber "Rien à montrer : aucun agenda ni tableau de tâches
  branché." with "Agenda et tâches ›"; their switches stay.
- **The preview** (214 wide, 20 px right of the rows; drawn over the
  page at its place and held at the page's top as it scrolls): "APERÇU"
  and the laptop's screen's form ("Portable · pleine"); the screens as
  Écrans places them, at 1/30, each with its bar's strip on the chosen side and
  its caption ("Écran 2 · sans barre", "· débranché" dashed); then the
  laptop's bar drawn at its logical sizes (960 high) at 55 %, 8 px from a
  line standing for the screen's edge, on the chosen side (the line on the
  bar's outer side), with the mockup's sample content
  in the column's order, the groups shown or not, the windows over the
  desktops, the connections, the levels and the footer. Its clock is the
  real time with the chosen seconds, font, colour and the 6.2 time
  format, ticking while the page shows (each second with the seconds,
  else each minute); a transition chosen plays once on its minutes. A
  form change moves its width along the bar's switch (none with reduced
  motion). A click on one of its groups lights that group's row. Under
  it: "La barre de l'écran du portable, à 55 %. Un clic sur un groupe
  allume sa ligne."
- **The search** finds the rows by the spec's words and their keys;
  "Forme de la barre", "Changer de forme à la main" (super+shift+b, toggle-bar,
  clic, bord) and "Ordre des groupes" (ordre, monter, descendre,
  ranger; it lights Today's row) are the page's own rows.
- **Choices made here (to confirm on the machine)**: the order's toast
  says "Ordre de la barre : …" as the spec asks while its search result
  is named "Ordre des groupes"; the colour's swatch sits beside the menu
  button, not inside it; the preview's bar is a drawing of the bar, not
  the shell's own surfaces; the sample agents are drawn as the mockup's
  heads, not the pandas' pictures.

## Compte (6.11)

Issue #411, variant A of the mockup (`s611`), as the issue's last
comment, approved 2026-11-05, specifies it, the pandas made larger than
the mockup's at the maintainer's word. Section `account` (`hocus settings
account`), SYSTÈME's second row. Nothing is written in `config.toml`: the
name and the avatar are AccountsService's, the password the system's
(`passwd`, PAM). The header keeps "Enregistré".

| Group | Row | Control | Where |
|---|---|---|---|
| PROFIL | the avatar's row: the avatar (88 px circle: the picture, or the initial on the accent's gradient), the name (18/700), "Sur l'écran de verrouillage, à l'ouverture de session et dans la barre." | "Changer l'avatar…" (image icon), opening the popover | `IconFile`; `SetIconFile` |
| | Nom affiché: "Ton nom complet, tel que le bureau te salue." | a 240 px field with a pencil; `Enter` or the keyboard leaving it saves (if changed and not empty), `Esc` puts it back | `RealName`; `SetRealName` |
| | Identifiant: "Le nom de connexion ; il ne se change pas ici." | Martian Mono 12.5, read only | `UserName` |
| | Type de compte: "Peut installer des logiciels et changer les réglages du système." / "Les réglages du système demandent le mot de passe d'un administrateur." | "Administrateur" / "Standard", read only | `AccountType` |
| SÉCURITÉ | Mot de passe: "Il ouvre la session, la déverrouille et confirme les actions d'administrateur." (without `passwd`: "Le mot de passe se change avec les outils du système.", the button inert) | "Changer…" (key icon), opening the sheet | `passwd` |
| | Verrouillage automatique: "Quand la session se verrouille d'elle-même." | link "Énergie ›", opening 6.10 with "Verrouiller après l'assombrissement" lit | |
| PLUS TARD | Comptes en ligne (globe, amber chip) | inert | |

- **The popover** (400 px, under its button, its right on the button's):
  "LES PANDAS", the eight pandas at 76 px in a 4 × 2 grid, the current one
  ringed 2 px with the accent; a divider; "Choisir une image…" and
  "Retirer"; "Une image est recadrée en carré au centre ; « Retirer »
  remet l'initiale." A panda applies at once and closes it; toast
  "Avatar changé." with "Annuler" (`Ctrl+Z`), which sets the previous
  picture's bytes back. "Choisir une image…" opens the portal's file
  chooser (PNG, JPEG, WebP); the picture is cut to its centred square,
  made 512 px at most, written as PNG in `$XDG_RUNTIME_DIR` and set
  (AccountsService copies it; the file is removed). `←` `→` `↑` `↓` move
  in the grid, `Enter` chooses, `Esc` or a click elsewhere closes.
- **The pandas**: eight 512 px PNGs, the mockup's panda on eight
  backgrounds (`crates/hocus-settings/data/avatars`, drawn by
  `scripts/avatars/generate.py`), carried in the program and installed in
  `share/hocuspanda/avatars/` by `packaging/install.sh`; an installed
  panda is set by its path, else its bytes are written as a picture is.
  The current one is known by its bytes (AccountsService keeps a copy).
- **The sheet** (420 px): "Changer le mot de passe", its line, "Mot de
  passe actuel", "Nouveau mot de passe", "Encore une fois" (dots, an eye),
  under the last "Les deux sont identiques." or "Les deux ne sont pas
  identiques." as it is typed; the hint "Le système peut refuser un mot de
  passe trop court ou trop simple : sa raison s'affiche ici."; "Annuler"
  and "Changer" (green once the current is filled and both new ones
  match; "Changement…" while it runs, the fields inert). The current one
  refused: "Ce n'est pas le mot de passe actuel. Vérifie-le et réessaie."
  under it, its border `#F2945B`, the keyboard back in it, all of it
  chosen; the new one refused: PAM's reason under it ("BAD PASSWORD:"
  left out); anything else: "Le mot de passe n'a pas changé : …"; no
  answer for 10 s: "Le système ne répond pas." Success closes it; toast
  "Mot de passe changé." without "Annuler". Nothing of it joins `Ctrl+Z`.
- **`passwd`** (`passwd.rs`) runs on a thread of its own, on a
  pseudo-terminal of its own (its own session, the terminal its
  controlling one, echo off), its prompts answered in turn: a prompt is
  what it writes without ending its line, so the session's language does
  not matter; what it says between the new password and the next prompt
  is PAM's refusal; ending in an error before the new one is asked is the
  current one refused. The three values are `Secret`s (`secret.rs`: one
  buffer that never grows, zeroed when set again, cleared or dropped, its
  `Debug` saying nothing, not even its length), copied once for the
  thread, never logged; the window's log says only whether each field is
  filled.
- **AccountsService** (`accounts.rs`) is followed on a thread of its own,
  started the first time the page shows: `FindUserById` of the process's
  uid, its properties read again on its `Changed` (or
  `PropertiesChanged`), its picture read and made round there. Only a
  change reaches the window; at rest nothing draws. Without it, the rows
  are empty and inert. A refusal (polkit) toasts "Le système a refusé."
- **The search** finds "Avatar" (photo, image, panda, profil), "Nom
  affiché" (nom, prénom), "Identifiant" (login, utilisateur), "Mot de
  passe" (changer, sécurité, passwd), "Type de compte" (administrateur,
  sudo), and lights their rows.
- **Choices made here (to confirm on the machine)**: the avatar is 88 px
  and the pandas 76 px (the mockup's 72 and 52), for the pandas to show;
  the sheet's fields have an eye but no paste button (`Ctrl+V` pastes);
  "Changement…" has no spinner; `Tab` in the sheet goes from field to
  field; a picture removed toasts "Avatar retiré."; the home's greeting,
  the bar's popover and the lock still draw what they drew (the lock
  already reads AccountsService's picture).

## Date et heure (6.11)

Issue #411, variant A of the mockup (`s611`), as the issue's last
comment, approved 2026-11-05, specifies it. Section `date-and-time` (`hocus settings
date-and-time`), SYSTÈME's last row. Nothing is written in
`config.toml`: the time, the zone and the automatic time are systemd's
timedated's; their format is 6.2's `[locale] time` and `[locale] date`,
only read here. The header keeps "Enregistré".

| Group | Row | Control | Where |
|---|---|---|---|
| (none) | the clock's card (88 px): the time in Martian Mono 36 in the desktop's format, the date in words (15/700, "jeudi 5 novembre 2026"), "Europe/Paris · UTC+01:00, heure d'hiver jusqu'au 28 mars" (the next offset change from the zone's rules; "pas de changement d'heure" without one) | read only | timedated's `Timezone`, tzdata |
| HEURE | Mettre à l'heure automatiquement: green "Par Internet (NTP) · à l'heure", amber "… pas encore à l'heure", "Coupé : l'heure ne se corrige plus seule.", or "Aucun service de mise à l'heure sur cet ordinateur." (the switch inert, off) | switch | `NTP`, `NTPSynchronized`, `CanNTP`; `SetNTP` |
| | Date et heure: the date (118 px, "05/11/2026", or year first when `[locale] date = "iso"`) and the time (72 px, 24 or 12 h) in Martian Mono 12.5, at 45 % and inert while automatic; off, editable, "Tape la date et l'heure, puis « Régler »." and "Régler" (green, 28 px) | two fields and a button | `SetTime` |
| FUSEAU HORAIRE | Fuseau horaire: "Paris, France · UTC+01:00" | a 200 px button with the zone's id and "›", opening the picker | `SetTimezone` |
| FORMAT | Format de l'heure et de la date: "24 h · « jeudi 5 novembre ». Une fois pour tout le bureau : la barre, l'agenda, l'écran verrouillé." | link "Apparence et langue ›", opening 6.2 with "Heure" lit | `[locale] time`, `date` (read) |
| PLUS TARD | Fuseau horaire automatique (a switch, off), Formats régionaux | inert, amber chip | |

- **timedated** is followed on a thread of its own (`timedate.rs`, zbus on
  the system bus), started the first time the page shows: its properties
  read again on each `PropertiesChanged`, and `NTPSynchronized` (which it
  never says) every 5 s only while the automatic time is on and not right
  yet. Only a change reaches the window. Without timedated the rows are
  inert and the switch's line says "Le service de l'heure du système
  (timedated) ne répond pas."; the thread tries again, slower and slower,
  silently. The calls are interactive (polkit may ask, 7.5) and answered
  aside; a refusal toasts "Le système a refusé." and the page shows what
  timedated still holds.
- **The time set by hand**: "Régler" (or `Enter` in a field) sets the
  date and time typed, read in the zone shown; toast "Heure réglée :
  14:45." without "Annuler". `↑` / `↓` in a field step its day or its
  minute. The fields follow the clock until something is typed in them.
- **The picker** (a sheet, 440 px): "Fuseau horaire" with a globe, a
  search field holding the keyboard, up to 8 rows (44 px): the city and
  its country (the typed part marked as the search's results), "America/Toronto
  · UTC−05:00", the time there in Martian Mono. Nothing typed: the
  current zone, its country's, then the best known cities. Typed: the
  cities whose name (French or English) starts with it first, then a word
  of it, its country, the zone's id, an abbreviation now or in six months
  ("CET", "PST"), an offset ("UTC+1", "+05:30"); accents and case
  ignored; among equals the best known first. `↑` / `↓` move, `Enter`
  chooses, `Esc` or a click outside closes. "Choisir Montréal" sets the
  zone; toast "Fuseau horaire : Montréal (UTC−05:00)." with "Annuler",
  which joins `Ctrl+Z` and `Ctrl+Shift+Z`.
- **The zones**: tzdata's `zone.tab` (one line per country and zone, so
  Monaco is found by its name), the cities' and countries' names in
  French and English from CLDR (Unicode License v3), and a few large
  cities living in another's zone (Montréal, Mumbai, Genève…), in
  `crates/hocus-settings/data/zones/zones.tsv`, made by
  `scripts/zones/generate.py`; their offsets and changes computed with
  jiff from the system's tzdata.
- **At rest** the page draws once a minute: its clock, from a one-shot
  timer to the next minute while it shows.
- **The search** finds "Mettre à l'heure automatiquement" (ntp,
  synchroniser, internet), "Date et heure" (régler, changer l'heure),
  "Fuseau horaire" (pays, ville, utc, gmt, décalage) and "Format de
  l'heure" (12 h, 24 h, am, pm), and lights their rows.
- **Choices made here (to confirm on the machine)**: the clock is in
  Martian Mono Regular (the Light weight is not carried); `↑` / `↓` in a
  field step its day or its minute, not the part under the caret (iced
  does not say where the caret is); the date and time fields are reached
  with the pointer, `Tab` stops on the switch, "Régler", the zone's
  button and the link; a row of the picker shows its city's own name
  ("Montréal"), the zone's row the zone's ("Toronto"); the switch shows
  the value asked until timedated answers.

## Bureaux et fenêtres (6.14)

Issue #448, variant A (one page by subject), as the issue's spec and its
"Decided (2026-11-05)" specify it: focus on click only (the draft's focus
rows are dropped, the group is "ALT+TAB"); a desktop removed while it has
windows gives them to the one before it; Super chosen to move turns the
ink off; every key is followed live (windows.md §5, §6, §9, §11, §12,
ink.md). Section `desktops` (`hocus settings desktops`), TRAVAIL's first
row.

| Group | Row | Control | Key |
|---|---|---|---|
| BUREAUX ("4 bureaux par écran") | Nombre de bureaux, "Sur chaque écran, de 1 à 9." | − the number + (32 × 32; − at 1 and + at 9 at 45 %, inert) | `[desktops] count` |
| | Changer de bureau (#947), "Super+1 met chaque écran sur son bureau 1." (per screen: "Super+1 change l’écran sous le pointeur.") | segmented: Tous les écrans, Chaque écran (6.3's words and control) | `[desktops] per-screen` (`false`: every screen together, the default) |
| | Leurs noms | a chip per desktop (its number, its name or "Bureau N" faint, a ✕ but with one left; its tooltip "Travail · 3 fenêtres" when the compositor says them), then "+ Ajouter un bureau" (gone at 9) | `[desktops] names` |
| DÉPLACER ET ANCRER | Déplacer de n'importe où | menu: Alt + glisser, Super + glisser, Aucune touche | `[windows] move-modifier` |
| | Redimensionner de n'importe où | menu: Super + clic droit glissé, Alt + clic droit glissé, Aucune touche | `[windows] resize-modifier` |
| | Bords aimantés, Ancrer en glissant contre un bord | switches | `[windows] magnet`, `snap-by-drag` |
| | Espace entre les fenêtres (#895), "Et avec les bords de l'écran et la barre" | slider 0 to 24 by 2, "8 px" | `[windows] gap` |
| | Fenêtres ondulantes | switch | `[windows] wobble` |
| | Ouvrir et fermer (#432, #740) | menu: Standard, Pluie, Givre (a list each theme of its own adds to; Givre is the thawing pane) | `[windows] animation = "standard" \| "rain" \| "frost"` |
| ALT+TAB | Alt+Tab montre | menu: Tous les bureaux, Ce bureau seulement | `[windows] alt-tab` |
| VUE D'ENSEMBLE | Coins de l’écran | what each corner does, a link to the shortcuts (#893) | `[shortcuts]`' `corner:` tokens |
| DESSINER SUR L'ÉCRAN | Dessiner sur l'écran | switch | `[ink] enabled` |

- **Changer de bureau** (#947, windows.md §12): shown with one screen
  too (the choice holds for the next one plugged); written at once,
  followed live by the compositor, its toast "Les écrans changent de
  bureau ensemble" or "Chaque écran change ses bureaux", "Annuler" and
  `Ctrl+Z` writing the other back. Found by "ensemble", "lier",
  "tous les écrans", "multi-écran", "synchroniser" (together, linked,
  all screens, span, multi-monitor).
- **Under the title**: "Les raccourcis des fenêtres et des bureaux se
  règlent dans Clavier et raccourcis ›", which opens 6.8 with its
  "Raccourcis du bureau" row lit.
- **A name**: a click (or `Enter`/`Space`) on it makes it a 128 px field,
  its text selected, 24 characters at most; `Enter`, `Tab` or a click
  elsewhere writes `names` ("Nom du bureau 4 : Projet", "Annuler"), `Esc`
  keeps the old one (and does not empty the search); an empty name
  writes `""`, the placeholder comes back. Names past the count and the
  empty ones last are left out of the file.
- **Adding** (+, "+ Ajouter un bureau") writes the count ("Bureau 5
  ajouté, sur chaque écran"): the compositor appends an empty desktop on
  every screen. **Taking out** (✕, or − for the last) asks the compositor
  first on the screens' line (`desktop-remove N`): it gives the desktop's
  windows to the one before it (the first's to the next one) and answers
  which moved; the page then writes the count and the names moved up
  ("« Courrier » retiré : ses 2 fenêtres passent sur « Travail »",
  "Annuler"). "Annuler" asks `desktop-restore N ID…` (its windows go back
  with it), then writes the file back; its redo takes it out again the
  same way. Without a compositor's answer within 2 s (or none listening),
  the file is written anyway. The compositor's line says each desktop's
  windows, every screen's together, as they change (windows.md §12).
- **Not now**: with `[appearance] reduced-motion`, the wobble's row is at
  45 %, inert, its line in amber "Coupées tant que Mouvements réduits est
  activé." with "Apparence et langue ›" (6.2's row lit); its key keeps its
  value. "Ouvrir et fermer" too: "Un fondu court tant que Mouvements
  réduits est activé."  With `move-modifier = "super"` the ink's row is at 45 %, "Super +
  glisser déplace les fenêtres : l'encre ne se lance plus. Choisis Alt
  pour la retrouver.", and choosing Super says so in its toast
  ("Déplacer : Super + glisser · l'encre ne se lance plus").
- **ESSAYER ICI** ("Ce que tu fais ici n'est pas écrit"), under
  DÉPLACER ET ANCRER: a 30 px "Tenir Alt" button (it follows the move key:
  "Tenir Super"; "Aucune touche" at 45 %, inert; held, the accent and
  "Alt tenue"; `Space` toggles it) with "Comme si tu tenais Alt : glisse
  « Notes » par son contenu."; a 640 × 230 screen at the desktop's real
  sizes, a fixed "Terminal" (210 × 140 at 24, 28) and "Notes" (184 × 124,
  the focused rim, a 22 px title bar); then what happened ("Collée au
  Terminal, à 8 px : glisse encore pour la décoller.", "Lâche-la ici : la
  moitié gauche.", "Ancrée : la moitié gauche. Glisse-la pour lui rendre
  sa taille.", "Sans Alt, le clic irait à l'application. Tiens Alt (le
  bouton au-dessus) pour la saisir ici.") and the motion's state ("Elle
  ondule pendant le geste et se pose en 400 ms.", "Mouvements réduits :
  elle se déplace d'un bloc…"). Notes moves by its title bar, or by its
  content while the key is held (the button, or the real key when the
  host lets it through). It follows the page's switches and its gap
  (the 8 px said is the slider's) live, with the
  compositor's own code: the crate `hocus-geometry` holds the rectangles,
  the snap zones (the compositor's 24 px edges and 48 px corners, the
  zone taken in a 200 ms spring, its size given back when dragged 12 px
  away) and the magnet (12 px, the 8 px gap), which both use. The wobble
  is a shear of its top following the window's speed (not the magnet's
  jumps), settling with an overshoot in about 400 ms; none without it or
  with reduced motion, where the zone is taken at once. Nothing in it is
  written.
- **RÈGLES PAR APPLICATION**: a row per rule (`[[windows.rules]]`, in
  the file's order): a 28 px tile (the application's initial on a colour
  of its id), its name (its desktop entry's, else its id), what it does
  ("Toujours sur « Courrier » · s'ouvre maximisée · au-dessus des
  autres"; nothing set: "Aucune règle encore : elle s'ouvre comme les
  autres."), "Modifier" ("Replier" open) and a ✕. Open, three rows 58 px
  in: "Bureau" (menu: "Celui où tu l'ouvres", "1 · Travail", "2 ·
  Courrier"…), "En s'ouvrant" (menu: Sa dernière taille, Maximisée,
  Moitié gauche, Moitié droite, Plein écran) and "Au-dessus des autres"
  (switch). Last, "Une autre application" with "+ Ajouter une règle": the
  applications installed without a rule (the XDG data directories'
  desktop entries, read on a thread as the program starts; their
  windows' id is `StartupWMClass`, else the entry's id), those with a
  window open first (asked of the compositor on the screens' line,
  `windows-apps`; one open without an entry by its id). Picking one adds
  its rule with only `app-id`, open. Each change writes the rules whole,
  as an array of tables ("Règle ajoutée : Musique", "Règle de Courrier :
  …", "Règle de Courrier retirée", each with "Annuler"). A desktop taken
  out moves the rules naming it to the one that took its windows, the
  later ones down one, in the same write.
- **The search** finds the rows by their names, the spec's words in both
  languages (espaces de travail, aimant, moitié, quart, ondule, encre,
  laser; workspaces, magnet, snap, tiling, wobbly, ink) and their keys
  (`count`, `names`, `move-modifier`, `snap-by-drag`, `wobble`,
  `alt-tab`, `app-id`); "Règles par application" lights the rules' last
  row; "Raccourcis du bureau" is Clavier et raccourcis' own row.
- **Choices made here (to confirm on the machine)**: the toast of a name
  says "Nom du bureau N : …"; the ink's line in amber like the wobble's;
  the stepper's − and + are text glyphs; a chip with its field open grows
  and the chips after it wrap; the trial's zones use the compositor's
  thresholds (24 px edges, 48 px corners) rather than the mockup's smaller
  ones, and its preview shows at once, without the desktop's 80 ms wait;
  a rule's tile is the application's initial, not its icon; the rules'
  menus take the pointer, `Esc` closes them (no arrow keys in them).

## Agents (6.16)

Issue #450, variant A, as its approved spec says it ("Decided
(2026-11-05)": one menu each for the halo and the peek, a switch for the
pandas in the rows, a menu for the reminder). Section `agents` (`hocus
settings agents`), TRAVAIL's fourth row. The keys are followed live by the
compositor (bar.md "6.16").

| Group | Row | Control | Key |
|---|---|---|---|
| LES OUTILS SUIVIS ("2 suivis · 3 agents en cours") | Claude Code, Codex, herdr | per tool: its 28 px mark, its state and line, its action | the compositor's watcher (4.0), not the file |
| | Un autre outil | the command `hocus agent mon-agent waiting` and "Copier" | — |
| LE HALO ("Les réunions gardent le leur") | Le halo | menu: Pour tout (beside it "attend, bloqué, fini"), Quand un agent t'attend (its button "Quand il t'attend"), Jamais | `[agents] halo` |
| | Rappeler un agent qui t'attend | menu: Après 2, 5, 10 min, Jamais; at 45 % and inert while the halo is "Jamais" | `[agents] remind` |
| | Aperçu | a 46 × 118 bar and "Attend · Bloqué · Fini" | — |
| LES PANDAS ("Ils ne bougent qu'à un changement") | Le panda qui sort de la barre | its panda (58 px) on the left; menu: Quand un agent t'attend ou a fini ("Attend ou a fini"), Quand un agent t'attend, Jamais | `[agents] peek` |
| | Les pandas dans les lignes des agents | switch; under it the five moods side by side (#649): working, waiting, done, stuck, resting, at 72 px with their word, each playing its mood 300 ms after the one before as the page opens and again under the pointer; with the switch off, their 10 px dots | `[agents] pandas` |
| | Jamais au repos | "Toujours", static | — |
| LES TÂCHES | Lancer un agent avec | menu: Claude Code, Codex, Une commande…; unset, it shows the first of Claude Code and Codex followed, else Claude Code (#1016) | `[agents] launch` |
| | La commande | text, only while "Une commande…" is chosen: run in the terminal, the task's prompt as its last argument | `[agents] launch-command` |

- **Under the title**: "Le groupe des agents dans la barre, et sa place,
  se règlent dans La barre ›", which opens 6.4 with its "Les agents" row
  lit.
- **The tools** come on the Settings' line (`agent-tools`, a JSON line
  as the line opens and when they change: each tool and its state,
  whether herdr is there and declined, whether Codex's hooks were
  approved, how many agents run). States and actions are 4.0's: Branché
  ("ses crochets sont dans ~/.claude/settings.json", "Débrancher"),
  Branché · à approuver (Codex until one of its hooks has run), Trouvé,
  pas branché ("Brancher"), Refusé ("avec « Ne rien brancher » le 30
  octobre", "Brancher"), Pas sur cet ordinateur (the row at 40 %, no
  action), herdr En marche / En marche · pas suivi / Ne tourne pas with
  "Suivre herdr". A file that does not read (broken JSON or TOML): "… ne
  se lit pas : il n'est pas touché." in peach, "Brancher" inert. Whether
  a file reads and when a tool was declined are read on a thread (the
  tool's file, `$XDG_STATE_HOME/hocuspanda/agents.toml`), as the line
  changes and as the page opens; the Settings never write them.
- **Brancher** opens the consent sheet (400 wide, `#1b2130`, the window
  under it at 60 %): the mark and "Brancher Codex", what it lets the
  desktop know, "FICHIER MODIFIÉ" and the file, "Une copie de l'original
  est gardée…", for Codex "Codex te demandera ensuite de les approuver
  avec /hooks."; "Annuler" and "Brancher" (it has the keyboard; `Tab` and
  the arrows go from one to the other, `Enter` acts, `Esc` cancels).
  Nothing is asked before its "Brancher"; then `agent-plug TOOL` on the
  line, the watcher writes, and the row follows. Toast "Codex branché"
  with "Annuler" (unplugs). **Débrancher** needs no consent
  (`agent-unplug TOOL`; "Claude Code débranché", "Annuler" plugs it back
  without asking). **Suivre herdr** off asks `agent-unfollow herdr`
  (herdr declined, its agents go), on `agent-follow herdr`. `Ctrl+Z`
  undoes and redoes all of them.
- **The preview** plays the state chosen once: the wave down the bar in
  600 ms (waiting only) as the glow fades in, then the glow stays, drawn
  still; never with reduced motion (the glow at once). A state the halo
  menu leaves out shows a plain bar and "Pas de halo pour ça". It writes
  nothing; `←`/`→` move along it.
- **The pandas** are shown larger than in the bar, and move only on a
  change: the three sample pandas hop once (650 ms, one after the other)
  as the page opens and as the switch turns on; the peek's panda comes up
  (420 ms) when a choice lets it out, and sleeps at 40 % on "Jamais".
  Nothing moves with reduced motion; at rest the window draws nothing.
- **No tool at all**: a dashed card, "Aucun outil d'agent sur cet
  ordinateur" and its line, then the command.
- **The search** finds the rows by the spec's words (outils, crochets,
  brancher, ne rien brancher, herdr, halo, lueur, vague, rappel, panda,
  peek, bulle, commande, `hocus agent`…) and the keys (`agents.halo`,
  `remind`, `peek`, `agents.pandas`).
- **Choices made here (to confirm on the machine)**: Codex is "à
  approuver" until one of its hooks (not its turn's end) has run since it
  was plugged in, remembered in `agents.toml` (`codex-approved`); a
  declined tool's day is remembered there too (`[declined-on]`); the
  pandas are 72 px in the family (48 px in three sample rows until #649)
  and 58 px for the peek; the family under the switch is the page's own; herdr declined and not running says "pas
  suivi ; « Suivre herdr » le reprend."; "Changés récemment" on the home
  does not list the tools yet; "Enregistré" does not wait for the
  watcher's answer.

## Agir sur le bureau (#440)

The agents that act on the desktop through `hocus mcp` (docs/design/mcp.md,
mockup scene 5), in the Work group after Agents (`hocus settings
act-on-desktop`; "Réglages › Agir sur le bureau" in the actions palette).
Crate `hocus-settings`: `acting.rs` (the file's agents, Claude Code's
command), `app/acting_page.rs`.

- **A card per `[[agents.mcp]]` agent**, in the file's order: its mark
  (its initial in violet), its name (its client's, "Claude Code", when the
  page plugged it in), "Branché le 12 novembre · dans tous tes projets"
  (`since`, `client`; "Nommé dans ta configuration" for one named by
  hand), « Regarder | Agir » (`access`), the rights as check boxes, two
  a line (`windows`, `desktops`, `settings`, `input`; inert at 45 % while
  it only looks), then « Dessiner à l'écran » on a line of its own (`draw`,
  off by default, #825), "APPLICATIONS OÙ IL PEUT CLIQUER, FAIRE GLISSER
  ET TAPER" (`apps`
  as chips with their ✕, « + Ajouter » listing the applications installed
  that are not there yet), « Voir son journal » (the compositor's line
  `mcp-journal`: the bar's journal opens on the focused screen) and
  « Débrancher ». No agent: one line says an agent the page does not list
  is refused.
- **« Lire et ranger les notifications »** (#923:
  notifications.md, "The bell keeps what still needs you"): a check box
  after « Dessiner à l'écran », `notifications`, off by default. Unlike
  the others it is not inert while the agent only looks: with
  « Regarder » it lets it read the bell and search the notifications'
  journal, with « Agir » pin and tidy too (mcp.md, "Notifications").
- **"TOUJOURS DEMANDER AVANT D'AGIR DANS"**: `[agents] confirm-apps` as
  chips, « + Ajouter » the same way.
- **"Montrer avant chaque clic"**: `show-before-ms` on (600, the
  default) or off (0); its line says the time.
- **« Brancher un autre agent… »** opens a sheet: « Claude Code | Un autre
  client MCP » (Claude Code inert once plugged in). Claude Code: what it
  does (Hocuspanda added to Claude Code as an MCP server in all the
  user's projects, and Claude here, read-only), the line it runs (`claude
  mcp add --scope user hocuspanda -- hocus mcp --agent Claude`) with
  « Copier », and, `claude` not on the `PATH`, that it is to be pasted in
  a terminal. Another client: the server as JSON to copy, and that
  « Brancher » adds "Agent" (then "Agent 2"…) here, read-only. Nothing is
  run or written before the sheet's « Brancher »; `Esc` cancels. Claude
  Code's agent is added once `claude` took it (on a thread, 20 s at most);
  refused, the toast says Claude Code's words.
- **Writes**: each change at once, in place, as `["agents", "mcp", NAME,
  KEY]` (the store writes in the `[[agents.mcp]]` table of that `name`,
  its other lines and comments kept; `["agents", "mcp", NAME]` alone the
  whole table, added after the others or taken out), with its toast and
  "Annuler". An agent plugged in or out has no "Annuler" (a write
  `Doing::Once`): Claude Code's own file would not follow it; « Débrancher »
  runs `claude mcp remove --scope user hocuspanda` too for an agent the page
  plugged into Claude Code.
- **Words**: `settings.acting` in the catalogue. The mockup's "Fermer avec
  des données non enregistrées : demande d'abord" is said "Fermer une
  application de la liste ci-dessous : il te demande d'abord": the
  compositor cannot know about unsaved work (mcp.md, lot B).
- **Tests** (`crates/hocus-compositor/tests/settings_acting.rs`, the
  Agents' bed, a fake `claude` on its `PATH` writing its arguments down):
  an agent of the file listed and its rights written back, comments kept,
  the compositor following; « Brancher » running `claude` only after the
  sheet's click; « Débrancher » taking it out of both. Screenshots:
  `HOCUS_SHOTS=DIR cargo nextest run -p hocus-compositor
  settings_acting::shots --run-ignored only`.

## Applications (6.15)

Issue #449, variant A, every question answered with its recommendation:
the desktop itself starts the start-up applications once the bar shows
(no systemd generator); the entries meant for other desktops are hidden
behind a line. Section `applications` (`hocus settings applications`),
TRAVAIL's second row. Under the title: "Celles qui ouvrent tes liens et
tes fichiers, et celles qui démarrent avec la session."

| Group | Row | Control | Written in |
|---|---|---|---|
| APPLICATIONS PAR DÉFAUT ("Valent aussi pour les autres applications") | Navigateur web | menu of applications | `mimeapps.list`: `x-scheme-handler/http`, `x-scheme-handler/https`, `text/html`, `application/xhtml+xml` |
| | Courriel | menu | `x-scheme-handler/mailto` |
| | Terminal | menu: Automatique, the terminals, Autre commande… | `[programs] terminal` |
| | Vidéos | menu | `video/mp4`, `video/webm`, `video/x-matroska`, `video/quicktime`, `video/x-msvideo`, `video/mpeg`, `video/ogg` |
| | Images | menu | `image/png`, `image/jpeg`, `image/webp`, `image/gif`, `image/svg+xml`, `image/avif`, `image/bmp`, `image/tiff` |
| AU DÉMARRAGE DE LA SESSION ("+ Ajouter une application") | Rouvrir les applications de la dernière session | a switch | `[session] restore` |
| | one per autostart entry | a switch; a ✕ for the user's own | `~/.config/autostart/ID.desktop` |
| CLÉS ET DISQUES (#898) | Quand une clé ou un disque est branché | menu: Proposer de l'ouvrir, L'ouvrir tout de suite, Ne rien faire | `[removable] on-plug` (`ask`, `open`, `nothing`) |

- **Drives plugged in** (#898, approved 2026-11-20): the last group, one
  row, a menu; the shell reads the key as the compositor tells it
  (followed live): a bubble offering "Ouvrir" and "Éjecter", the drive
  mounted and opened at once, or nothing (bar.md "Removable drives").
- **Reading**: a thread of the page's own (`src/applications.rs`),
  started the first time the page shows, reads the desktop entries as
  the launcher does (`hocus-xdg`: `NoDisplay`, `Hidden`, `TryExec`
  honoured), their icons in the user's icon theme (the launcher's lookup,
  64 px), the defaults, the autostart entries as the session reads them,
  and follows `mimeapps.list` and the autostart folder (inotify). Nothing
  touches the disk on the window's thread.
- **A menu of applications** (200 px): its button shows the
  application's icon (22 px) and name; the list holds the applications
  whose entry declares one of the row's types (`MimeType`), by name,
  then a hint ("Celles qui ouvrent les pages web"). The current choice
  is the row's first type's, resolved as the specification says
  (`$XDG_CONFIG_HOME/mimeapps.list`, then `$XDG_CONFIG_DIRS`', then the
  data directories' `applications/mimeapps.list`; their `[Default
  Applications]`, then `[Added Associations]`, then `mimeinfo.cache`;
  else the first application that declares it). When another of its
  types opens elsewhere, a line under the row says it ("Les vidéos WebM
  s'ouvrent avec VLC"). Choosing writes every type of the row in the
  user's `[Default Applications]`, each line in place or added at the
  group's end, the rest of the file kept, written beside then renamed
  and read back ("Navigateur web : Chromium", "Annuler"). "Annuler"
  writes the file back byte for byte when it is as written, else only
  the row's lines as they were. No application for a row: "Aucune" at
  45 %, inert, the line in amber ("Aucune application installée n'ouvre
  les liens « mailto: ».").
- **The terminal**: "Automatique" (`terminal = ""`: the first of kitty,
  foot, alacritty, xterm in `PATH`, as the compositor looks; the button
  shows the one found), the entries with `Categories=TerminalEmulator`
  (their `Exec` without field codes is written), then "Autre commande…",
  which turns the control into a 250 px Martian Mono field ("Lancée
  telle quelle par Super+Entrée."); `Enter`, `Tab` or a click elsewhere
  writes it once its program is found in `PATH` (looked for on the
  page's thread), else the line says "Introuvable dans PATH :
  kitty-nightly" in amber and nothing is written; `Esc` puts it back. A
  command the file holds that is no entry's shows in that field. The
  compositor follows `[programs]` live: the next `Super+Return` takes it.
- **AU DÉMARRAGE DE LA SESSION**: a row per entry of
  `$XDG_CONFIG_HOME/autostart` and each `$XDG_CONFIG_DIRS/autostart`
  that runs here (the user's file of an id winning; a hidden one shows,
  off; those whose `OnlyShowIn`/`NotShowIn` leave Hocuspanda out or whose
  `TryExec` is missing are not rows), by name: its icon (30 px; a command
  without an application `>_`), its name, "Installée avec l'application."
  (with its `Comment` after " · " when 40 characters or fewer) or
  "Ajoutée par toi." (with its command in Martian Mono when it is no
  application's), a ✕ (28 px) for the user's own, a switch. Off, an
  installed entry is the user's copy of it with `Hidden=true`; on again,
  that copy goes when it holds nothing else (else `Hidden=false`). The
  user's own: `Hidden=true`, then the key taken out. ✕ removes the
  user's file ("KeePassXC enlevée du démarrage"; "Annuler" writes it
  back byte for byte). "Slack au démarrage : non", "Annuler".
- **+ Ajouter une application**: a sheet over the window (420 px, the
  menus' surface, radius 14): "Ajouter au démarrage", a search field
  holding the keyboard over the launcher's applications (those already
  at start-up left out; every word typed in the name or the id, accents
  and case aside, those starting with it first), 38 px rows, the first
  selected, "Annuler" and "Ajouter" (green). Adding copies the
  application's desktop file into `$XDG_CONFIG_HOME/autostart/ID.desktop`;
  its row comes last in the group, lit as a search result. `↑`/`↓`
  move, `Enter` adds, `Esc` closes.
- **Under the card**: "Elles démarrent une fois la barre affichée, une
  fois par session. En couper une ne la ferme pas maintenant." and, when
  some entries are for other desktops only, "3 autres sont prévues pour
  d'autres bureaux et ne démarrent pas ici · Les voir": they show under
  the card at 45 %, with no switch ("Prévue pour GNOME.").
- **The session** starts them (the compositor, `--session` only): see
  [packaging/README.md](../../packaging/README.md).
- **Rouvrir les applications de la dernière session** ("Celles ouvertes
  à la déconnexion reviennent, chaque fenêtre à sa place."), the card's
  first row: a switch, `[session] restore`, on by default; the
  compositor reads it at the next log in ([windows.md
  §14](windows.md#the-last-session-comes-back-725)). Searched as session,
  rouvrir, restaurer, dernière session, fenêtres, déconnexion (reopen,
  restore, last session, log out).
- **Keyboard**: the menus open with `Space`, `Enter` or `Alt+↓`, `↑`/`↓`
  move, `Enter` chooses, `Esc` closes; a switch's ✕ comes after it in the
  `Tab` order, and `Delete` on a user's row's switch removes it.
- **The search**: par défaut, navigateur, firefox, liens, courriel,
  mailto, terminal, console, vidéos, lecteur, images, photos,
  visionneuse, ouvrir avec, démarrage, au lancement, session, démarrer
  (default, browser, links, mail, player, viewer, open with, startup,
  autostart, login); the keys `programs.terminal` and `mimeapps`.
- **Choices made here (to confirm on the machine)**: an application
  without an icon in the theme shows its initial on a colour of its id;
  the toasts of an undo say "Annulé : Navigateur web : Firefox"; the
  sheet's matching is by words, not the launcher's fuzzy ranking; a row
  with nothing chosen yet (applications there, none set) says
  "Choisir…".

## Notifications (#899)

Approved 2026-11-20 (issue #899, the mockup's section `t899`). Section
`notifications` (`hocus settings notifications`), TRAVAIL's third row, a
bell. Under the title: "Ne pas déranger, et ce que montre chaque
application qui t'a notifié."

- **Ne pas déranger** ("Aussi dans la cloche de la barre"), a switch: the
  bell's own (notifications.md, 5.4), kept by the shell. The compositor
  says it on the Settings' line (`{"dnd":true}`) as the shell tells it,
  and the switch asks `dnd on` (for an hour, as the bell's switch) or `dnd
  off`. Without the line (no compositor, no shell), it is inert.
- **PAR APPLICATION**: one row per application that sent notifications,
  the busiest this week first, then those `[notifications.apps]` names
  that sent none lately: its icon (the icon theme's, else its initial on
  a colour of its own, as the Applications page's), its name, "N cette
  semaine", and a menu of the four levels ("Bulle et son", "Bulle, sans
  son", "Historique seulement", "Rien"), written into
  `[notifications.apps]` with its toast and its undo; "Bulle et son"
  takes the key out (what applies to those not named). Empty: "Aucune
  application ne t'a encore notifié."
- **Where the list comes from**: the shell's count,
  `$XDG_STATE_HOME/hocuspanda/notification-senders`, read as the page
  opens, off the window's thread (notifications.md, "Per application").
- The page's own controls are not in the keyboard's ring yet (the mouse
  and the search reach them; the search finds "Ne pas déranger").

### What the bell keeps (#923)

Approved on 2026-11-22 (notifications.md, "The bell keeps what still
needs you"; mockup: the tools' `mockups/s30-bell`). The check box is in
the bubbles' and the history's "⋯" menu too: one menu.

- **The menu of each row**, under its four levels, a 1 px rule then a
  check box: « Vues dès que je l'ouvre », ticked by default. Unticked,
  opening the application's window folds none of its notifications.
  Written into `[notifications.seen-on-focus]` (its id `= false`;
  ticked takes the key out), with its toast ("Agenda : pas vues à
  l'ouverture") and its undo. The row's line says it while it is off:
  "9 cette semaine · pas vues à l'ouverture". The same menu, check box
  included, opens from a bubble's or a line's "⋯" (#899): one menu.
- **Journal des 30 derniers jours**, a row in a group of its own under
  PAR APPLICATION: the file's place as its line
  ("~/.local/state/hocuspanda/notifications.log", the home folder said
  `~`) and « Ouvrir », which opens the file with the desktop's
  application for it (`xdg-open`, a text editor), inert while there is
  no file. Nothing else: the file is the shell's, read by agents through
  `hocus mcp`.
- **Words**: `settings.notifications` in the catalogue; the search finds
  "Journal des notifications" and "Vues dès que je l'ouvre".

## Captures et presse-papiers (6.17)

Issue #451, variant A, as the issue's spec and its "Decided
(2026-11-05)" specify it: the shutter on by default, never heard when the
sound is muted; "Laisser de côté les mots de passe" a switch, amber when
off; the history turned off erased (but its pinned items) once the
toast is gone. Every key is followed live (screenshots.md and bar.md,
6.17). Section `captures` (`hocus settings captures`), TRAVAIL's sixth
row.

| Group (its note) | Row | Control | Key |
|---|---|---|---|
| CAPTURES D'ÉCRAN ("Copiées et enregistrées") | Dossier | the path button (a folder icon, "Images › Captures d'écran"; opens it with `xdg-open`) and "Changer…" (the portal's folder chooser) | `[capture] folder` |
| | Format | segmented PNG / JPEG | `[capture] format` |
| | Son de l'obturateur ("Nouveau") | switch | `[capture] sound` |
| ENREGISTREMENT DE L'ÉCRAN ("Le son et le micro se choisissent à chaque fois") | Dossier | as above, "Vidéos › Enregistrements d'écran" | `[recording] folder` |
| | Format | segmented MP4 / WebM | `[recording] format` |
| HISTORIQUE DU PRESSE-PAPIERS ("143 éléments · 3 épinglés", "Vide") | Garder ce que je copie | switch | `[clipboard] history` |
| | Pendant | menu: Jusqu'à la fin de la session, 1 jour, 7 jours, 30 jours | `[clipboard] keep` |
| | Laisser de côté les mots de passe | switch, the applications as chips under it | `[clipboard] skip-secrets`, `ignore` |
| | Effacer l'historique | "Effacer…" | (the compositor's line) |

- **Under the title**: "Impr, Super+Maj+R et Super+V se changent dans
  Clavier et raccourcis ›" (6.8's row lit). Under the card: "Gardé
  chiffré sur cet ordinateur ; sa clé est dans le trousseau de ta
  session.", or "…dans un fichier lisible par toi seul." when the
  history's key is `clipboard.key`.
- **A folder**: its line is the next file's name ("« Capture du
  2026-11-05 à 14-32-05.png »", today's date, the format's extension).
  "Changer…" asks the portal's `FileChooser.OpenFile` with `directory`,
  starting in the folder used, on a thread; the folder chosen is written
  from the home (`~/Bureau/Captures`), "Dossier des captures : Bureau ›
  Captures", "Annuler". A folder that is gone or read-only: the line in
  amber, "Ce dossier n'existe plus (clé USB débranchée ?) : les captures
  vont dans Images › Captures d'écran." ("Ce dossier ne s'écrit pas : …"
  when read-only), its path at 60 %; the key stays. While a recording is
  under way (the compositor's line says `{"recording": true}`), the
  recordings' rows say "Pour le prochain enregistrement".
- **The formats' lines** follow the value: "Sans perte : net pour du
  texte et du code." / "Plus léger, pour les photos ; le presse-papiers
  reçoit toujours du PNG."; "MP4 (H.264 et AAC) : se lit et s'envoie
  partout." / "WebM (VP9 et Opus) : libre, plus léger, moins lu par les
  téléphones."
- **The history off**: its line "Coupé : Super+V ne montre que les
  épinglés.", the rows under it at 45 %, inert; its toast says what goes,
  "Historique coupé : 140 éléments effacés" (the count less the pinned),
  "Annuler" within its 6 s turning it back on before the shell erases
  anything. The count is the compositor's line's `{"clipboard": {"items",
  "pinned"}}`, the shell's history as it shows.
- **Passwords**: the chips (26 high, a 16 px tile with the application's
  initial, its name): KeePassXC, Bitwarden, 1Password, then the file's
  `ignore` (by their desktop entries' names, a ✕ each; `Delete` on a
  focused one), then "+ Ajouter", a menu of the applications installed
  (6.14's list) not left out yet: "Laissée de côté : Proton Pass",
  "Retirée des mots de passe : Proton Pass", each with "Annuler". Off:
  the line in amber, "Coupé : un mot de passe copié sera gardé dans
  l'historique, chiffré, pendant 30 jours." (the keep chosen), the chips
  at 45 %.
- **"Effacer…"** turns in place into "Garder" (ghost) and "Effacer 140
  éléments" (`rgba(242,84,91,0.12)`, `#FFB3B6`), its line "140 éléments,
  sauf les 3 épinglés."; `Esc` or "Garder" go back. Confirmed, the
  compositor's line is asked `clipboard-clear`, and the header says
  "Effacé" for 4 s; no toast, nothing to undo.
- **The search** finds the rows by the spec's words and their keys;
  "Effacer l'historique" is the page's own row.
- **Choices made here (to confirm on the machine)**: the keep's button
  says its menu's words ("Jusqu'à la fin de la session"), not "La
  session"; "+ Ajouter" is a menu of the installed applications (6.15's
  sheet is not built); the chips' tiles are initials, not the
  applications' icons; Super+V's "Historique coupé · Réglages" is a line,
  not a link.

## Performances (#655)

Issue #655, as the sprint's approved mockup and spec specify it (the
recommended options): a day of the desktop's CPU and memory, as the
compositor's recorder wrote it (docs/performance.md, "A day's view").
Section `performance` (`hocus settings performance`), SYSTÈME's last row;
a signal's notification opens it. `hocus perf day` reads the same files
with the same report (`hocus_perf::report`).

| Group (its note) | What | Where |
|---|---|---|
| (the day) | "‹", "Aujourd'hui, samedi 7 novembre" ("Hier, …", or the date), "session 08:30 → 18:30", "›"; "Jour \| 7 jours" on the right. ‹ › step through the days kept, inert at either end | the files' names |
| (tiles, two by two) | CPU (the compositor's and the shell's average, in percent of one core, its CPU time, each one's); Mémoire (at the end, at the start, the peak and when, each one's); Images (the frames, those drawn while locked, the wakeups at rest a second); Mouvements (a moving wallpaper's running time, the frames of the desktop's motions, the power on battery or "sur secteur : puissance non mesurée") | the report's totals |
| SIGNAUX ("2 aujourd'hui") | each signal in orange, "⚠ 15:10–15:25 : des images sans que rien ne bouge", what it measured and its rule, "Copier le rapport" (the signal, then the day as `hocus perf day` says it, to the clipboard; "Copié" for 2 s); then "✓ Rien d'autre" (or "✓ Aucun signal") with the kinds under their thresholds | the report's signals |
| LA JOURNÉE ("une échelle par bande") | one canvas, five bands on one time axis, each with its own scale, never two: CPU stacked (the compositor blue, the shell green, a bucket's highest sample fainter above its average, the 10 % threshold dashed orange), the peaks numbered over their bars (orange for a signal's); the resident memory in two lines, a memory only growing dashed orange with "shell : ne fait que monter ⚠"; the frames a second in grey bars; what was happening (a tick per slice with events, the notable ones written: a screen, Réglages, verrouillé, fond animé, many windows); the machine's power on battery, "sur secteur : non mesurée" where on AC. Locked hatched grey through every band, a moving wallpaper hatched green over the CPU and the events. The hours under it | the day's samples in 160 slices |
| LES PICS | a row per peak: its number (orange for a signal's), when (Martian Mono), what was happening (bold) and a line ("29 images/s · en usage · 2 autres événements"), its CPU and its length; a signal's row tinted orange, a moving wallpaper's green | the report's peaks |
| ENREGISTREMENT | Mesurer la journée (a switch) | `[perf] record` |
| | Les fichiers: "~/.local/state/hocuspanda/perf · 14 jours · moins de 1 Mo par jour", "Ouvrir le dossier ›" (`xdg-open`) | |

- **"7 jours"**: the seven days up to the one shown, a row each: its
  date, a bar of its average CPU (the week's highest full), its CPU, its
  memory at the end, its signals ("⚠ 2 signaux"); a day recorded opens
  on a click, one not recorded says "—".
- **Read off the window's thread**: the day (and its week) is read on a
  thread of the page's own the first time the page shows it and when the
  day changes; nothing is read or drawn at rest. A day being recorded is
  read again when the page opens.
- **The page told**: the window tells the compositor its page as it
  changes, with its process, on the control socket (`perf settings PID
  NAME`, off its thread): the page's name is an event of the day, and the
  Settings' CPU and memory are measured while they run.
- **Choices made here (to confirm on the machine)**: the tiles are two by
  two (the page is 720 px wide; the mockup's 1340 px window had them in a
  row); the fourth tile is "Mouvements" (a moving wallpaper's time, the
  motions' frames, the power) until the Matrix rain says its own time;
  the chart has no hover (the peaks' table says what each number was);
  the CPU's bars are the slice's average with its highest sample fainter
  above it, so that a 40 s peak shows its height.

## Saving

- **At once**, with no "Apply": a switch, a menu's choice, a segmented
  choice when it changes; a slider 450 ms after it stops moving.
- **Off the window's thread**: the file's worker (`src/worker.rs`) reads
  and writes the file; the window only shows what it last read.
- **Only the changed line**: the file is edited as TOML that keeps its
  comments, order, blank lines and unknown keys (`toml_edit`, through the
  new crate `hocus-config`, which Day.1's "Choisir…" now shares); the
  line's comment stays; a table is made only when the key needs one
  (`[power.battery]`, not `[power]` as well). A key at its default is still
  written. The file is written beside itself then renamed over (through a
  link to where it really is), its mode kept; what is written is read back
  first and refused unless it says the value asked.
- **The toast**, 18 px over the window's bottom, centred on the content:
  "Mettre en veille après, sur batterie : 30 min", "Annuler", ✕. It rises
  8 px and fades in over 160 ms (with reduced motion it only appears), and
  goes after 6 s or when the next replaces it.
- **Undo** writes the previous value back: the line as it was, the key
  taken out when the file did not hold it, and a table the change made
  with it when it is left empty and says nothing (the file then is byte
  for byte what it was). "Annulé : … revient à 5 min." for 3.5 s, the row lit.
  `Ctrl+Z` undoes the changes one by one while the window is open,
  `Ctrl+Shift+Z` redoes.

## A hand-edited file

- **Watched** with inotify on its folder (editors rename a new file over
  the old), and on its link's target's. The window shows what it holds
  now, on every page; nothing is written over it. "config.toml a changé :
  relu.", with "Voir" when one value of the page that is open changed:
  that row lights. The worker tells its own writes from others' by their
  text.
- **A value not understood** (`suspend-after = "3 heures"`): the default
  applies; its row says "Dans le fichier : « 3 heures », non compris ;
  Jamais s'applique." in `#F7B98A`. Choosing a value writes over that one
  line.
- **A file that does not read**: the window is read-only. The banner
  ("config.toml ne se lit plus, ligne 12", the parser's message, the
  line about the desktop keeping the last readable configuration), "Ouvrir
  le fichier" and "Reprendre la version de 13:12". The rows show the last
  version that read, at 45 %, inert; the search still works. After each
  read that reads, the worker keeps a copy in
  `$XDG_STATE_HOME/hocuspanda/config.last-good.toml`; taking it back keeps
  the broken file as `config.toml.broken` beside it. Fixed on disk, the
  banner goes by itself.

## The search

`src/search.rs`. It looks in the sections' names, the settings' names, a
few nearby words for each in French and in English (whatever the window's
language), the other language's names, and each setting's keys
(`suspend-after`, `idle.delay`). Accents and case are ignored, `’` is `'`;
several words must all be found. The order: a section's name, then
settings whose name starts a word with the first word typed, then names
holding it, then settings found by a nearby word, then shortcuts so
found, then the settings of a section found by its name; 8 at most. The list replaces the sections:
"3 résultats · ↑ ↓ puis Entrée", each row its section's icon, its name
with the typed part lit, and "Énergie › Écran et veille", " · par
« veille »" when found by a nearby word. Opening one (a click, `Enter`)
opens its page, scrolls its row to the middle and lights it
(`rgba(108,194,135,0.20)`, a 1.5 px ring, after 250 ms, held 1 s, gone by
2.4 s; with reduced motion it only fades). The list stays; `Esc` or ✕
empties it.

"veille" finds "Mettre en veille après" (in its name), then "Couvercle
fermé" and "Bouton d'alimentation" (by « veille »).

## The keyboard

`Ctrl+F` searches (a letter typed while nothing has the keyboard starts the
search too); `Tab` goes from the search field through the sidebar's rows,
then the page's controls (`Shift+Tab` back); `↑`/`↓` move through the
sidebar's rows or the results, `Enter` opens; `Space` toggles a switch;
`Space`, `Enter` or `Alt+↓` open a menu, `↑`/`↓` and `Enter` choose in it;
`←`/`→` move a slider by a step, `Page Up`/`Page Down` by a quarter;
`←`/`→` choose on the segmented control; `Esc` closes a menu, then empties
the search, then leaves the search field, then closes the window;
`Ctrl+Z` / `Ctrl+Shift+Z`; `Ctrl+W` closes.

## Closing

✕, `Esc` (when no menu is open and the search field neither holds text
nor has the keyboard), `Ctrl+W` and a close the compositor asks (its
shortcut, for one) all close the window the same way, never
waiting on its thread: a slider still moving is written at once instead
of 450 ms later, and the window goes at once. The program ends after it,
once the file's worker has written every change asked (after 5 s at
most, with a warning in the log, should the disk hang), BlueZ's search
stopped ("the Settings closed" in its log); a launch meanwhile opens a
new window. It is an iced daemon, not an application, for that: an
application is torn down with its last window still on screen.

## The model, for the sections' tickets

`src/model.rs`. A section's ticket writes a module like `src/power.rs`
returning its `&'static [Setting]`, and names it in `model::settings_of`.
The window does the rest: its page, its rows, the search, the saving, the
undo, the watching, the warnings.

```rust
pub struct Setting {
    pub id: &'static str,                     // "power.suspend-after"
    pub section: SectionId,
    pub group: RowGroup,                      // its group's label; per_source: one value on battery, one on AC
    pub name: Words,                          // a catalogue text: words::SUSPEND_AFTER (hocus_words::settings::power)
    pub line: Option<Words>,                  // the line under the name
    pub keywords: (&'static [&'static str], &'static [&'static str]), // nearby words, French then English
    pub kind: Kind,                           // Switch | Menu(Vec<Choice>) | Slider { min, max, step, unit } | Text
    pub places: Places,                       // One(Place) | PerSource { battery, ac }
    pub needs: Option<&'static str>,          // the switch it depends on
}
pub struct Place {
    pub key: &'static [&'static str],         // ["power", "battery", "suspend-after"]
    pub codec: Codec,                         // Bool | Int { min, max } | IdleSeconds | Delay | Word(&[..]) | Text
    pub default: Value,                       // what applies without the key
}
pub enum Value { Bool(bool), Int(i64), Seconds(Option<u64>), Word(&'static str), Text(String) }
```

`store::Slot` is one value of a setting (its id, and its power source when
it has one each way); `store::read` says what a text holds of every slot
(`Reading::Absent`, `Value`, `NotUnderstood`), `store::written` changes one
slot in a text. Settings that live outside the file (Wi-Fi networks,
Bluetooth pairings, the password, the time zone) are their tickets' to
model: they go to their services, off the window's thread, never into the
file.

## How it is built

- The window's state is iced's (`src/app`): every change of the file goes
  to the worker over a channel and comes back as what the file now holds;
  second launches come in the same way.
- **At rest it draws nothing**: no timer, no tick. Motions (the toast
  rising, a row lit, a switch's knob, a menu opening) ask for frames only
  while they move; toasts go and sliders are written on one-shot timers.
  The caret of the search field blinks while the field has the keyboard
  (iced's), and draws then.
- **Every frame draws the whole window.** On the CPU, iced (tiny-skia)
  drew only the regions it found changed since the buffer's last frame,
  and missed what is drawn past a piece's bounds: a shadow (the toast's),
  an anti-aliased stroke, a canvas's text moved with the page (6.4's
  preview), a gradient drawn in pieces (its seams), a closed menu. Those
  pixels stayed on screen. The Settings ask iced's CPU renderer to draw
  each frame whole (`iced_tiny_skia::draw_whole_frames`, a patch of the
  workspace's in `vendor/iced_tiny_skia`, #662). A whole frame of the
  window at 1100 × 760, scale 2, takes about 40 ms on a 2023 laptop's CPU
  (20 to 70 ms); the regions found changed cost as much or more after a
  scroll, a toast or a menu, which change most of the window. At rest
  nothing changes and nothing draws. On the GPU, wgpu draws every frame
  whole already.
- The worker's threads: one owns the file (reads, writes, the last
  version that read, the recent changes in
  `$XDG_STATE_HOME/hocuspanda/settings-recent`), one waits in inotify's
  read.
- **What it shows is said in its log** (target `hocus_settings::shows`,
  JSON: the page, the sections, the query and its results, the lit row,
  the toast, the file's state, the banner, each row's value and warning)
  and **where its pieces are** (`hocus_settings::places`, at debug: each
  id'd piece's place in the window, scrolling counted; `wheels`: how
  many wheels the window had taken when they were read, so that a test
  scrolling the page knows its wheel was taken, moved or not, before it
  clicks; and `shown`: the `serial` of the "shows" line they follow, said
  once two collections agree, so that a test clicks where the window is
  as it last showed), as the shell says what it draws. Every "shows"
  line is followed by places at least as recent, whatever changed it (a
  light going out at a frame too), and the tests click only from those
  (#684). Tests read both; names for
  screen readers come with the accessibility slice.

## Choices made here (to confirm on the machine)

- The battery's dim in `[power.battery] idle` (6.10, above).
- The avatar's initial is drawn in Manrope Bold: Unbounded is not carried.
  No picture yet on the home (the Compte page sets it in AccountsService,
  6.11).
- The home's cards: Écrans says the lit screen's size ("2560 × 1600"),
  or how many are lit ("2 écrans", #926); Son's its output (6.5);
  Bluetooth's how many are connected (6.7); Énergie's the battery (or
  "Sur secteur") and the suspend delay; Apparence's the theme and the
  language the desktop is in ("Sombre · français", #926).
- The keyboard's ring is drawn on the piece's own edge, not 2 px outside
  it; the labels' 0.1 em letter spacing is not drawn (iced has none).
- A found row is scrolled to at once, without a smooth scroll; then it
  lights as the spec says.
- "Ouvrir le fichier" opens the file with `xdg-open`, not at the line.
- The window has no resize edges of its own yet (its 1100 × 760 fits a
  laptop's screen); it moves by the compositor's grip or by its header.
- Under a compositor without xdg-decoration, winit draws its own frame
  around the window: the Settings are made for Hocuspanda's.
- Son (6.5): the meter's stream is not `node.passive` as the spec draft
  said: a passive stream never wakes the microphone, so the meter would
  stay empty unless another application recorded. It records only while
  the input group shows, which is what the sign says.
- Son: the applications' tiles are their letters on the bar's colours;
  their icons are not read yet. A Bluetooth headset's battery is not on
  its line yet (BlueZ's `Battery1` is read by the bar, not the Settings),
  nor an external screen's name and size from the compositor's outputs:
  the line says "Bluetooth", "Écran externe".
- Son: a menu at the page's bottom opens over its button when the window
  ends under it.

## Not built here

- The compositor follows the file live for `[pointer]` and `[touchpad]`
  (6.12), `[idle]` and `[power]` (6.10), `[outputs]` and `[panel] output` (6.9), `[keyboard]` and
  `[shortcuts]` (6.8), `[appearance]` and `[locale]` (6.2), `[wallpaper]`
  (6.3), `[panel]` and `[panel.clock]` (6.4, bar.md), through one watcher
  (`reload.rs`); each other setting's ticket adds its own.
- The pages whose tickets are not built yet (6.13 to 6.17, Day.1).
- Bluetooth (6.7): turning Bluetooth on through rfkill while airplane
  mode blocks it (with the Réseau page's rfkill, 6.6). The window hidden
  (not closed) still searches and stays visible: the Settings do not know
  it is hidden yet.
- Réseau: the 802.1X sheet's anonymous identity and advanced options, a
  form to type a WireGuard tunnel. A VPN that asks at each connection
  asks in the shell's dialog (#930, polkit.md "NetworkManager's
  secrets").
- The popovers' "… settings" links straight to a section (each popover's
  ticket; `hocus settings SECTION` is there for them), but the sound's
  (6.5).
- Son: the alert sound and volume above 100 % (their ticket); the device
  events' toasts are not tested headless (null sinks have no device), nor
  the headset's call mode (null nodes have no profiles): the graph's and
  the page's unit tests cover them.

## Tests

`crates/hocus-compositor/tests/settings.rs`: a headless compositor, the
real `hocus-settings` drawing on the CPU, a configuration file, state,
home and runtime directories of the test's own, no bus, no power supply;
waits on what the window's log says, never on a time, except to check
that nothing draws at rest.

- `the_window_opens_with_its_sidebars_18_sections`
- `searching_veille_finds_the_suspend_delay_the_lid_and_the_button`
- `changing_the_delay_writes_idle_delay_at_once_keeping_the_rest`
- `annuler_and_ctrl_z_take_the_value_back`
- `a_hand_edit_of_the_file_shows_in_the_window`
- `an_unreadable_file_turns_it_read_only_and_the_last_readable_one_comes_back`
- `a_value_not_understood_warns_on_its_row`
- `a_second_launch_brings_the_first_forward`
- `at_rest_it_commits_nothing`
- `after_a_scroll_round_trip_and_a_toast_the_window_is_as_before`: on
  the Power page and the Appearance and language page at scale 2, the
  window's pixels after a scroll, a switch, a menu and toasts are those
  before them (#662)
- `the_grip_shows_on_hover_at_the_top_edge_and_a_drag_on_it_moves_the_window`
- `the_close_button_esc_and_ctrl_w_close_the_window`
- `a_change_made_just_before_closing_is_on_disk`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/appearance.rs` (6.2, the themes): the
real shell and Settings, the portal on a D-Bus daemon of the test's own:

- `switching_to_light_redraws_the_bar_and_the_calendar_in_light_live`
- `the_accent_changes_the_bars_accent_colour`
- `the_settings_window_draws_in_the_theme_and_follows_the_file`
- `the_portal_answers_color_scheme_and_signals_its_change`
- `once_the_switch_is_drawn_nothing_commits_at_rest`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_appearance.rs` (6.2, the page):

- `the_page_shows_its_five_groups_and_choosing_light_turns_the_desktop_light`
- `a_swatch_writes_the_accent_and_the_row_says_its_name`
- `twelve_hours_shows_2_25_pm_in_the_bar_the_calendar_and_the_lock`
- `the_language_switch_turns_the_shell_and_the_window_to_english_at_once`
- `at_rest_the_appearance_page_and_the_bar_commit_nothing`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_bar.rs` (6.4), on a compositor
of two screens (a laptop's 2560 × 1600 at 1, 3440 × 1440), the
Settings alone:

- `the_page_shows_its_groups_a_row_per_screen_and_the_preview`
- `gauche_writes_panel_side_and_the_bar_and_the_preview_move_to_the_left`
- `a_screens_form_is_written_at_once_and_annuler_takes_it_back`
- `back_to_the_form_of_its_width_forgets_the_click`
- `moving_to_do_up_writes_the_order_and_the_keyboard_follows_its_button`
- `hiding_today_writes_panel_today_and_a_group_with_nothing_to_show_says_so`
- `the_clock_rows_write_panel_clock_and_a_colour_of_the_files_own_stays`
- `searching_super_b_ordre_and_secondes_finds_their_rows` (and "gauche")
- `the_links_open_their_pages_with_their_row_lit`
- `at_rest_the_bar_page_draws_only_its_clock`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

Unit tests of 6.4: a group moved up or down, the file's forms and order,
`fc-list`'s families (`hocus-settings`). What the bar does with the keys
is `bar_live.rs`'s (bar.md).

`crates/hocus-compositor/tests/settings_wallpaper.rs` (6.3), on a
compositor of two screens (1920 × 1080, 1280 × 800), the real shell and
Settings, the file chooser a fake portal on a D-Bus daemon of the test's
own:

- `choosing_brume_redraws_the_desktops_background`
- `a_picture_chosen_in_the_file_chooser_is_copied_and_drawn`
- `each_screen_takes_its_own_background`
- `the_lock_shows_the_desktops_wallpaper_dimmed`
- `the_lock_takes_a_picture_of_its_own`
- `a_swatch_colours_the_plain_background`
- `the_wallpaper_accent_takes_the_wallpapers_colour`
- `at_rest_the_wallpaper_page_commits_nothing`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

Unit tests of 6.3: the palettes, the words, the line, a picture covering,
contained or centred and its accent, a file that is no picture, the blur
(`hocus-link`); the file's screens' pictures, the copy's name
(`hocus-settings`); the accents lifted reading on both themes.

`crates/hocus-compositor/tests/settings_sound.rs` (6.5): the same window
against a PipeWire of the test's own (null sinks and a null source;
WirePlumber's part a `pw-metadata` of the test's; the meter's stream
linked by the test as a session manager would; never WirePlumber nor the
session's PipeWire), the shell too where the bar is part of it:

- `the_sound_page_lists_the_sinks_and_sources_with_the_default_checked`
- `choosing_an_output_sets_the_default_and_annuler_takes_it_back`
- `a_volume_and_a_mute_moved_on_the_page_reach_pipewire`
- `an_application_playing_joins_the_list_and_its_device_can_change`
- `no_application_says_aucune_application_ne_joue_de_son`
- `the_meter_listens_only_while_the_input_shows`
- `the_popovers_link_opens_settings_on_son`
- `at_rest_the_page_commits_nothing`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

Unit tests of 6.5: the graph's devices and profiles (never "Off"), a
stream's target and the chosen defaults, a metadata key taken away, the
channels' volumes, the setter's commands (balance, profile, target, a
volume keeping the balance), the meter's scale, the tone's side
(`hocus-sound`); the balance read and written, a headset's microphone
offered by its call mode, the page's settings found by their words
(`hocus-settings`); the sound popover's height and its link's place
(`hocus-shell`).

`crates/hocus-compositor/tests/settings_bluetooth.rs` (6.7): the same
window against a BlueZ faked on a private bus (`levels/bluez.rs`, the
bar's), never the machine's:

- `the_bluetooth_page_lists_paired_devices_and_those_around`
- `a_paired_device_connects_one_that_does_not_answer_says_so_and_disconnect`
- `pairing_without_a_code_moves_the_device_to_my_devices_connected`
- `leaving_the_page_stops_the_search_and_hides_the_computer`
- `off_blocked_and_without_adapter_say_so`
- `the_keyboard_goes_through_the_lists`
- `the_home_card_and_the_search_lead_to_the_page`
- `at_rest_the_page_draws_nothing`
- `pairing_a_phone_shows_the_code_and_confirms_it`
- `annuler_on_a_code_refuses_it_and_says_nothing`
- `pairing_a_keyboard_lights_the_digits_typed`
- `a_legacy_device_asks_for_a_pin`
- `a_phone_that_starts_the_pairing_reaches_the_page_while_it_is_open`
- `the_device_giving_up_closes_the_sheet_and_says_so`
- `forgetting_asks_then_removes_the_device`
- `renaming_sets_the_alias_and_annuler_takes_it_back`
- `connect_automatically_is_its_trust_and_annuler_takes_it_back`
- `the_popovers_dans_les_reglages_row_opens_the_page_and_pairs` (the shell too)
- `at_rest_with_a_sheet_closed_the_page_draws_nothing`
- `screenshots_for_the_pull_request`,
  `screenshots_of_the_codes_for_the_pull_request` (ignored;
  `HOCUS_SHOTS=DIR`)

Unit tests of 6.7: the kinds from icons, classes and appearances, the
bar's row, what is shown of BlueZ's objects on, off and blocked
(`hocus-bluetooth`); a device's words, the home's card, the page's
settings found by their words, a second launch's `--pair`
(`hocus-settings`); the popover's height with its link, its `Tab` order
with the rows left to the Settings (`hocus-shell`).

`crates/hocus-compositor/tests/settings_network.rs` (6.6): the real
Settings against a NetworkManager of the test's own on a private system
bus (`levels/nm.rs`) and radios of their own (`levels/rfkill.rs`, a Unix
socket given as `HOCUS_RFKILL`):

- `the_network_page_shows_the_connected_network_and_the_ones_around`
- `an_open_network_joins_from_its_row_and_disconnect_leaves`
- `the_wifi_switch_toasts_and_annuler_turns_it_back_on`
- `a_saved_networks_password_shows_with_the_eye_and_changes_with_enter`
- `forgetting_a_network_deletes_it_and_annuler_brings_it_back_with_its_password`
- `a_change_polkit_refuses_is_said_and_nothing_changes`
- `a_wrong_password_in_the_sheet_says_so_and_keeps_the_field`
- `airplane_mode_blocks_wifi_and_bluetooth_and_restores_what_was_on`
- `without_networkmanager_the_page_is_read_only`
- `at_rest_the_page_draws_nothing`
- `a_hidden_network_joins_with_its_name_typed`
- `an_enterprise_network_sends_its_8021x_settings` (PEAP, then TLS with
  its files from a portal's file chooser on the test's bus)
- `a_wep_network_sends_its_key`
- `the_cable_says_unplugged_then_connected`
- `launched_with_join_opens_that_networks_sheet`
- `importing_a_wireguard_file_adds_a_vpn_that_is_off` (and an OpenVPN
  file's user name and password)
- `an_openvpn_file_without_its_plugin_says_so`
- `a_vpn_switch_activates_and_deactivates_it` (a failure's reason, the
  "⋯" menu's rename and delete with its undo)
- `the_popovers_dans_les_reglages_row_opens_the_sheet_for_that_network`
  (with the shell; and "Réglages du Wi-Fi…")
- `in_airplane_mode_the_bar_says_it_and_its_switch_turns_the_wifi_on_alone`
- `screenshots_for_the_pull_request`, `screenshots_of_the_sheets`
  (ignored; `HOCUS_SHOTS=DIR`)

Unit tests of 6.6: the radios' airplane mode and what was on kept once
(`hocus-network`); the rows' words, the saved networks' order and age,
the home's card, the cable's words, a WEP key told from a passphrase,
the page's settings found by their words (`hocus-settings`); a second
launch's line with `--join` (`single.rs`).

`crates/hocus-compositor/tests/settings_screens.rs` (6.9), on a compositor
of two screens (2560 × 1600 at 1, 3440 × 1440):

- `the_arrangement_is_drawn_from_the_compositors_screens`
- `dragging_the_external_above_the_laptop_writes_both_places`
- `the_scale_is_written_at_once_and_annuler_puts_the_file_back`
- `a_resolution_kept_with_garder_is_written`
- `a_resolution_not_kept_goes_back_after_15_s_on_the_held_clock`
- `the_compositor_follows_the_files_screens`
- `windows_go_along_with_their_screen`
- `a_window_goes_back_to_its_screen_turned_on_again`
- `searching_hidpi_and_miroir_finds_the_scale_and_mirroring`
- `at_rest_the_screens_page_commits_nothing`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_mouse.rs` (6.12), the same bed
with the harness's touchpad and mouse:

- `the_page_lists_the_touchpad_and_the_mouse`
- `unplugging_the_mouse_leaves_one_line_in_its_group`
- `natural_scrolling_on_the_touchpad_writes_touchpad_natural_scroll`
- `the_test_area_says_which_device_scrolled`
- `tap_and_drag_is_inert_while_tap_is_off`
- `annuler_takes_the_touchpad_setting_back`
- `searching_tap_finds_tap_to_click`
- `a_touchpad_gets_tap_to_click_by_default`
- `a_hand_edit_of_the_file_reaches_every_device`
- `the_gestures_group_says_the_fingers_and_switches_three_fingers_off`
- `a_three_finger_touchpad_greys_the_four_finger_row`
- `the_diagrams_move_only_while_shown_and_focused`
- `with_reduced_motion_the_diagrams_stand_still`
- `searching_geste_lists_the_three_gestures_rows_then_the_desktop_keys`
- `swipe_desktops_off_keeps_three_fingers_off_the_desktops`
- `screenshots_of_the_gestures` (ignored; `HOCUS_SHOTS=DIR`)
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_keyboard.rs` (6.8), the same bed
with an XKB registry of the test's own:

- `the_shortcuts_are_on_a_sub_page_with_their_own_search`
- `desktops_one_to_nine_are_one_folded_row`
- `recording_a_shortcut_suspends_the_desktops_own_and_a_conflict_shows`
- `a_rebinding_takes_effect_live`
- `retablir_takes_the_line_out_of_the_file`
- `numlock_at_login_writes_keyboard_numlock`
- `a_layout_added_writes_the_list`
- `numlock_is_on_as_the_session_opens`
- `the_keyboards_layouts_and_repeat_follow_the_file`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_account.rs` (6.11, Compte), the
same bed with AccountsService faked on a D-Bus daemon of the test's own
(`levels/accounts.rs`), the portal's file chooser on it, and a fake
`passwd` first on the `PATH` (never the system's: without it, the `PATH`
holds no system folder):

- `the_account_page_shows_the_name_login_type_and_avatar`
- `choosing_a_panda_sets_the_icon_file_and_annuler_takes_it_back`
- `a_picture_is_cropped_square_before_it_is_set`
- `the_display_name_is_saved_on_enter`
- `a_wrong_current_password_is_said_on_its_field`
- `a_new_password_refused_by_the_system_shows_its_reason`
- `the_password_is_changed_and_never_reaches_the_log`
- `a_refusal_by_polkit_leaves_the_values_unchanged`
- `without_passwd_the_button_is_inert`
- `the_lock_link_and_the_search_light_their_rows`
- `at_rest_the_page_commits_nothing`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_time.rs` (6.11, Date et heure),
the same bed with timedated faked on a D-Bus daemon of the test's own
(`levels/timedate.rs`):

- `the_page_shows_the_clock_the_zone_and_the_automatic_time`
- `not_on_time_yet_and_no_time_service_are_said`
- `automatic_time_off_lets_the_time_be_set`
- `the_time_zone_picker_finds_montreal_by_mon_and_sets_it`
- `the_picker_moves_with_the_arrows_and_closes_with_esc`
- `a_refusal_by_polkit_leaves_the_values_unchanged`
- `a_zone_changed_elsewhere_shows_at_once`
- `without_timedated_the_page_says_so`
- `the_format_link_and_the_search_light_their_rows`
- `at_rest_the_page_draws_once_a_minute_only`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_perf.rs` (#655, Performances),
the same bed with the compositor recording every 200 ms; the page's logic
(the day read, the tiles, the chart's slices, the day picker) is tested in
`hocus_settings::perf`, its look on screenshots of an invented day
(`hocus_perf::fixture`):

- `the_page_opened_is_in_the_day_and_the_settings_are_measured`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

`crates/hocus-compositor/tests/settings_applications.rs` (6.15), the same
bed with applications, a `mimeapps.list` and autostart folders of the
test's own (`XDG_CONFIG_DIRS` too):

- `choosing_a_browser_writes_its_four_types_in_mimeapps_list_keeping_the_rest`
- `annuler_puts_mimeapps_list_back_byte_for_byte`
- `a_row_with_no_application_is_inert_and_says_so`
- `other_command_writes_programs_terminal_and_super_return_uses_it`
- `turning_off_an_installed_autostart_entry_writes_a_hidden_copy`
- `adding_an_application_copies_its_entry_into_autostart`
- `screenshots_for_the_pull_request` (ignored; `HOCUS_SHOTS=DIR`)

Unit tests: the sections and groups, the delays' and the idle delay's
codecs, the search's order, accents and keys, the store's edits (only the
line, its comment kept, tables made, a value written back as it was), the
power source from the kernel's supplies, the recent changes kept, the
second launch's line, the ids' names; the zones' offsets, next changes
and the picker's search, the dates and times typed; a picture cut
square, the pandas known by their bytes, `passwd`'s reasons, the
`Secret` never said; `hocus-config`'s edit
through a link with its mode; the user popover's rows; the launcher
reading the package's entry as "Réglages".
