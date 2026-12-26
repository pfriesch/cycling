# Tornante UI

Tornante has one visual language. A rider glances at a small screen for under a
second, often in sunlight, while moving. So every screen follows the same rules:
black space instead of boxes, a few large numbers, and colour that always means
something. This document defines how screens look: type, colour, shapes,
geometry and motion. [UX flows](ux-flows.md) owns what the rider sees and
when: the order of screens, timing, sounds and what each button does. The
code that implements these rules lives in `apps/tornante-draw/src/chrome.rs`
(geometry, palette, shapes, status bar, toasts),
`apps/tornante-draw/src/canvas.rs` (a prepared screen of text runs and shapes)
and `packages/shell/src/rendering/font` (type).

Every screen uses it: Home, Sensors, the ride pages, the
paused screen, End ride, the brand
reveal, the power sheets and the charge shown while the device is off on USB
power. None draws in the 5 × 7 bitmap font.

## The kit and its looks

Kit screens are built from one small set of tiles, the kit
(`apps/tornante/src/compose/kit`), drawn in the look the rider chose. Every ride page,
Ride saved and the page settings are kit screens (see [Ride
pages](#ride-pages)); Home and the swipe-down sheet draw in the looks too
(see below). Other screens follow the rules in the rest of this document.

- **Looks are data.** `tornante-draw`'s `theme` holds one `Theme` of colours by role.
  `DARK` (night) is main's palette. `LIGHT` (day) writes every word and
  number black on white, and only bars, charts and zone or steepness fills
  carry colour. The red look, high contrast and the colour-blind palettes are
  built from these two (see [Looks](#looks)). `LAYOUT` holds the gaps, radii
  and faces that all looks share, so a screen solves to the same boxes in
  each. The look in force is `Runtime::style()`.
- **Tiles never name a value.** A kit tile reads its colours from
  `data.theme()` in `prepare`, by role or by `Tone`. It reads every gap,
  radius and face from `LAYOUT`.
- **Kit pages paint unmapped.** A screen that `ScreenId::themed` names
  fills the theme's background and paints its tiles without the light
  transform of `look.rs`. The map's ground, the radar strip, toasts and cues
  still paint through the transform until they are rebuilt.
- **A tile's setting byte names a spec.** Each kit tile has a spec table:
  an enum with one fixed id per entry, whose `spec()` says what the entry
  draws. A tree reads as data, for example `field(Field::Pwr)`. Each screen
  family owns a block of ids in each table, and two entries with one id do
  not compile.
- **Tiles in the kit.** `field` is a ride-grid cell: a capital title that
  carries the unit, with an optional symbol and zone tag, over 40 px
  tabular digits (34 px where a chart shares the page). Beside a radar a
  field drops its symbol, then its wide margins, before its digits shrink.
  `lead` is the band a page is about: the 78 px number filled by its zone or
  steepness in black ink, its title and zone over it and a second reading at
  its right. `strip` is a row of three small readings, which changes with
  the road. `top line` shows the ride's state as a dot (red recording, amber
  paused), the ride time, the clock, the satellite coloured by the fix and
  the battery glyph: a 19 × 10 pill with a nub, its outline in `sub` and its
  fill as full as the charge, in `text`, `warn` at 30% or less, `bad` under
  20% (with the red percentage left of it) and `good` while it charges, its
  fill climbing to full. Home draws the same glyph. `rule` is a 1 px line in
  the rule colour. `text` is one line of words or a metric, in sentence case
  where the face has lowercase. `item` is an Apple-Watch-style rounded button
  with a focus ring and an action. `bar` shows a workout step's target band:
  a wide track with the target range lit in its zone's colour over the middle
  half and the reading as a marker ringed in the background. `step` is a line
  of the workout step, `laps` the last laps as a table, `stat` a total on
  Ride saved, `pill` words over the map, and `picture` or `chart` the box a
  page's painter fills under the tiles. `kit::grid` lays out rows of cells
  with rules between them that line up. The kit's faces are under Type scale
  below.

### Ride pages

Each page leads with one number, and [UX flows](ux-flows.md#ride-pages) says
which pages there are and when each shows. All start with the 24-unit top
line. Beside a paired radar the body moves right of the strip.

| Page | Tree | From top to foot |
| --- | --- | --- |
| Ride | `ride_main.rs` | The lead: 3 s power in its zone with the ride's average, or speed without a saved power meter. Then two rows of two fields. |
| Lap | `ride_lap.rs` | The lead: this lap's average with the difference to the last lap. Lap time and distance, then the laps before it. |
| Climb | `ride_climb.rs` | The lead: the grade in its steepness colour with the grade over the next 500 m. Power and heart rate, a strip about the climb, the profile. |
| Climb map | `ride_climb_map.rs` | The map over the climb's profile, a strip in the steepness colour, then power and heart rate. |
| Map | `ride_map.rs` | The map, then power and heart rate, then speed and the distance to go on one line. |
| Workout | `ride_workout.rs` | The step and its target, the 3 s reading, the target band, time left and heart rate, the next step, the whole workout. |

Under a radar's track stands the nearest vehicle's distance in metres, red
once it is close.

The page settings (`compose/builtin/setup.rs`) are a list of `item`-shaped
rows. Edit Ride draws the Ride page's own tree with example readings and a
3 px ring round the field to change, so what the rider picks is what the page
shows.

The glance strip (`compose/kit/glance.rs`) is a 23-unit line at the foot of
every ride page, for a rider who turns it on: speed, heart rate, power and,
with a radar paired, the metres to the nearest vehicle or CLEAR. It is no
tile. The page's tree is solved in the room above it, so a page the rider
laid out takes it too, and a page with no room for it goes without. Climb map
drops its power and heart row, which the strip shows. Each cell is as wide as
its widest reading, so no number moves its neighbours; beside a radar's cell
speed goes without its unit. The strip keeps its readings outside the page's
canvas, which a page may fill, and lays them out as it paints. Toasts and the
radar's column end above it.

### Home and the swipe-down sheet

Home is a watch face (`compose/builtin/home.rs`, tiles in
`compose/tiles/home.rs`, ids 107–110). The battery glyph sits top right,
then the date (`Tuesday 24 Nov`) in `HEADING` and `sub` and the time in the
64 px clock face. Under them, one status widget: GPS and the first three
saved sensors by name, each after a dot: green when live, amber while not yet
or with a low battery, red with a critical one. The start
is at the bottom. With a workout planned for today, its card comes first: a
zone 4 fill in black ink with a play disc, the name, `Today's workout ·
1:04` and a strip of its steps, each as wide as it is long, as tall as it is
hard and in its power zone's colour. "Just ride" sits under it. With nothing
planned, one big Ride button. Home opens on the card or on Ride every time,
with a ring 2 px outside it; MOVE steps to "Just ride", the widget and then the route,
and ACT or a tap runs what has the focus. The card starts the workout, and
Ride and "Just ride" start a ride with none, though one stays planned.
Over the start, the route row names the route loaded, or offers to choose one,
and opens [the routes](ux-flows.md#course).
There is no Ready page and no fix to wait for. Rolling off on Home starts
nothing. BACK asks to turn off, and a refused turn-off shows as a toast.

The swipe-down sheet (`compose/tiles/sheet.rs`) paints its card in the
look's own colours over the dimmed screen. It shows the brightness bar, lit
in `info` up to the level over a `raised` track, with a small sun and a big
one in `text`, so both read in either look, the Sensors row with each sensor's live dot and a
chevron, the Day/Night tile, which names the look in force, and three rows of
two: Route opens the routes, on a ride too, and Phone the phone, dim while a
ride records; Rides opens the ride history, and Settings the
[settings](ux-flows.md#settings); Bell opens the bells to ring, on a ride
too, and By ear is a switch that names its state
([By ear](ux-flows.md#by-ear)). While the backlight follows the light the
bar says Auto. With large targets the tiles grow to fill the panel; with
buttons only a ring shows the tile ACT runs.

The Rides screen lists the newest kept rides, one row per ride: local
weekday, date and month, distance to a tenth of a kilometre, and moving
time. MOVE or ACT selects the next ride and shows its ride number, average
heart rate and average cadence; BACK returns to Home. It says `No rides yet`
when the history is empty.

Swiping left on Home opens the Bikes screen: five rows with the wheel
size and saved-sensor count, the active profile marked with `*`. MOVE or
ACT stores the current profile and switches to the next one, applying its
sensors, wheel and gearing; BACK returns to Home.

Swiping right on Home opens the Battery screen, the bike computer's own
battery in the sensor pages' kit look: a `nav header` titled Battery with the
back chevron and clock, the large battery graphic beside its charge (green
while charging) over a centred line: `10:05 h left`, `Charging`, or `Time
left not known yet`; a three-row facts card: `Full charge lasts` `15:00 h`,
`Health` `about 100%` (or `after 3 rides`) and `Full charges` `1.2`; then one
session of the log over its detail. MOVE or ACT steps to an older session;
BACK, or a tap on the header, returns where it opened: Home after the swipe,
or This device's row on SENSORS.

## Principles

1. **Black is the layout.** There are no boxes, grid lines or dividers. Space
   groups things. Cards exist only where something can be focused or tapped.
2. **One reading per glance.** Each page has one hero number. Everything else is
   at least one size step smaller.
3. **Colour carries meaning.** A value is drawn in its metric's colour, a state
   in its state colour, and anything else is white or grey. If a colour means
   nothing, use grey.
4. **Words are small capitals.** Labels and units are short upper-case captions
   placed beside or above the number they qualify, never inside a frame.
5. **Edges are soft.** Text, discs, pills and cards are anti-aliased against
   what lies behind them.

## How screens scale

Every pixel position, size and face height in this document is the value at
scale 1, on the C606's 240 × 320 panel. Other panels lay out from the same
rules at a scale step:

- The step is the smaller of the panel's width over 240 and its height over
  320, rounded down to a quarter and capped at 3/2. A panel under 3/4 cannot
  lay out. Faces and icons are generated only for the steps some device or
  simulator model uses, today 3/4 and 1, so a device whose panel lands on
  another step does not build until faces are generated for that step.
- A layout's lengths are units, which the step multiplies, rounded half up.
  A line of text takes the height of that step's own face.
- A step's face is drawn at the scaled size and advances by the scaled scale-1
  advance, both rounded down, so a line of text at a step is never wider than
  its scale-1 width scaled. A glyph whose ink fills its scale-1 advance keeps
  the one column more it needs, so letters never touch where they do not at
  scale 1. At a step, digits share the widest digit's advance.
- A screen splits a box into rows or columns: fixed units, the height of a
  face's line or capitals, and shares of what is left. A panel taller or wider
  than its step gives the extra space to the shares, so readings keep their
  size and gain room around them: the space over Home's start and the map
  grow, and lists show more cards.
- Every screen lays out from the panel and draws at the panel's size. Each
  device's build lays the screens out once for its panel, into one static
  layout, so a screen that does not fit a panel a device declares fails that
  device's build. `apps/tornante-draw/src/lib.rs` holds that layout and
  `apps/tornante-draw/src/scaled.rs` the steps.
- Shapes drawn at a fixed pixel size (the status bar's battery, bolt and dots,
  the gauges' rounded ends, a cue's disc and icon) keep that size at every
  step. Only where they sit scales.
- Touch is hit-tested in panel pixels against the same boxes the screen
  drew.
- A device names its panel in its `device.toml` under `devices/`, and
  `tornante-draw`'s build script generates the list of panels a build lays out for,
  `tornante_draw::limits`.

## Type scale

The typeface is Nunito (SIL Open Font License, `packages/shell/fonts/OFL.txt`).
Its rounded terminals are what makes the numerals read as Tornante. Glyphs are
rasterized ahead of time into 4-bit coverage, with tabular digits so values do
not jitter as they change.

| Face | Nunito | Height | Use |
| --- | --- | --- | --- |
| `CAPTION` | 800, 14 px | 15 px, caps 11 | Units, labels, the status bar, chart annotations |
| `BODY` | 800, 18 px | 19 px, caps 14 | Card titles, toasts, sensor names, the clock |
| `TITLE` | 900, 34 px | 37 px, caps 26 | One headline per screen (RIDE, SENSORS) |
| `VALUE` | 700, 34 px | 29 px, digits 26 | Secondary readings: elapsed time, cadence, distance, grade |
| `LARGE` | 700, 50 px | 42 px, digits 37 | Primary readings beside others: power, heart rate |
| `HERO` | 700, 78 px | digits only | The one reading a page is about: speed on the main page of a ride without a course |

The course sign, the arrived totals and the map's footer have faces of their
own, each at the size and weight the mockups in `docs/design/course-navigation`
draw and holding only the characters it shows: `SIGN_50`, `SIGN_32`,
`SIGN_27`, `SIGN_20`, `SIGN_18`, `SIGN_14` and `SIGN_13` (Nunito 900) for the
sign, `TOTAL_60`, `TOTAL_30` (700) and `TOTAL_11` (900) for the totals, and
`FOOT_20` (700) for the distance in the map's footer. See Course sign below.

The kit has its own faces. `NOTE` (700, 15 px), `LABEL` (800, 17 px) and
`HEADING` (800, 21 px) hold printable ASCII, lowercase included, for
sentence-case subtitles and list labels, list values and button labels, and
a phone-style screen's title. `TAG` (800, 13 px, capitals) is for ride-page
field titles, zone tags and the top line's battery. `DIGITS_40`, `DIGITS_26`
and `DIGITS_17` (700) hold the value characters for ride-grid digits, the %
beside them and mid-size values, and the top line's elapsed time. A face
without lowercase draws a lowercase letter as its capital. `TAG`, `NOTE`,
`LABEL` and `HEADING` draw a middle dot in the caret's slot, and
`Face::glyph` reads a UTF-8 "·" there, so text writes "·" as it is; no
screen writes a caret.

`VALUE`, `LARGE` and `HERO` hold only ` +-./0123456789:%`. Units are a
`CAPTION` in `SECONDARY`, bottom-aligned with the number and 6 px to its
right. A missing reading shows `--` in the value's face and colour.

The 17 faces are listed in `packages/shell/fonts/generate.py`. To change a
face, edit that list and run `uv run packages/shell/fonts/generate.py` in
`nix develop .#python`, which
rewrites `packages/shell/src/rendering/font/faces.rs`, then
`uv run packages/shell/fonts/generate.py --scale 0.75`, which rewrites
`packages/shell/src/rendering/font/faces_0_75.rs` with every face at the 3/4
step. Every face costs flash at each step it is generated for.

## Palette

Screens paint on `BLACK`. The light look (see Light below) maps each colour
as it is painted, so `BLACK` shows white; no screen paints a second palette.

| Name | Meaning |
| --- | --- |
| `WHITE` | Primary text and neutral values (distance, time, clock) |
| `SECONDARY` | Labels, units, secondary text |
| `MUTED` | Unfocused titles |
| `TERTIARY` | Unlit dots, unlit gauge segments, chart baselines, "no data" |
| `CARD` | A card's fill |
| `RAISED` | A focused card's fill, buttons, toasts |
| `ACCENT` | Focus rings and information |
| `GREEN` | Live, good, fixed, go |
| `AMBER` | Attention: paused, low, needs a check, an armed press |
| `RED` | Recording, danger, failure |

### Night

At night Tornante keeps the same palette. A dimmer palette would make the panel
darker still but would also shrink the gap between `WHITE` readings and `SECONDARY` labels, and
between `AMBER` and `RED` alerts and everything else, so it is not used:
alerts keep their full contrast at night.

### Brightness

`OPTION BRIGHTNESS` sets a fixed brightness, 10 to 100% in steps of 10; 100%
is the default. Dimming after inactivity keeps its own level on top of it.

`OPTION AUTO_BRIGHTNESS ON` lets the backlight follow the light sensor
(`packages/shell/src/backlight.rs`). It moves in small steps after a change
has held, so trees and passing lamps do not make it pump. A sudden dark after
daylight is a tunnel: after 1.2 s the backlight falls to 40%, which still
reads from a bright road, and daylight at the far end brings it back within a
second. A dark that lasts 3 minutes is night. Without a reading the rider's
own level stays. The thresholds between bright and dark are provisional: no
daylight reading of the C606's sensor is known yet.

### Light

DAY is the light look.

The light look is derived from the one palette, applied to each colour as it
is painted. A screen paints through a row that carries the look, and the row
maps each palette colour once as it paints it. A colour as shown has a type
of its own, so a colour mapped twice or never does not compile. An
anti-aliased edge blends colours already mapped, so it ramps between the two
colours shown. The mapping, in `apps/tornante-draw/src/look.rs`, inverts
luminance and keeps hue: `Y = (2r + 5g + b) / 8`, then each channel moves
by `255 - 2Y` and is clamped. Greys swap ends (`BLACK` becomes white,
`WHITE` becomes black). Bright colours such as `POWER` and `SPEED` turn
dark enough to read on white. Mid-bright colours such as `RED`, `HEART` and
`ACCENT` barely move under the inversion, so a saturated colour is also
pulled down towards a luma of 90, about 4:1 against white, in proportion to
its chroma. Greys keep the plain inversion. The brand frame at power on and
the power sheets take the look too. In dark mode the row maps nothing.

### Looks

`tornante-draw`'s `theme::Style` names a look: a base (Night, Day or Red), high
contrast or not, and a palette. `theme()` and `look::look()` give it its
colours, so kit pages and the pages painted through the transform agree.

- `OPTION THEME` takes NIGHT (the default), DAY, RED, AUTO or AUTO_RED. AUTO is
  Day in daylight and Night in a tunnel and in the dark; AUTO_RED turns Red
  once the dark lasts.
- **Red** uses the red channel alone, which spares night vision. Zones and
  alerts differ by brightness, and their numbers and words say which.
- `OPTION CONTRAST ON` puts every word at 7:1 or more on its ground, removes
  the greys and strengthens rules and rings.
- `OPTION COLORS` takes STANDARD, RED_GREEN (for protanopia and deuteranopia)
  or BLUE_YELLOW (for tritanopia). These recolour zones, metrics and good,
  warning and bad. Tests simulate each deficiency and hold neighbouring zones
  and the three states apart.

### Metric colours

A metric's number always uses its own colour, on every page and in every chart.

| Metric | Colour |
| --- | --- |
| Speed | `SPEED` (sky blue) |
| Power | `POWER` (yellow) |
| Heart rate | `HEART` (pink-red) |
| Cadence | `CADENCE` (= `GREEN`) |
| Grade, elevation | `GRADE` (= `AMBER`) |
| Time, distance, laps | `WHITE` |

### Zone colours

`ZONES` is one ramp shared by power zones, heart-rate zones and climb
steepness: grey, blue, green, yellow, orange, red, purple (Z1 to Z7).
Without a profile or a reading the zone colour is `TERTIARY`. Heart rate uses
Z1 to Z5 of the same ramp.

With Zone blend on (`OPTION ZONE_BLEND ON`, off by default), every power and
heart-rate field, the Lap page's lead and the glance strip's two cells are
filled with `Theme::blend` in black ink. Its colours follow
the order of Apple's system colours at the panel's full strength: blue, cyan,
green, yellow, orange, red, purple.
Each is pure in the middle of its power zone, and between two middles the fill
moves with the reading, so it never steps at a zone's edge. Heart rate's five
zones are blue, cyan, green, orange and red. A field that names its zone
still does, in black. High contrast takes Apple's increased-contrast colours, the
colour-blind palettes blend their own zone colours, and Red stays one red.
Bars, charts, the Workout page and steepness keep their steps.

Climb steepness uses the ramp from blue up, on the climb page's profile:

| Band | Colour |
| --- | --- |
| Descent, below -1.5% | `ZONES[1]` (blue) |
| Easy, -1.5% to 3% | `ZONES[2]` (green) |
| Moderate, 3–6% | `ZONES[3]` (yellow) |
| Steep, 6–9% | `ZONES[4]` (orange) |
| Hard, 9–12% | `ZONES[5]` (red) |
| Severe, 12% and more | `ZONES[6]` (purple) |

Each band starts at its lower bound and runs to the next band's. Along a
profile, a steeper grade takes its band at once, and a band drops back only
once the grade is 0.5% below where the band starts, so a steady grade on a
boundary keeps one colour.

## Shapes

| Shape | Rule |
| --- | --- |
| Card | Radius 18, `CARD` fill. When focused, `RAISED` fill with a 3 px `ACCENT` ring. |
| Small card or button | Radius 12, otherwise the same as a card |
| Pill (toasts, chips) | Radius = half its height |
| Gauge segment | 5 px tall, 3 px gaps, radius 2 |
| Dot | 6 px page dots; an 8 px tone dot in toasts |
| Icons | Anti-aliased, in one colour, blended over what lies behind like text. A sensor's icon takes its metric's colour where it names a saved sensor (`HEART`, `POWER`, `SPEED` for speed and speed/cadence, `CADENCE`) and `WHITE` for any other; Home's widget and the sheet draw a live one in its metric colour and one not yet live in `SECONDARY`, each with a status dot at the top-right, and NEARBY draws the sensors it lists in `SECONDARY`. The SVGs in `apps/tornante-draw/icons` are the source; see Icons below. |
| Ring | An arc of a ring with round ends, running clockwise from 12 o'clock. Tornante's one shape for progress, charge and time left: the brand mark, the turn-off countdown, the charge and the power symbol. A ring that shows a share stands on a 25% track of its own colour. |
| Trace | An anti-aliased polyline about 1.35 px wide through up to 64 points of a route's outline, north up and aspect kept, with each pixel blended once at its highest segment coverage; a disc about 4 px across in `GOOD` marks its start over the line. Painted over its card and under text; a cover hides it. |

Shapes are anti-aliased coverage, blended over what lies behind them and
painted one display row at a time. Never draw a 1 px outline as decoration.

### Button cues

A screen that asks for a decision points at the buttons that answer it with a
cue: a quarter disc of radius 42 in the panel corner nearest the button, with
an icon and no words. The disc's colour says what the button does, so the cue
reads at a glance.

Each button in a device's `device.toml` names the side of the panel it sits
beside (`edge`: left, right, top or bottom) and how far along that side
(`at`, in thousandths from the side's top or left end). A cue takes the
corner at the nearer end of its button's side. A cue beside the middle of a
side is not designed yet, so a button with a role belongs outside the middle
third of its side (`at` 334 to 666). On the C606, BACK's cue
sits top left, MOVE's bottom left and ACT's bottom right. A device on which
two roles' buttons are nearest the same corner does not build.

| Icon | Disc | Meaning |
| --- | --- | --- |
| Play | `GREEN`, black icon | Start or resume (ACT) |
| Check | `GREEN`, black icon | Yes, or Done (ACT) |
| Stop | `RAISED`, white icon | End the ride: asks first (BACK) |
| Back | `RAISED`, white icon | No, go back (BACK) |
| Trash | `RED`, white icon | Throw a ride away or forget a sensor: beside MOVE it asks first, beside ACT it answers (or asks, on a sensor's page) |
| Target | `GREEN`, black icon | Zero a power meter or check a speed sensor's wheel (ACT) |

END RIDE? uses two of them at once: Back and Check. A boot's
FORMAT STORAGE? ([volumes](mmc-volumes.md#format)) puts Trash beside ACT.
A screen with a cue in a top corner shows without the status bar, which
would cut the cue. On the C606 that is every screen with a back cue: the
paused screen, END RIDE?, LOSE n UNSAVED RIDES?,
FORMAT STORAGE? and a sensor's pages. The
layout check fails any frame that draws a cue under the status bar.

Only the paused screen, End ride, LOSE n UNSAVED RIDES?,
FORMAT STORAGE? and a sensor's pages
(its detail and FORGET SENSOR?) show cues. Ride pages
never do: their buttons keep fixed roles. Content stays clear of the
corners the screen's own cues take on that device, wherever the buttons put
them. The layout check fails any frame that draws text or a shape under one
of its cues, and a test lays every cue screen out for buttons mirrored from
the C606's.

## Cells

The climb page (the map page draws instead) lists readings in cells: a `CAPTION` in
`SECONDARY` over its value in `VALUE`, in the metric's colour. Cells sit in two
columns from the body's 10 px margin, 48 px apart, so each caption has 7 clear
rows above it, and keep 8 px between the columns. A page that
cannot fit its readings at that rhythm shows fewer of them: space over
density. A value that does not fit its column steps down to
`BODY` on the same baseline. Captions are short enough for a column:
`DIST KM`, `AVG W`, `LAP BPM`, `KM/H DIFF`. A previous lap is named by its
number, `LAP 4`, as its toast named it.

A difference carries its sign: `GREEN` with "+" for a gain, `SECONDARY` with
"-" for a loss or no change. An easier lap is not a failure, so it is never
`RED`; red stays for warnings.

## Icons

Sensor icons are drawn on a 24-unit square with round caps and 2.4-unit
strokes, one SVG each in `apps/tornante-draw/icons`. To change one, edit its SVG and
run `uv run apps/tornante-draw/icons/generate.py` in `nix develop .#python`, which rewrites
`apps/tornante-draw/src/icons/art.rs`. The script renders each whole icon at
every size a screen draws it, 22 px (Home and the sensor lists), 26 px (a
sensor's page) and 34 px, plus the 18 px refresh and plus marks and the
28 px replacement arrow, into 4-bit coverage cropped to the ink, about 7.8 KB
in all. It stops if two parts that do not touch in the drawing come within a
pixel of each other at any size; `--zoom DIR` writes 8x sheets to review.

## Sensors

The sensor screens are kit pages in both looks (`ScreenId::themed`). Every
page but FORGET? opens with one `nav header`: the back chevron in `sub`, the
page's title in `HEADING` (Sensors, Nearby, Battery or the sensor's long name)
and the clock on the right in the top line's face. A tap on it goes back.
FORGET? is a question, phone style, like the other confirmations.

One charge helper decides what every page shows: a percentage (under 20 in
`bad`, 30 or less in `warn`, else `text`), a sensor's level word (`New`,
`Good` and `OK` in `text`, `Low` in `warn`, `Critical` in `bad`), or unknown
(`--` in `sub`). A charge last reported by a sensor that is not live now is
drawn in `sub`. Time left reads as hours (`42 h left`), hours and minutes
under 10 h (`3:20 h left`), or minutes under 1 h (`45 min left`). A Di2's
time left is an estimate from observed riding drain and is absent until
enough was seen; its percentage and learned drain are kept in `shift.dat`.

- SENSORS lists the bike computer first, then the saved sensors, then ADD
  SENSOR. The first row is This device, with a generic sensor icon, its charge
  in the right column and its time left, and `Charging` in `good` while it
  charges; ACT or a tap opens the Battery page, and BACK there returns to
  SENSORS with this row focused. Opening SENSORS focuses the first saved
  sensor, not This device. Each row (`space.item` high) has its icon in its
  metric's tone, the name in `LABEL` over a `NOTE` line with the state in its
  tone and, while live, the live reading in its metric's tone after `·`
  (`Live · 212 W`, or `Live · 2-7` for a groupset). At the right, on the
  name's baseline, a small battery glyph (one `Split` body of fill over the
  `off` track and a nub `Bar`) and the charge in its tone; under it, on the
  state's baseline, the time left in `sub`. A percentage fills the glyph
  continuously, a level fills it by its word (New 100%, Good 80%, OK 60%, Low
  40%, Critical 20%), and a charging device's fill is `good`. Unknown charge
  draws `--` in `sub` with no fill. Where the lines do not fit they give way
  in this order: `New · `, the time left, then the reading; the state and the
  charge never do. A Di2 is named `Di2` in a row and `Di2 groupset` at the
  top of its page; Shifting stays `Shifting`. Two saved sensors of one kind
  take their maker's name. Add sensor, in `good` with a plus, is the last row
  and opens NEARBY. A save or radio problem takes the title's place in
  `warn`, and the clock's room.
- NEARBY is the only page that searches: it asks for a search as it opens,
  and leaving it stops the search. A `TAG` line under its header says how
  the search goes behind a dot (SEARCHING in `info`, or a problem in
  `warn`); a tap on it searches again. Its right end says WAKE A SENSOR
  until the search added one, then how many, such as 2 ADDED in `good`.
  Found sensors are listed strongest signal first with signal bars; each
  sensor added folds into a short row at the top that says Live with a
  check. The hint under the list says what to do next.
- Both lists are plain focus lists (`compose::tiles::sensor_list`): MOVE
  steps the focus, a tap selects, and the rows start at the first that
  lets the focused one show whole, at most five at once.
- A sensor's page shows a large battery graphic (about 84 × 40 units,
  rounded, with a nub) beside its charge: a percentage in `DIGITS_40` with
  the `%` in a smaller face, filling the graphic continuously in its tone; a
  level word in `HEADING`, lighting whole segments of five (Critical 1, Low
  2, OK 3, Good 4, New 5); or an empty graphic and `--`. Below it one centred
  line: `42 h of riding left` in `LABEL` for a groupset live with an
  estimate; otherwise in `NOTE` and `sub`, `Time left not known yet` (a live
  groupset without one), `Reports a level, not time left` (level only), `No
  battery report yet` (unknown), or for a groupset not live, `42 h left,
  seen 3 Dec` when both its estimate and report day are known, `Last known 3
  Dec` with the day only, or `Last known level`; a level not live says `Last
  known level`. Under it a
  card of three dense rows (`kit::facts::draw_card`): Status with the state
  in its tone (or the zeroing or wheel note, as now), the live value
  (`Power 212 W`, `Heart rate 142 bpm`, `Cadence`, `Speed`, `Gear 2 - 7`, or
  `Maker` for other kinds), and ID with `1234 · ANT+`, or `1234 · 2.9 V`
  when a voltage was reported. Forget sits over MOVE and, on a power meter,
  Zero over ACT, on a speed sensor, Spin; on any other sensor Forget takes
  the whole row. FORGET? asks with a trash disc, says which sensor, and puts
  Back over MOVE and Forget over ACT. Each button is the kit's `item`, whose
  chevron is in `sub` as the header's is; a tap on one acts as its key.

## Spacing and chrome

A screen's boxes come from its tree. The chrome over them, at scale 1:

| Chrome | Rows | Notes |
| --- | --- | --- |
| `chrome::status_bar` | 0–21 | Ride mark (red dot and REC, or amber bars and PAUSED), page dots, then GPS, battery and clock on the right. No divider. A tree with a status tile places the bar itself. |
| `chrome::content` | 24–319 | Below the bar and the black under it. |
| `chrome::toast_band` | 280–319 | The toast pill sits at 282–311. Trees keep their least important reading, or nothing, here. |

The screen margin is 10 px. Text inside a card is inset 16 px. Cards are 8 px
apart.

Nothing is placed at a fixed x without a width budget. Text that can grow
(readings, clocks, summaries) is fitted to its box: Tornante measures it, takes
the largest face from a short list that fits, and keeps its baseline.
If the smallest face still does not fit, drop the least important neighbour,
such as a caption, before cutting text. Each restyled screen has a sweep test
with extreme values: 120.0 km/h, 1999 W, 220 bpm, 180 rpm, 1000 km, 99:59:59
and full sensor lists. The test asserts that no two glyph runs overlap, that
nothing leaves its region and that every reading shows whole.

On ride pages, the radar strip takes the left 28 px only while a radar is
paired. Otherwise the body shifts 14 px to stay centred. The strip's track
ends above the toast band, so a toast never hides a radar target.

## Status bar and toasts

The status bar is the only chrome that is always on screen. It shows only state
the rider may need at any moment:

- whether a ride is recording, paused, or paused by auto-pause (amber bars
  and AUTO) while the rider looks at ride pages during a pause;
- which page is showing;
- GPS: grey while searching, green when fixed;
- battery: an icon filled to the charge, white, amber at 30% or less; below
  20% a red percentage replaces the icon, unless page dots need its room. On USB power a green bolt sits
  left of the icon, which stays even when low, and its green fill climbs
  from the charge to full in four steps, one per frame, then starts again;
- the clock.

Items are laid out with measured widths, in priority order: the ride mark,
the clock, the battery, then the page dots and GPS. The ride mark drops its
word (REC, PAUSED, AUTO) where the word would reach the clock. Page dots
close up from an 11 px to an 8 px and then a 7 px pitch. If they still do
not fit, GPS gives way to them, then a low percentage to its red icon,
and only then are they dropped. Any other
item that does not fit is left out. Items never overlap. While recording,
every combination fits.

Messages appear as toasts: a `RAISED` pill with a tone dot and `BODY` text,
centred over the bottom of the content.

| Tone | Dot | Used for |
| --- | --- | --- |
| `Good` | Green | Recording, resumed |
| `Info` | Blue | Laps, recovery, neutral news |
| `Warn` | Amber | Low storage, rides falling back to internal flash |
| `Alert` | Red | Storage failures |

Only one toast shows at a time. From highest priority to lowest:

1. The lap just taken.
2. An automatic resume (AUTO RESUME), shown briefly.
3. Transient announcements, shown for 2 s: RECORDING, RESUMED, RIDE SAVED
   (when a ride ends away from RIDE SAVED), RIDE RECOVERED. A pause has no
   toast: the paused screen says it. Battery news shows for 4 s, on any
   page: CHARGING 64% (`Good`) when USB power arrives, LOW BATTERY 20% (`Warn`) as the charge falls to
   20%, and CHARGE SOON 10% (`Alert`) at 10% and again at 5%. Each level is
   announced once per discharge; charging re-arms them. A device switched on
   already low says so only in its status bar. Ride alerts, chosen with
   `OPTION`, show here on ride pages, each with its cue
   ([sounds](ux-flows.md#sounds)): a limit broken for 10 s, HR HIGH 172, HR
   LOW 95, POWER HIGH 400W, POWER LOW 120W or CADENCE LOW 60, is `Warn` and
   repeats every 2 min while it lasts. EAT AND DRINK (`Info`) comes every
   chosen interval of ride time. ALL CLEAR (`Good`) follows 2 s after the
   last vehicle behind passed; the radar's beeps for vehicles have no toast.
   All are off by default except ALL CLEAR. Once per ride, BATTERY 40 MIN
   LEFT or BATTERY 2 H LEFT (`Warn`; hours and minutes round down) shows
   when the estimated time left has stayed for 5 min under 1.25 times the
   longer of one hour and the workout time still to ride. The estimate needs 6 points over 40 min,
   takes the worse of the 3 h median and the last 45 min, is cut by 30% under
   40% charge, and is silent when unknown, stale or above 95%. It restarts on
   charging, a rise of 2 steps that holds or a fall of over 20 points; a one
   point flicker is ignored and a smaller fall counts as one moment. A battery
   level toast keeps it back for 30 s. The [ride helpers](ux-flows.md#ride-helpers)
   say CLIMB 84M 820M/H, DESCENT 120M, SUNSET IN 60 MIN and LAST LIGHT IN 30
   MIN (`Info`), WEATHER CHANGING, STORM RISK, DARK BEFORE FINISH and BEHIND
   THE PACER (`Warn`), and AHEAD OF THE PACER (`Good`); each waits up to a
   minute for its turn. The battery estimate's toast rarely shows without a ride or an
   hour of use behind it, since nothing is stored between boots. Limits
   and reminders keep 3 s apart; the radar's beeps never wait.
4. On ride pages only, sticky storage faults: STORAGE ERROR, then STORAGE
   FULL, WRITE FAILED, STORAGE NOT READY. A storage write failure is never
   hidden: the only one item 5 may replace is the bulk failure that moved
   the ride to internal flash. Any later failure shows here.
5. Sticky low storage: under one hour left, the toast shows `REC 42M LEFT`.
   Otherwise, while bulk media cannot take rides and the ride page shows an
   internal ride, a `Warn` toast names it: READY INT, RECORDING INT, PAUSED
   INT, AUTO PAUSED INT, SAVED INT or RECOVERED INT. After a recovery, RIDE
   RECOVERED stays until recording resumes.
6. Auto-pause: AUTO PAUSED stays while the rider looks at ride pages during
   an automatic pause (the paused screen names it itself; [UX
   flows](ux-flows.md#paused) says which screen a pause opens on). A
   ride recording without wheel or GPS speed shows AUTO PAUSE OFF for its first 8 s
   of active time, not for the whole ride.

There are no bottom button labels. Each button has a fixed role, so the screen
does not need to explain them; where a screen asks a question, a button cue
points at the answer.

## Course sign

While a course is loaded, one sign tells the rider the next turn, in one of
three forms; [UX flows](ux-flows.md#course) says when each form shows and
what it says. Its geometry is the mockups' in
`docs/design/course-navigation`, laid out from their fractional positions
at the panel's scale step. Every fill takes white ink, digits and units alike,
and the sign paints without the light look, so it is the same in both
looks. Its digits jump to each new distance: 10 m steps under 1 km, then
0.1 km, then whole km.

| Form | Where | Box | Content |
| --- | --- | --- | --- |
| Banner | Every ride page but the maps | 33 rows under the top line, full width, square corners. It covers the lead's title, never its number. | The glyph and the distance with its unit on one line; off course TURN BACK after it (BACK where that does not fit); arrived ARRIVED; turn around TURN AROUND |
| Chip | Main, at rest | `RAISED` where the main page's tree places it, under the time; 28 tall, radius 8, as wide as its text; the glyph on a 28 × 28 turn-fill square | The distance in `SIGN_20`, its unit in `SIGN_13` `MUTED` |
| Badge | The maps | At (8, 33), 60 tall, radius 12, as wide as its text | The glyph, then the distance; off course TURN BACK under it, turn around TURN over AROUND |

Fills are `#0a6fe0` for a turn, `#d67400` off course and turn around, and
`#1b9a45` arrived. A
unit sits 4 px after its digits' ink, and a fitted chip or badge ends 8.25 px
past its furthest ink, both in the mockups' fractional pixels; tests lock the
widths the mockups draw. With a radar paired the banner starts at x 28 and its
contents move 14 px right, as a data page's body does.

## Charts

Charts follow the same rules as the rest of the screen. Tornante charts have no
axes, ticks, gridlines, legends or frames.

- **Baseline.** At most one 1 px `TERTIARY` baseline, and only when the zero
  matters (an elevation profile). Bars stand on black.
- **Colour encodes the category, height or length the quantity.** Use
  `ZONES` for zones and steepness, and the metric colour for a single metric.
  Never use a gradient that means nothing.
- **Past and future.** What has happened is drawn in full colour. What is
  ahead, or is only a reference, is drawn in that colour at 25% over black,
  or in `TERTIARY` when no colour applies.
- **Now.** The current position is a 6 px `WHITE` disc, or a `WHITE` bar,
  never a line across the chart.
- **Labels.** `CAPTION` text only at the ends (start, top, now, best), in
  `SECONDARY`. The one number the chart is about goes above it in `VALUE`
  in its metric colour.
- **Geometry.** Bars are 5 px (inline) or 8 px (standalone) thick with radius 2
  and 2–3 px black gaps. Areas are filled solid with no outline. Charts span
  the content width minus the 10 px margins.

Applied to the cycling-specific charts:

| Chart | Design |
| --- | --- |
| Zone gauge (main page) | One segment per zone, 5 px. Zones below the current one are lit in their colours. The current zone fills left to right as the reading moves through it. Zones above are `TERTIARY`. The zone chip (`Z4`) beside the reading is `BODY` in the zone colour, `Z-` without a zone. |
| Elevation profile (climb) | A solid area per column in the look's zone colour for the steepness of that column's grade, under a 2 px outline in the look's text colour, with a 10 px disc for the rider in the text colour on a 2 px ring of the background. The road behind the rider mixes its colour half way to the background ([UX flows](ux-flows.md#climb) says which stretch the profile spans). |
| Workout (workout page) | One bar per played step across the chart's box inside its gutters, with a 1 px gap. Its width is proportional to the step's planned time (distance and open steps get an estimate), its height to the target's intensity, scaled so the hardest step nearly fills the chart. A ramp is one stair per stage, up to the first stage at 150% of FTP (and always the stage on now), with width in proportion to its minutes and each stair's height and zone colour from its watts. The colour is the theme's zone colour of the target's middle, Z3's for cadence and the unlit colour without a target. Steps already ridden keep a third of their colour over the background; the step on now and those ahead are full colour. A 2 px line in the text colour runs the chart's height where the ride is now. |
| Target band (main page) | During a workout, a 2 px `WHITE` bar under the power or heart gauge spans the step's target. |
| Track (map) | See [Map page](#map-page) below. |

The time-in-zone bars and the profile reach into the toast band.
They are the least important part of their page, and a toast covers them for
a moment only.

### Map page

[UX flows](ux-flows.md#map) says what the map shows and when: heading up,
the scale, how far the course is drawn, and the rider's place on it. It
draws them with this geometry:

- **Ground.** From the top line to the readings at the foot, rows 25 to 211,
  on ground `#101012`; on Climb map, down to the profile. With a radar paired the radar strip keeps columns 0 to 26 and
  the map's ground starts at x 28.
- **Puck.** Row 165 on Map, three quarters of the way down the map, and centred
  across it when the map is not panned: x 120, or x 134 beside a radar. A
  vertical drag moves the map and the puck together up to 60 km from the
  rider. A 14.5 px black ring, a 12.5 px
  white disc and the `PUCK` arrow in `ACCENT` (`AMBER` off course,
  `SECONDARY` without a fix).
- **Route.** The course ahead is a 12 px `ACCENT` route on an 18 px
  `#04264c` casing with round caps and joins. Screen clipping hides what is
  off the map, and the way back from a turnaround past the top edge stops
  short of the puck.
- **Steepness.** With a map pack, the parts of the route that climb carry
  their steepness colour over the blue, for as far as the look-ahead reads.
- **Next turn.** The next turn's corner carries a 5 px white arrow on an
  8.5 px casing: 26 px of route from up to 10 px before the corner (a
  quarter of the way to the rider when nearer), then a head 10.5 px long and
  15.8 px wide.
- **Off course.** Up to three 3.5 px `AMBER` chevrons 15 px apart, pointing
  to the junction and centred between the rider and the junction, or where
  the straight line to it leaves the map, pushed out along that line until
  they clear the puck and stopping short of the junction's ring. The middle
  one is at most 52 px from the rider, which keeps them below the badge, and the map's left edge keeps them off a
  radar strip, whichever way the junction lies. The junction ring
  (`#101012` 12 px, `AMBER` 10 px, black 5.5 px, white 3.5 px) shows while
  it is on the map.
- **Before following starts.** Up to eight 2 px `#04264c` chevrons, 7 px
  wide and 3.5 px deep, sit on the course ahead every 25 m along it, counted
  from its end, or every second, fourth and so on of those, the fewest that
  keep them at least 40 px apart. They show from the rider's place on the
  course forward up to 320 px or the end of the drawn line, clear of the
  puck, each pointing the way the course runs. They stay put on the ground
  as the rider moves and as the scale eases, and thin out or fill in only
  where the scale doubles.
- **Badge.** The sign's badge sits at 8,33 over the map, at 36,33 with a
  radar paired, and may cover the route; it never reaches the puck.
- **Base map and roads.** With a version 4 pack, the map draws the base-map
  tile pyramid under the course: sea, water, green, landuse, buildings and
  waterway/coastline lines in muted theme colours, and the map tiles' roads
  (motorway/trunk/primary 3 px, secondary/tertiary/residential/cycleway 2 px,
  other roads 1 px). The zoom level follows the screen scale across zooms
  9–17 (the 50 km manual level is zoom 9). Without base-map tiles the old
  terrain-road layer remains: trunk, primary and secondary roads 9 px
  `#444448`, every other road 5 px `#2a2a2d`, square-ended, with its detail
  switching at 560 m ahead out and 500 m in; that fallback is only fetched
  in the close view (at most 1 km ahead). Outside the pack, or without one,
  the course lies on the bare ground.
- **Own track.** The ride's own track, when the map draws it, is 5 px
  `#1f4a78`.
- **Scale.** A 3 px `sub` bar at the map's lower right corner under its
  length. The bar is the longest of 50 KM to 50 M (50, 20, 10, 5, 2 and
  1 km, then 500, 250, 100 and 50 m) that fits. Climb map has none.

The map paints its strokes as row spans: solid pixels are stored and only the
edges are blended. With base-map tiles it rasterises the area/line classes
into a per-pixel class buffer once per fill and paints them through the
theme; without them it keeps the per-pixel road-coverage layer and table.

## How data updates

- **Prepare once, paint per row.** On every frame, the screen turns the view
  into positioned labels, bars and shapes. Painting then fills one display
  row at a time: items whose rows it misses cost one comparison, and the
  rest paint spans. A glyph run blends over what the row already holds.
  Rounded shapes and discs fill solid parts as spans and work out only
  anti-aliased edges per pixel. Paint backgrounds first; later
  paints cover earlier ones. Each painted screen keeps its per-pixel original
  as a test reference, and tests assert whole frames match it.
- **Values change in place.** Digits are tabular and right- or left-aligned to
  fixed anchors, so a number never shifts its neighbours. A number jumps to
  each new reading; only graphics glide (see Motion).
- **Missing data looks dim, not alarming.** A stale or absent reading shows `--`.
  Zone colours fall back to `TERTIARY`. Errors belong in toasts or the status
  bar, not in the reading's place.
- **State changes announce themselves once.** Starting, resuming, laps and
  saving each raise a toast, and a pause shows the paused screen. Persistent
  conditions use the sticky toasts above or the status bar.

## Motion

Motion marks the device's own moments. Each is a ring that moves and text
that fades, prepared like any other frame, so a motion frame costs what a
still one does (about 25 ms on the C606). Motion frames draw every 40 ms; the
charging icon and sheets step every 500 ms; other pages look again once a
second. A page sends a frame only when what it shows changes, such as the
clock's minute, a reading, a glide that reaches the next pixel, the battery
or a sensor, or when a press or a test capture waits for a frame. A charging
battery that is almost full climbs by less than a pixel, so it sends nothing.

`OPTION DISPLAY` chooses NORMAL or SAVER, the rider's call, never
automatic. NORMAL is everything described here. SAVER draws less: gauges and
radar markers jump to each reading or report instead of gliding, radar
markers stop closing between reports, and every number on the ride pages changes
once a second, when the ride clock's second turns (the wall clock's while no
ride records): speed, power, heart rate, cadence, the distance and totals on
the lower line and the climb and workout figures. Gauges and markers still show every reading as it arrives, so
SAVER draws a frame for each report, about four a second, and one for the
numbers. `apps/tornante/src/app/mode.rs` holds one table row per mode; the rest
of Tornante reads its fields and never asks which mode is on. The choice is
stored in Tornante's record, so it survives a restart.

Numbers never glide. A rider glancing down mid-glide could not read one, so
every number and word on the ride screen jumps to each reading as it
arrives, and the main page draws a new speed, power, heart rate or cadence
on the next frame. Only graphics glide. Sensors report about four times a
second; the power and heart-rate zone gauges ease from the drawn mark to
each new reading over 200 ms. They move fast at first, never pass the
reading and land on it exactly. Between reports, radar markers keep closing
at their reported speed for at most 300 ms, then glide to the next report.
A glide draws a frame only when it moves a gauge or marker onto another
pixel, at most every 40 ms. Only drawing glides: recording, totals and
alerts use readings as they arrive. The mechanism is
`packages/shell/src/rendering/glide.rs`; Tornante's use of it is in
`apps/tornante/src/app/motion.rs`.

| Moment | Motion | Duration |
| --- | --- | --- |
| Power on | Tornante shows on the first lit frame; an `ACCENT` ring closes clockwise round it from 12 o'clock and LABS fades in. Home opens when it ends. | 400 ms, the brand's own time, so Home opens no later |
| Turn off | The ring's tail chases its head round until it is gone, while the wordmark and TURNING OFF fade to black. Tornante asks the device to turn off once the black frame is on the panel. | 480 ms |
| Idle warning | An `AMBER` ring round the seconds empties with them. | 30 s |
| Charging while off | A `GREEN` ring shows the charge with its percentage inside, and a 50% green arc climbs from the charge to full as the status bar's icon does. CHARGED at 100%. The screen goes dark after 20 s; holding top left starts Tornante as always. | 20 s |

## Sounds

Each cue's notes, and when a cue waits or is dropped, are in
[UX flows](ux-flows.md#sounds).

## Input

Three buttons control everything. Touch is a shortcut for navigation only.
What each button does on each screen, holding MOVE to mark a moment and
holding TopLeft to reboot are in [UX flows](ux-flows.md#buttons).

| Gesture | Rule | Effect |
| --- | --- | --- |
| Tap | Never moves 16 px from where it started, at any point; lifted within 600 ms | Acts on the control the finger landed on, wherever it lifts: runs the start (Ride, today's workout card, Just ride) or opens Sensors from the widget on Home, and the row on Sensors; a cue acts as its button. Rows own their bounds; the refresh mark's wider touch box takes only the space above the first row. On the workout page, a tap on the time left or its bar extends the step by a minute (500 m for a distance step) |
| Swipe | 10 px of mostly sideways travel, then at least 48 px and twice as far as vertically, within 1 s | Next page (right to left) or previous page (left to right) on ride pages |
| Long press | Still for 1 s, then lifted | On the map, stops following the course (COURSE OFF; [UX flows](ux-flows.md#map)) |
| Tap on the course sign | As a tap, on the banner or the chip | Opens the map page ([UX flows](ux-flows.md#course)) |

With large targets (`OPTION LARGE ON`) a touch up to 24 px beside a control
hits it, a tap may roll further and rest longer, the settings show four rows
rather than more, and the sheet's tiles grow. With hold to confirm
(`OPTION DWELL ON`) a finger must rest on a control for 0.8 s, and it acts
while the finger is still down; a tap does nothing. A bar along the top edge,
clear of the finger, fills meanwhile (`screens/resting.rs`). Swipes and the
sheet's pull work as before. With buttons only (`OPTION BUTTONS_ONLY ON`) the
shell drops touch before it can wake or act on anything.

### How touch is routed

Touch follows UIKit's model. When a finger lands, the screen hit-tests what
lies under it: the control a tap would act on (a card, tile or row) and
whether the page takes swipes. The contact stays bound to that hit until it
lifts. The page's pull, the page's swipe and the control's tap then compete
for it, and the first to win takes it: 10 px of travel the way the page pulls
give it to the pull, as much mostly sideways travel to the swipe, and leaving
the 16 px tap slop any other way loses it for all. A control that lost is
released, never activated. `apps/tornante/src/screens/touch.rs` owns this arbitration.

A control shows as pressed (`PRESSED`, iOS's touched-cell grey) as soon as
the finger lands on it.

Buttons go to the focus, which is not touch. A tap moves the focus only by
activating a control.

## Testing screens

The simulator reads the screen back as text, so scenarios assert what a rider
sees: `expect_text`, `field("W")`, `elapsed()`, `page()`. Anti-aliased text is
matched against glyph templates rendered from the same faces. The reader
tolerates glyphs that touch, as in `TT`. If a new layout makes two labels
ambiguous, rename one rather than weakening the reader.

`SIM_ARTIFACTS=$PWD/.local/sim/latest cargo t -p shell-simulator --test
ride_scenarios` writes each scenario's screenshots there; with `SIM_VIDEO=1`
it writes videos too.
