# leagues

The leagues and the events planned for them. A league is a folder, a page of it is a folder in that, and an
event is a file on its page. Values that many events share are written once, for the league or for the page,
and an event's file holds only what makes it different.

The build writes the folder into the `game` volume as `League`, `EventPlan` and `EventWords` records; the game
reads those, never these files. The reader is `content/assets/src/leagues.rs`; the merge is
`content/assets/src/layers.rs`. Courses and cars are content IDs (`gt2-laguna`, `gt4-niss0020`).

## Layout

```text
leagues/
  README.md
  course-groups.yaml     shared by all events
  car-tags.yaml          shared by all events
  <league>/
    league.yaml          id, name, physics
    values.yaml          as needed: what every event of the league takes
    discs.yaml           as needed: the disc events the league holds
    pages/
      NN-<page>/
        page.yaml        the page's name; as needed `values`: what every event of the page takes
        NN-<event>.yaml  one event
```

The leagues are `open`, `amateur`, `professional`, `master` and `endurance`: the game has pages for these five,
and a folder of another name is an error. So is any file the layout does not have. Every file starts with
`version: 1`.

## Order

`NN` is two digits and `-` (`01-`, `02-`, ...). The pages of a league are shown in the order of their folders'
numbers, the events of a page in the order of their files' numbers. The numbers need not be in a row: `10-`,
`20-`, `30-` leaves room to put one between. A number is part of no name and no ID. A page folder or an event
file without a number is an error, and so are two with the same number in one folder.

After its number a page's folder has any short name (lowercase letters, digits, `-`); the tab's word is the `name`
in its `page.yaml`. After its number an event's file is named as its `id` without `gtl-event-`:
`01-open-sunday.yaml` is `gtl-event-open-sunday`. An event's league and page are the folders it is in. Its `id`
stays written in the file, because saves and recordings name it; an ID is in the whole folder once.

To move an event to another page, move its file. To put it earlier or later, change its number.

## Values: how an event is put together

An event is three layers, merged in this order:

1. the league's `values.yaml`, if there is one;
2. the `values` of its page's `page.yaml`, if there are any;
3. the event's own file.

The merge has three rules and no expressions:

- **Maps merge key by key**, to any depth. `opponents: { grid: 2 }` in the event changes `grid` and keeps the
  `level` the league gives.
- **A list or a plain value replaces the earlier one whole.** `pays: [6000, 3000]` in the event is the whole
  list; lists are never joined.
- **`~` drops a value** an earlier layer gives, where the field may be left out (`title_bonus: ~`).

A layer can give any event field but `version`, `id` and `name`, which each event writes itself.

An event keeps its entry rules in the order the layers write them: the league's rules first, then the
page's, then the event's own. A rule the event changes keeps the place it has in the earlier layer.

An error names the file and the line that write the bad value. For a value from an earlier layer it also names
the layer and the event that read it:

```text
assets/leagues/open/values.yaml:8:9: grid 9: 2 to 6 (the league's values, read for
assets/leagues/open/pages/01-cups/01-open-sunday.yaml)
```

## league.yaml

| field | what |
|---|---|
| `version` | `1` |
| `id` | the league's word, the same as the folder's name |
| `name` | the name on the page |
| `physics` | the physics level its events run on: `classic`, `amateur`, `professional`, `master` |

All four are required, and the file has no other field.

## discs.yaml

Which events of the installed titles are in the league. Without the file the league holds none.

| field | what |
|---|---|
| `version` | `1`, required |
| `licenses` | license levels: `none`, `b`, `a`, `ic`, `ib`, `ia`, `s`, `is`, `r`; a level is in one league only |
| `events` | single events by content ID; each has an `id` (at most one `*` for any text) and a `reason` |
| `kinds` | kinds of event whatever their license: `endurance` |

`none` is for events that ask for no license. A kind decides before an event's ID does, and an ID before a license
level.

## page.yaml

| field | what |
|---|---|
| `version` | `1`, required |
| `name` | the tab's word, required; a name is in a league once |
| `values` | event fields every event of the page takes (see "Values") |

A page may have no events.

## values.yaml

`version: 1`, then any event fields (see "Values"). The league's events take them unless their page or their own
file says otherwise.

## An event's fields

The default is what the event has when no layer gives the field.

| field | what | default |
|---|---|---|
| `version` | `1` | required, in the event's file |
| `id` | `gtl-event-` and the file's name after its number, without `.yaml` | required, in the event's file |
| `name` | the name on the page | required, in the event's file |
| `format` | `single`, `series` or `endurance` | `single` |
| `entry` | the rules for the car as raced, fitted parts included (below) | any car |
| `stock` | the same rules for the car as bought | none |
| `opponents` | `level`, `pace_s`, `grid`, `apart` (below) | see below |
| `part_tier` | the place of the license whose graded parts a win may give, from 0 | no parts |
| `races` | the races in order (below) | required |
| `pays` | credits by place, 1st first | required |
| `title_bonus` | credits for winning a series | none |
| `prize` | `cars` (the first one installed is the prize) and `when` | no prize |
| `needs` | what must be installed for the event to be listed: `prize`, `wet` | nothing |
| `rivals_not` | a `tag` no opponent has when a race is on one of `courses` | none |
| `complete` | for `single`: `all_won`, `all_finished`, `any_won` | `all_won` |
| `points` | for `series`: points by place, 1st first | the game's own table |
| `series` | for `series`: `same_car`, `tuning_between`, `leave` (`resume`, `forfeit`) | `true`, `true`, `resume` |

`prize` `when` is `win` or `series_win`; left out, a series gives its prize for the title and any other event for
a win.

Formats:

- `single`: the races stand alone, in any order, and each pays on its own.
- `series`: the races in order with points by place; the standings pay `title_bonus` and the prize. Two races
  or more.
- `endurance`: one long race with tire wear and pit stops. Only this format has a race by `minutes`.

A race has `laps` (1 to 255) or `minutes` (1 to 1440), and `courses`: the wanted course first, then its
stand-ins. The race is on the first one installed. `stand_in_laps` gives a stand-in its own laps
(`stand_in_laps: { gt2-s_speed: 14 }`) when it is much shorter or longer than the wanted course.

`opponents`:

| field | what | default |
|---|---|---|
| `level` | the license level they drive at: `b`, `a`, `ic`, `ib`, `ia`, `s` | the weakest |
| `pace_s` | their fastest and slowest lap on the reference courses, in seconds: `[113, 124]` | any pace |
| `grid` | the cars on the grid, the player's too: 2 to 6 | `6` |
| `apart` | `true`: the player's own car is not drawn into the field | `true` |

## Entry rules

A car that breaks a rule is refused with the reason: which rule, and for parts which parts. The event never takes
parts off a car.

| field | value |
|---|---|
| `power_hp`, `torque_nm`, `weight_kg`, `hp_per_tonne` | `{ min: N, max: N }`, either one or both |
| `displacement_cc`, `length_mm`, `year` | the same |
| `drivetrain` | `FF`, `FR`, `MR`, `RR`, `4WD` |
| `aspiration` | `na`, `turbo`, `supercharger` |
| `car_kind` | `road`, `race`, `open` |
| `countries` | a list of ISO 3166 codes: `[JP, GB]` |
| `makers` | a list of maker ids (`assets/insert/makers.yaml`) |
| `tags` | car tags; the car has one of them at least. Each needs words in `car-tags.yaml`. |
| `not_tags` | car tags the car has none of |
| `cars` | the cars that may enter, by content ID |
| `tires` | tires the car must own: `dirt`, `snow` |
| `tires_max` | the best tires allowed: `normal`, `sports` |
| `tuning` | `none`, `normal`, `tuned`, `racing_modification`, `racing_car` |
| `parts` | a map from a part kind to `none`, the highest stage allowed (from 1), or `any` |

A part kind left out of `parts` is `any`. The kinds: `asc`, `brakes`, `brake_controller`, `clutch`, `computer`,
`displacement`, `engine_balance`, `flywheel`, `transmission`, `intercooler`, `weight_reduction`, `lsd`, `muffler`,
`na_tune`, `port_polish`, `driveshaft`, `racing_modification`, `suspension`, `tcs`, `tires`, `turbo`, `air_intake`,
`exhaust_manifold`, `camshafts`, `supercharger`, `final_drive`, `light_wheels`, `anti_roll_bars`, `ballast`, `wing`,
`underbody`, `rev_limiter`, `torque_camshafts`.

`stock` takes the same fields but `tires`, `tires_max`, `tuning` and `parts`: the car as bought has no parts.

## The shared files

- `course-groups.yaml`: `groups`, a map from `snow` and `wet` to their courses. An event that asks for snow tires
  and gets none of the `snow` courses asks for dirt tires; an event with `needs: [wet]` is listed only when a race
  of it is on a `wet` course.
- `car-tags.yaml`: `tags`, a list; each entry has `tags` (one tag, or several for an event that names all of them)
  and `words` (what those cars are called in an event's rules).

## Example

A league with one page and two events. `open/league.yaml`:

```yaml
version: 1
id: open
name: "Open League"
physics: classic
```

`open/values.yaml`, what every event of the league takes:

```yaml
version: 1
format: series
entry:
  car_kind: road
opponents:
  level: b
part_tier: 0
```

`open/discs.yaml`:

```yaml
version: 1
licenses: [none, b]
events:
  - id: "gt3-event-d*-0001"
    reason: "the set's first race"
```

`open/pages/01-cups/page.yaml`, with what every event of this page takes:

```yaml
version: 1
name: "Cups"
values:
  pays: [1500, 900, 600, 400, 300, 200]
  title_bonus: 5000
```

`open/pages/01-cups/01-open-sunday.yaml`:

```yaml
version: 1
id: gtl-event-open-sunday
name: "Sunday Cup"
entry:
  power_hp: { max: 150 }
opponents:
  pace_s: [113, 124]
races:
  - laps: 2
    courses: [gt4-mini, gt1-mini, gt2-short, gt3-deepforest]
  - laps: 2
    courses: [gt2-testline, gt4-highspeedring, gt1-testline, gt3-midfield]
prize:
  cars: [gt2-brmcn, gt3-mr0001, gt4-mini0003]
```

`open/pages/01-cups/02-open-clubman.yaml`, second on the page, with a level, a prize list and a bonus of its
own:

```yaml
version: 1
id: gtl-event-open-clubman
name: "Clubman Cup"
entry:
  power_hp: { max: 200 }
  parts: { turbo: none, muffler: 2 }
opponents:
  level: a
  pace_s: [106, 115]
races:
  - laps: 3
    courses: [gt4-tsukuba, gt2-short]
  - laps: 3
    courses: [gt3-trialmt, gt2-mountain]
pays: [2500, 1500, 1000, 700, 500, 300]
title_bonus: ~
prize:
  cars: [gt3-mr0001]
```

The Sunday Cup as the game gets it: a series for road cars of at most 150 hp (`car_kind` from the league, then
its own `power_hp`), opponents of level `b` with their pace, part tier 0, the page's `pays` and `title_bonus`.
The Clubman Cup has level `a` opponents, its own `pays`, and no title bonus.

## What the game does not use yet

The build reads and checks these, and the records hold them, but no race or page acts on them yet: `points`,
`complete`, `series`, and a `single` event with more than one race (the game does not list it).
