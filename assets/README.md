# assets

The game's own data and images: what ships with the game, not a disc's. Nothing here is read by the
game as a file. One build step checks every file and writes it into the game's own OVol volume (`content/game`),
and the game reads that.

## Folders

- `menu/`: `gt-menu-v2.json`, the menu layout (pages, tiles, palette, texts). It goes into the volume as it is.
- `images/`: the game's own pictures, `.png`, 8 bits a channel, RGB or RGBA. Each one is named in the game as its file
  without `.png` (`images/title-logo.png` is `title-logo`). Today: `gt-menu-bg.png` (the menu background) and
  `title-logo.png` (the title screen's logo).
- `insert/`: facts the installers apply to cars and courses, and the makers, in YAML. The folder takes exactly
  these files, each starting with `version: 1`:
  - `makers.yaml`: every maker: id, name, kind, parent, country, and the code each title uses for it. Every
    installer writes them into the `meta` volume's `Makers` record.
  - `gt2.yaml`, `gt3.yaml`, `gt4.yaml`: one title's facts, as maps by content ID (`makers`, `notes`,
    `data_from`, `layouts`, `maker_spellings`). The title's installer applies them as the last step of each car
    or course and marks each value in the item's `Origin` with its file and line (`assets/insert/gt4.yaml:23`).
  - `editions.yaml`: the makers of cars an edition adds, and the makers only those cars have.

  The schemas are in `content/assets/src/insert.rs`. The installers read the `game` volume, not these files:
  rebuild the volume after a change.
- `parts/`: `exclusives.yaml`, the dealer exclusives: each model line with its cars and its three parts. The schema
  is in `content/assets/src/exclusives.rs`. The build checks the file and writes nothing from it yet: the career
  reads its built-in list (`systems/career/src/parts/exclusive/list.rs`), and a test holds the two equal.

- `leagues/`: one folder a league (`open/`): its name and physics level (`league.yaml`), the values its events
  share (`values.yaml`), which of the discs' events it holds (`discs.yaml`), and its pages. A page is a numbered
  folder (`pages/01-cups/`) with one numbered file an event (`01-open-sunday.yaml`); the numbers give the order.
  An event takes its league's and its page's values under its own. Two files are shared by all events:
  `course-groups.yaml` and `car-tags.yaml`. See `leagues/README.md`. The reader is
  `content/assets/src/leagues.rs`; without the folder the volume has no leagues.

More folders come as each crate's data moves here (AI, cars, courses, HUD). The build knows each folder by name; a file
or folder it does not know is an error, not skipped.

## Format

Data files here are YAML (`.yaml`), each kind of file with its own typed schema; the build turns them into OVol
records, so the game never reads YAML. `insert/`, `parts/` and `leagues/` are in YAML; each other file
moves here with its crate's turn in the rewrite. The menu layout is kept as JSON for now and is converted when
the menu's turn comes.

How a data file is written (the reader is `content/assets/src/yaml.rs`; anything else is an error naming the file,
line and column):
- One document a file. Indent with spaces: a tab in a line's indentation is an error.
- Only the fields the schema has, each once: an unknown field or a repeated key is an error.
- No anchors, aliases or merge keys (`&name`, `*name`, `<<`): write each value out where it is used.
- No custom tags (`!name`).
- A value takes the type of its field. In a text field, `no`, `yes`, `on`, `010` or `1e3` is the text written,
  but quote such text anyway (`"010"`) so the file reads the same in any YAML tool. A `true`/`false` field takes
  only those two words, not `yes` or `no`. An integer has no leading zero (`10`, not `010`), and a number is finite
  (no `.inf` or `.nan`).
- `~`, `null` or nothing after the colon is null: an optional field is then absent, and any other field is an
  error. Quote it (`"~"`) to write the text.
- Comments (`#`) are welcome.

## Building

```sh
cargo build --release -p ovol-tools
ovol-tools assets <content folder> assets [picture.png]...
```

This writes `<content folder>/game`. The same input gives the same bytes, and the volume is read back before the
command says it is done. The stage scripts run it through `apps/game/game-files.sh` on this folder alone, so the
shipped volume is what is here. Pictures given on the command line (for a test) come first, in the order given,
then `images/` by name; two pictures of one name are an error. The library is `content/assets`.

For a developer's run, the game's `--layout`, `--bg` and `--art` flags still name other files in place of the
volume's. To try a picture the layout names but `images/` does not have (the menu bar's `gt-logo.png`), put it in
a folder and run the game with `--art` on that folder.

## What does not belong here

- Disc data and anything made from a disc: that is installed from the player's own discs.
- The layouts (`content/titles/*/layouts`, `content/layout-fixture/layouts`): they describe the discs' record
  formats and are source for the importers, not game data.
- Code contracts and tool inputs (the save keep list, the source check baselines, tool data).
- The release files (`apps/*/data`), which ship as plain files.
