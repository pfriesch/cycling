# Tornante UX flows

This is the source of truth for how a rider moves through Tornante: what the
rider sees and when, the order of screens and pages, timing, sounds and what
each button does. [UI](ui.md) owns how each screen looks (type, colour,
geometry and motion), and [ride recording](ride-recording.md) owns what is
stored. The simulator scenario
`the_ride_lifecycle_walks_from_home_to_ride_done` walks this flow and keeps
a screenshot of each step.

## Words

Copy is short, plain and the same everywhere:

- Say what is true and what to do, never how it works inside: `NO SENSORS`
  and `TAP HERE TO PAIR ONE`, not device numbers or scan states.
- Use one word per thing: a *ride* (not an activity or session), *pause*,
  *resume*, *lap*, *end ride*, *saved*.
- A headline is the state, and a grey line under it says what to do, only
  when the rider needs to do something.
- No button labels. A screen that asks a question points at the answer with a
  [button cue](ui.md#button-cues).

## The ride

```text
Home ── RIDE ──> Ride pages (recording)
                                                  │ ACT          ^
                                                  v              │ ACT (resume)
                                            Paused screen ───────┘
                                              │ swipe: ride pages, and back
                                              │ MOVE or BACK
                                              v
                                          END RIDE? ── MOVE or BACK ──> Paused screen
                                              │ ACT
                                              v
                                         SAVING ──> RIDE SAVED
                                                       │ any key or a tap
                                                       v
                                                      Home
```

Home's RIDE card starts the ride at once. Only the rider starts a ride:
rolling off on Home or Ride done starts nothing. There is no countdown: it
would delay the start at a light. Only storage stops a ride: when it cannot
record, RIDE shows STORAGE NOT READY and Home stays.

A live saved ANT+ sensor that reports a low or critical battery turns
Home's count and that sensor's dot amber, and Home's status line names it,
such as HR LOW BATTERY. A sensor that is not live is named first: a dead
strap is missing, not low. Its row on SENSORS shows its level word, `Low` or
`Critical`, in that tone while live and in grey once it is not current, and
its page shows the same level word over the time line, with a reported
voltage, such as 2.4 V, beside the sensor's number in its facts card. A
sensor with several batteries counts as its weakest. ANT+ levels are read
from the sensor's battery page as it sends it, kept only while Tornante runs,
and never stored. The Di2's percentage is stored in `shift.dat` (see [Battery
log](#battery-log)).

The selected BLE heart-rate or cadence sensor joins the same line, count and
status once it is selected (live while connected, left out when the radio
failed). A live saved ANT+ heart-rate sensor stands for the role and hides it,
as the ride prefers that sensor. The ride reads cadence from the BLE sensor
first, then a saved ANT+ cadence or speed and cadence sensor, then the power
meter's crank. A live ANT+ cadence sensor hides the BLE cadence sensor only
while that one is not connected and the crank has turned, so a sensor whose
cadence magnet is missing hides nothing. A BLE sensor's battery is the standard Battery
Level, read when it connects and every minute after: under 20 % is low and under 5 % critical, a warning
needs 2 % more to clear, and a value over 100 or a sensor without the Battery
Service says nothing. There is no detail page for it.

A saved power meter's page puts a green target cue beside ACT and the trash
cue beside MOVE. ACT does nothing for a second after the page opens, so two
quick ACT presses never zero a meter under a foot. ACT then sends the power
meter a manual zero request. WAITING FOR RADIO shows
while a search still holds the radio (up to twenty seconds), then CALIBRATING...
while the power meter answers (up to ten). The result is CALIBRATED with the
offset the power meter reported (CALIBRATED OFFSET 512, in its own units), or CALIBRATION
FAILED with a grey line, CRANKS STILL, TRY AGAIN, when it refuses, stays silent
or cannot be reached. NOT CONNECTED says the power meter is not live, NOT DURING
A RIDE says a recording is open (a request still waiting for the radio when a
ride starts is dropped, and so is one left behind by leaving the page), and
RESTART TO CALIBRATE says the radio keeps an earlier message of unknown fate
and refuses repeats until it restarts. The result stays for ten seconds and is
never stored.

Power meters that measure at the crank with torque frequency (SRM style) answer
a zero request with calibration ID 0x10 and their own offset page. Tornante does not
decode that answer, so such a meter shows CALIBRATION FAILED after ten seconds
even when it zeroed.

A saved speed sensor's page has the same cues for its wheel check. ACT starts
it, and stops one that runs. LIFT AND SPIN WHEEL waits up to a minute for the
spin, then HOLD THE BIKE STILL shows while the wheel runs down. The result is
WHEEL SPINS FREE, WHEEL DRAGS, WHEEL SHAKES or DRAGS AND SHAKES; DOES NOT DRAG
says the motion sensor told nothing of the shaking. WHEEL NOT SPUN, SENSOR LOST
and STOPPED TOO SOON ask for another try, and NOT DURING A RIDE says a
recording is open. The result stays until the next check and is never stored
([what it can find](ride-recording.md#wheel-check)).

### Recording

Starting switches straight to the ride pages, shows a RECORDING toast and
plays the start chime. On the ride pages ACT pauses, MOVE turns the page and
BACK takes a lap (with a lap toast and the lap chime). The ride pages never
show cues: the buttons keep fixed roles. Holding MOVE for 1.5 s marks the
moment in the session trace ([Buttons](#buttons)) and leaves the page as it
was; `cargo dev trace pull` lists the marks.

`OPTION AUTO_LAP` takes OFF, a number of kilometres, or START, which
takes a lap each time the rider rides past where the ride began, for loops
and repeats. It shows the same lap toast. The start is where the rider first
moves, so a car park off the road does not matter. A pass is within 40 m of
the start and then out beyond 50 m while moving, and counts once the rider
has been 100 m away; the lap closes as the rider leaves, so waiting at the
start, at a light or to refill a bottle, delays it without losing it, and
stopping there for good takes no lap. The first lap closes no earlier than
500 m and a minute; later laps have no minimum, so a short loop laps every
time. A paused ride takes no lap. A pass made wholly inside a GPS gap is not
counted. The ride started next after a restart that cut one short counts
from where the cut ride began, as the track below explains. GPS that drifts by
tens of metres between visits can miss laps; the lap count is a
convenience, and BACK takes one by hand.

`OPTION CHAINRINGS 36,52` and `OPTION CASSETTE 34,30,28,25,23,21,19,17,15,14,13,12`
set the drivetrain teeth in gear order (front from the smallest ring, rear
from the largest sprocket); `GEAR RATIO` is the current front-to-rear ratio
once both teeth are set. `BIKE` reports the bike profile, `BIKE SAVE` stores
the current saved sensors, wheel size and gearing as its profile, and
`BIKE USE 1..5` switches bike; the active profile is applied at boot. Five
profiles live in `bikes.dat` on FILES.
On the device, a swipe to the left on Home opens the same five profiles;
MOVE or ACT cycles the active one and saves the change.

### Shift coach

With ANT+ shifting or a Di2 and a cadence sensor, the ride pages show a toast
when the cadence has been out of its band for 5 s: SHIFT EASIER, SHIFT HARDER,
or 2 or 3 GEARS EASIER or HARDER where `OPTION CASSETTE` gives the teeth. The
band is 75 to 100 rpm, 65 to 95 rpm on grades of 4% or more, and its low end
is 5 rpm higher at FTP or more. USE SMALL RING and USE BIG RING come when the
sprockets run out, or when the chain has been crossed for 15 s.

The coach is quiet below 30 rpm or 50 W, after a shift until 5 s have passed
again and for a minute after each toast. While another toast or page shows it
waits, and speaks after it if the advice still holds. It never sounds. The `SHIFT` field shows the same advice for as long as it holds: +2 is
two gears harder, -1 one easier, and a ring counts as one.
`OPTION SHIFT_COACH OFF` stops the toasts and leaves the field.

### Ride pages

MOVE steps through the pages in this order, and a sideways swipe does too:
Workout (only while one runs), Ride, Segment (only near or on one), Climb,
Climb map, Lap, Map. Each starts
with the top line: a dot (red recording, amber paused), the ride time, the
clock, the fix and the battery.

- **Ride** leads with 3 s power, filled with its zone, beside the ride's
  average. Without a saved power meter it leads with speed. Four more fields
  follow; [the rider chooses them](#settings).
- **Lap** leads with this lap's average power and how
  it differs from the lap before, then its time and distance and the laps
  before it.
- **Climb**, **Climb map**, **Segment** and **Map** are below.

### Settings

Settings, in the swipe-down sheet, opens them. Display and Controls also open
during a ride. Ride pages and Bikes stay shut while a ride is open and say
After ride.

- **Display** sets the theme (Night, Day, Red, Auto, Auto red), the
  backlight (a level or Auto), high contrast, the colours (Standard,
  Red-green, Blue-yellow) and the glance strip, the line of speed, heart
  rate, power and radar at the foot of every ride page.
- **Controls** sets large targets for gloves, hold to confirm, which makes
  rain and brushes harmless, and buttons only.
- ACT or a tap turns a row on or off or steps to its next choice, at once.
- **Ride pages** lists the ride pages. ACT or a tap turns Climb, Climb map, Lap or
  Map on or off. Workout says Auto: it comes with a workout. Ride is always
  on, says how many fields it has, and opens Edit Ride.
- **Edit Ride** shows the page with example readings and a ring round one
  field. MOVE steps to the next field, and ACT or a tap opens its list.
- **Field n** lists the readings, the one in use ticked. ACT or a tap picks
  one, saves it and goes back to Edit Ride. A reading the field has no room
  for says CAN'T SHOW THAT.
- **Helpers** opens the [ride helpers](#ride-helpers).

BACK goes one level up, and from Settings to Home or the ride. The settings are kept over a
restart. A page the phone laid out in a way the C606 cannot edit says EDIT IN
THE APP. How many fields Ride has is also changed in the app.
From the terminal, `OPTION PAGE_CLIMB`, `PAGE_CLIMB_MAP`, `PAGE_LAP` and
`PAGE_MAP` take ON or OFF.

### Ride helpers

Helpers, under Pages in the settings, holds five rows. The terminal reports
them with `TRIP` and sets one with `TRIP NAME VALUE`; the phone reads them with
`GET /api/trip` and sets any of them at once, all or none, with a PUT such as
`/api/trip?sea_level=1018.2&pacer=28`. They are kept in
[`trip.dat`](ride-recording.md#ride-helpers).

- **Pacer** (`TRIP PACER OFF`, `LAST` or a speed of 5 to 80 km/h) is a rider at
  an even speed, or the last ride of a kilometre or more. The fields Pacer
  time and Pacer distance say how far ahead (+) or behind (-) the rider is. A
  toast tells when the lead changes hands by more than 10 s. The last ride is
  compared by distance alone, so it is a fair partner only on the same road.
- **Altitude** (`TRIP ALTITUDE 545`, `TRIP ALTITUDE GPS`, `TRIP SEA_LEVEL
  1018.2` or `STANDARD`) corrects the barometer for the day's weather: from
  half a minute of good fixes, by steps to an elevation the rider knows, or
  from the pressure at sea level. The fields change at once. A ride's recorded
  altitude keeps the setting it started with, so that a correction is no climb.
- **Weather** (`TRIP WEATHER ON` or `OFF`) tells once that the weather is
  changing, or that a storm is a risk, from pressure that falls faster than
  the road explains and air that cools with it. It needs GPS altitude and half
  an hour of readings. The thresholds are not tuned on rides yet, and it is no
  forecast.
- **Sunset** (`TRIP SUNSET ON` or `OFF`) tells an hour before sunset, half an
  hour before last light (the end of civil twilight), and once when the course
  followed would end after last light at the ride's average speed.
- **Wind** (`TRIP WIND ON` or `OFF`) reads the wind from a forecast the phone
  brings before the ride. See [Wind](#wind).

Without a setting a toast also closes each climb with its height and climb
rate, and each descent of 20 m or more with its loss. A descent starts at 400
m an hour of falling. Climb rate, Vertical speed, Descended, Last light and
Time to dark are fields for the Ride page.

### Wind

The C606 has no wind sensor. Four fields read the wind from the forecast for
where the rider is and the time, and from the way they ride:

- **Headwind** in km/h, titled HEADWIND against the rider and TAILWIND from
  behind.
- **Crosswind** in km/h, titled LEFT WIND or RIGHT WIND by the side it comes
  from.
- **Wind** and **Gusts** in km/h, the speed whichever way the rider goes.

It is a forecast, not a measurement: the mean wind 10 m above open ground.
Near the road, and more so between trees or houses, there is usually less.

The C606 names up to eight places, rounded to a tenth of a degree: where it is
and points along the course followed, or some 33 km out each way without one.
The iPhone app asks Apple Weather (WeatherKit) for the next 24 hours
there and sends them back (`GET` and `PUT /api/wind`). It does so as it syncs,
and the C606 asks for a new forecast once its own is three hours old, ends
within twelve hours or lacks a place it needs. While a ride is recorded the
phone is held off, so a ride runs on the forecast that came before it.

The fields show `--` without a forecast, more than 60 km from every place in
it, or past its last hour; Headwind and Crosswind also until GPS knows which way
the rider goes. The forecast is not kept over a power-off: the phone brings
another. With Wind OFF, no place is named to the phone and nothing is asked of
Apple.

WeatherKit answers only an app signed with the
`com.apple.developer.weatherkit` entitlement, under a paid Apple Developer
membership with WeatherKit on for the app's id. Without it the fields show
`--`, and the app's log says `no wind forecast`. The app credits
[Apple Weather](https://weatherkit.apple.com/legal-attribution.html) on its
Tornante page.

### Climb

The Climb page leads with GRADE filled with its steepness colour, beside the
average grade of the next 500 m where a map pack knows the road. Under it
come power and heart rate, then a strip of three readings over the profile.
What the strip and the profile show depends on the road:

- **On the flat**: ALT M, the climb rate in M/H and UP M, the ride's ascent.
  The profile is the last 2 km, all behind the rider, so all dimmed.
- **Climbing** without a map or course heights: LENGTH KM, M/H and HEIGHT M
  so far, and the climb from its foot, all dimmed.
- **Ahead of a known climb**, within 500 m: the whole climb's LENGTH KM, AVG
  and HEIGHT M. A climb comes from the map pack, or from the followed
  course's own heights without one.
- **On a known climb**: KM TO TOP, M UP still to climb, and TOP IN, the time
  to the top at the last minute's climb rate. What is behind the rider is
  dimmed.

The band numbers the climb, CLIMB 2 for the ride's second. It does not say
how many are left.

The climb plan the rider can follow, and the phone's climb list, is the
loaded course's own climbs when the course was uploaded with elevations,
even when it has none; otherwise it is the uploaded climb plan.

**Climb map** shows the same climb under the map: the map's upper part, the
profile, a strip with KM TO TOP, GRADE and M UP in the steepness colour, then
power and heart rate. It is in the cycle only while the course followed has a
climb within 500 m or under way.

Climb, or Climb map while a course is followed, comes up by itself when a climb is under way or within 500 m, as
long as that page is on. Once the road is clear the ride screen goes back to the
page the rider was on. A rider who pages away during a climb stays where they
went until the climb is over. A rider already on the page stays on it after
the climb. Going straight over a top into the next climb counts as a new
climb. Paused or off the ride screen, nothing switches. Once the ride
screen opens again, a climb under way brings the page up.

### Segment

The Segment page races the rider's own best time on a starred Strava segment.
It comes up by itself within 300 m of the start of a segment the rider is
heading for, ahead of a climb page. Afterwards the ride goes back to its page,
as after a climb.

- **Before the start** it leads with the distance to the start line.
- **On the segment** it leads with the seconds ahead of or behind the best
  ride, then power and heart rate. Under them the route, north up in the
  colours of its steepness, shows the rider in the text colour, the best ride
  in blue, the start as a dot and the finish as a ring.
- **A mountain segment**, 3% or more up or down on average, has the distance to
  go and the grade beside the route, and the profile across the page.
- **A flat segment**, whose ups and downs together stay under 1.5% of its
  length, has the largest route, with the distance to go, the speed and the
  best ride's average speed beside it.
- **A segment of both** has the route and the profile side by side.
- The glance strip takes the place of power and heart rate.
- **At the end** it leads with the time and stays 15 s. Where the next lap or
  segment starts there, a toast says the time instead.
- The clock starts at the segment's start line and runs through stops, as
  Strava's does. Only one segment is raced at a time.
- On another page toasts say SEGMENT STARTED, then SEGMENT with the time, or
  SEGMENT PR for a new best. OFF THE SEGMENT, on any page, ends a race the
  rider left.
- Without a best time the page shows the time alone. Without its splits the
  best ride is taken to have gone at an even speed.
- A new best counts until the device restarts. The phone brings the time
  Strava measured when it sends the segments again.

The segments come from the iPhone app: Device, Strava Segments. The rider
connects their own Strava API application there and sends the first 12 starred
rides, which [replace the ones kept](ride-recording.md#segments). Other riders'
times, KOM included, need a licence from Strava and are not shown.

### Map

The last ride page is the map. It fills the screen between the top line and
a foot of three readings, heading up: the way the rider is heading is always up,
and when the rider stands still the last heading holds.

The rider's puck sits in one place on every fix: centred across the map and
three quarters of the way down it ([UI](ui.md#map-page) gives the
geometry), so most of the map is the road ahead and,
while following, the blue route runs up through the middle. The course
ahead is a wide blue route on a dark casing, and a white arrow on the route
marks the next turn's corner. Only the course still to ride is drawn: from
the rider's place on it, forward along the course for 1.5 times the
distance the map shows ahead, so a road that winds a little still runs past
the top edge. A straight road needs 1.21 times that distance to pass the top
edge's far corner with its casing, and the mockup course, which jogs after
its turn, needs 1.33.
Off course the walk starts at the junction and goes that far past the
rider's distance to it. The course behind the rider is not drawn, and
neither is the ride's own track. The way back of an out-and-back shows only
when its turnaround is within that distance: then it is course still to
ride.

Before joining, or after following stops, the rider's place is the nearest
point on a leg of the course within 90° of the heading (the nearest point at
all when no such leg is within 25 m). The place keeps the leg it holds until
another leg is 10 m closer or the held leg is 25 m off on two moving fixes
in a row, or the heading is more than 135° against the leg on three moving
fixes in a row. So the route does not jump from fix to fix while the rider
stands still or wavers between two legs. Every fix counts, even one at the
same spot, whether or not the map is drawn again:

- A fix with a speed moves at 5 km/h or more (the speed the scale follows
  from) once it is 2 m on from the last fix that counted. At 5 km/h or more
  but less than 2 m on, it leaves every count as it is, so a slow rider
  still turns the leg.
- A fix without a speed moves when it is 2 m on from the fix before it, and
  travel never adds up across such fixes.
- A fix while standing (under 5 km/h, or without a speed less than 2 m on
  from the fix before) starts every count again. A moving fix that does not
  meet a rule starts that rule's count again, so a heading across the leg or
  a stop never changes the leg.

Each time the course is placed, replaced or removed, or a new ride starts,
the held leg is forgotten, even for a course of the same size.

The badge in the top-left corner shows the next turn and how far it is, at
rest too. It may
cover the route, never the puck: straight up from the puck it covers from
0.55 to 0.95 of the distance the map shows ahead, 153 to 264 m at 25 km/h,
so a turn there can be under the badge.

In automatic mode the map never pans or zooms to fit a turn or the route:
its scale follows the speed. From the puck to the top edge it shows about
40 s of riding, never less than 150 m nor more than 1 km, so at 25 km/h it
shows about 280 m. A ride starts at 300 m. Each fix moves the scale a fifth
of the way to that goal, so a change of speed eases in over several seconds
and never turns back; stopped, slower than about 5 km/h, or paused, it holds.

Tapping the map steps through manual scale levels from the close riding view
to a ~60 km overview (250 m, 500 m, 1 km, 2 km, 4 km, 8 km, 16 km, 32 km and
50 km ahead at the top edge), then back to automatic mode, which recentres
on the rider. Manual levels hold against speed changes. Dragging the map
vertically pans it up to 60 km from the rider, heading up; a sideways swipe
still changes the ride page, and MOVE still pages too. A tap starts the zoom
cycle only when the finger did not move.

Off course, the badge turns amber, the puck's arrow turns amber, and up to
three amber chevrons lead back in a straight line towards the junction where
the course left off, at the same scale and with the puck in the same place.
When the junction is off the map the chevrons point to where that line
leaves it, clear of the puck, the badge and a radar strip whichever way it
lies; the ringed junction shows once it is on the map, and the route goes on
from there, and only forward. Arrived, the badge is green.

Without a course loaded, the map draws the ride's own track behind the
rider in a thinner, dimmer blue. A loaded course not being followed, before
joining it or after stopping, is drawn in the route's blue from its point
nearest the rider, only the way the course runs.

The foot shows 3 s power and heart rate in large numbers, each in its zone's
colour with the zone beside its title, as Climb and Climb map do. Under them
are speed and TO GO, the distance left on the course (`--` while none is
followed). The scale bar, 50 M to 50 KM, stands at the
map's lower right. Without a fix
the page says NO GPS YET and MAP STARTS WITH GPS; once a fix is lost the map
stays where it was and the puck's arrow turns grey. A device with no memory
for the track says NO TRACK.

The track is the ride's GPS breadcrumb, thinned to its bends, up to 4,096
points in PSRAM. Each ride starts a new one. After a restart cuts a ride
short, the ride started next reads the cut ride's track and start back from
its journal, a few records a moment, and carries them on if its own first fix
comes within 30 minutes of the cut ride's last. Until that is read, the map
draws the track read so far; a pass of the start then takes no lap. The
course is followed again only as on any ride: by riding along it.

A long press anywhere on the map page (a second), the badge included, stops
following the course.

### Course

Tornante keeps a library of up to five courses on its memory card, each a GPX
track or route of up to 4 MB, with its name, distance, ascent and start. One
of them is the course loaded, which everything below follows; selecting
another loads it, and removing the loaded one leaves none. The phone adds
and removes courses; adding a sixth, it asks which one to replace. The
device's own phone page loads one course: it joins the library as the
loaded course, in place of the loaded one when five are kept, and clearing
it on the page removes it from the library. A course kept before the
library is its first course, loaded as before.

Starting a ride never asks for a route. Home's route row, over the start,
names the course loaded with its length, or says Choose a route, or No routes
yet when none is kept. ACT or a tap on it opens the Route page: "No route",
then each course with its distance and climb and a small north-up outline of
its shape at the right, in a box as tall as the card and up to 1.4 times as
wide as it is tall, its start marked by a 4 px green dot; a check
mark sits left of the outline on the one loaded, which has the focus. A
course whose shape has not been read shows no outline. MOVE steps; ACT or a
tap loads the choice and goes back Home; BACK changes nothing. "No route" keeps the courses. On a ride, Route in
the swipe-down sheet opens the same page and goes back to the ride with ROUTE
LOADED, or COURSE OFF for no route. A course chosen on a ride is followed once
the rider rides along it, even after the ride arrived at the end of another or
stopped following. A course that does not load says ROUTE NOT LOADED, and one
chosen while the phone sends another PHONE UPLOADING; both stay on the page.
With none kept, ADD IN THE APP shows and no page opens.

Riding along the course in its direction, within 25 m of it for a few
fixes, follows it: FOLLOWING COURSE and the rising cue.
Crossing it, or riding it the wrong way, follows nothing, and a course far
from the ride says nothing. Riding the wrong way within 25 m of it for three
moving fixes says TURN AROUND (below), silently, until the rider rides its
way, leaves it or loses the fix. A moving fix is at least 2 m on from the
last one, at 5 km/h or more when the ride's speed is known, so a fix
jittering at a stop never counts. Until following starts, the map draws small
arrows on the course's line near the rider, the way it runs, so a rider
standing at a junction sees which way to go. Riding another part of the same
course follows from wherever the rider joins it. While following,
the rider is off course once they are more than 40 m from it on two fixes at
least 5 s apart, with no fix nearer between: two falling tones, and once more
15 s later. A fix lost for 5 s starts that count again. While the ride is
paused, by hand or by itself, nothing confirms or repeats off course, since
the bike may be wheeled anywhere; after the ride resumes the count starts
again from the next fix. However far off they ride, the course stays
followed and off course until they are back within 25 m of it, riding its
way: one rising pair of tones. Near its end, along it, following ends with
the arrival chime. After that, or after the rider stops it on MAP, the
course is not followed again for the rest of the ride; the next ride follows
it again.

While following, each turn on the course sounds twice: when it comes 300 m
ahead, at any speed, and 30 m before it. The notes step the way the turn goes,
as on a piano: down for left, up for right, there and back for a U-turn. The
turn 30 m ahead plays them once; the turn 300 m ahead plays them, rests and
plays them again. Turns whose
next one is within 300 m when the first's 40 m past it ends, or under 25 s
apart, are one run: the turn-ahead sound plays for the first only, and each
turn of the run sounds 30 m before it. A turn first met nearer than 300 m
sounds its turn-ahead sound at once, and one the rider is already in sounds nothing. At most
one navigation sound plays per fix: another due on the same fix waits for the
next, and is dropped if it no longer holds, so a turn sounding 30 m ahead
right after rejoining the course drops its turn-ahead sound. How a navigation
sound waits behind other sounds is under [Sounds](#sounds).
A turn is where the course turns by 60 degrees or more, turning at least as
sharply as 60 degrees in 50 m: LEFT or RIGHT, SHARP LEFT or SHARP RIGHT past
120 degrees, and U-TURN past 150. A bend gentler than that sounds nothing.
Each street corner is a turn of its own, sounded in order. Round a city
block, two corners the same way within a few tens of metres are one turn, the
way they go. A U-TURN is only where the way back is within about 20 m of the
way out, or the road curves round all the way, as a hairpin does. A
roundabout of up to about 40 m radius is one turn, named by the way it
leaves, and straight over one sounds nothing.
A course's turns are found once, as it loads from the phone, from every
point of the file, so a long course thinned to fit names them as drawn.
A spur is where the course goes into a dead end and comes straight back
along it, as a waypoint just off the road draws it. Tornante leaves a spur out
only where it is sure the dead end is a planner's artifact: the way back
retraces the way out to within 1 m, the dead end is 13 to 150 m deep, and the
way in, the spur and the way on leave its base at least 30 degrees apart.
There the course says what it would say with the spur's out-and-back taken
out: no turn into it, no U-TURN at its end and no turn out of it, each turn
after it as much further on as the spur is long. Wherever Tornante is not sure,
the course keeps the spur as drawn: the turn in, the U-TURN and the turn
out. So at every spur the course says one or the other,
never a turn that neither says, and never leaves out a turn that both say.
Tornante is not sure of a way back that drifts more than 1 m off the way out, a
dead end under 13 m or over 150 m deep, a fork narrower than 30 degrees, or
the far end of a longer out-and-back, where the way on runs back along the
way in. Nor is it sure of spurs within 250 m of one another, sure of each or
not, or of a spur within 250 m of an out-and-back's far end: it leaves every
one of them as drawn. The course keeps a spur's points and its length, so
distance along it and arrival are unchanged. Riding straight past the base
of a spur left out is not off course, and riding into it and back sounds
nothing either. Roads side by side about 8 m apart, a hairpin and a
roundabout keep their turns.
The turns found as the course loads are stored beside it. A course whose
turns file is missing, belongs to another course or cannot be read has its
turns and spurs found again from the course as kept, which for a long course
is thinned to fit.
Where the course is drawn coarsely, as a planner's route is, or its turns
are found from a thinned course, a turn of several corners is named only
roughly: LEFT or RIGHT from about 80 degrees, U-TURN from about 160, never
SHARP, and otherwise nothing; a roundabout there may say nothing but never a
wrong way. Wherever which way comes first is not clear, as when corners come
within a few metres of each other, or a turn's first bend goes against where
it leads, nothing sounds, and nothing after it either until the rider is
there. Off the course, riding it the wrong way, or once it is stopped or
ended, no turn sounds; riding back 30 m or more past a turn and on again
sounds it again. Where the course runs the same road twice, as a figure of
eight or an out-and-back does, the turns are those of the pass the rider is
on. A course with more than 1,024 turns sounds them to its end.

While a course is loaded, the data pages show one sign for it, as the mockups
in `docs/design/course-navigation` draw it, and main takes the mockups'
course layout ([UI](ui.md#course-sign) gives both): elapsed time and grade
on top, then a smaller speed, and power, heart rate and the lower line
further down. A band across the top of the page belongs to the sign, so the
sign comes and goes without moving or resizing a reading. A ride without a
course keeps the main page with the large speed.

- **At rest** (following, no turn near), main shows a chip under the time: the
  next turn's arrow on a blue square and how far it is (`6.4 KM`), or a flag
  and the distance to the end after the last turn. Climb shows nothing.
- **Turn ahead.** When the turn-ahead sound plays, a blue banner covers the
  sign's band on main and climb: the turn's arrow and its distance in large
  digits (`120 M`). The time and grade under it are hidden, and on climb so
  are the readings it covers; nothing moves. The banner always shows
  the next turn: past a turn it shows the one after, and it stays up for 40 m
  past the turn before the next turn's own distance decides.
- **Off course**, the banner turns amber with a U-turn arrow, the straight-line
  distance back to where the rider left the course, and TURN BACK. Rejoining
  clears it.
- **Turn around.** Before following starts, riding against the course beside
  it turns the banner amber with the U-turn arrow and TURN over AROUND, on
  main and climb, and as the map's badge. It sounds nothing.
- **Arrived.** For 60 s after the end, the banner is green with a flag and
  ARRIVED. Then the sign is gone.

Tapping the banner or the chip opens the map page. With a radar paired
the sign moves right with the page body, and the radar always keeps its
columns.

### Today's workout

Tornante holds one workout, today's: `cargo dev workout-load` puts it there over
USB, or the phone page's Today's workout card does from the same JSON (or a
`.vw` file made by it). Each replaces the one before. Home's WORKOUT starts a
ride that plays it; with none loaded it shows NO WORKOUT LOADED and stays on
Home. The phone card shows the workout with its length and steps and a
Remove button, and says in words what it could not accept: not a workout,
damaged, one Tornante cannot ride, no card or no room. A refused or cut-off
upload leaves the workout as it was. The page opens only while no ride is
recording, so the workout cannot change during a ride.

### Paused

A pause, by ACT or by auto-pause, fills the screen: two amber bars, PAUSED or
AUTO PAUSED, how long the pause has lasted, the ride time and the distance.
The pause chime plays once. An automatic pause adds RIDE ON TO RESUME, and
rolling on resumes it with AUTO RESUME. ACT resumes either pause (RESUMED
toast and the start chime). Riding on after a pause by ACT never resumes the ride, but Tornante
plays a rising three-note reminder once the bike has held riding speed (6 km/h
on a wheel sensor, 10 km/h on GPS) for a few seconds, then at most once every 30 s
of that pause while the rider keeps riding, however often they stop and go. It
stops when the rider presses ACT. It sounds on any page, follows the SOUNDS setting
and plays with AUTO PAUSE off too, since every pause is then the rider's.

A swipe shows the ride pages from the page the rider was on, with an amber dot
in the top line; paging past the last page comes back to the paused screen.
While paused, the keys never page.

### End ride

MOVE or BACK while paused asks END RIDE? with the ride time and distance.
ACT answers yes; MOVE or BACK answers no. The question never times out.
Answering yes finishes the ride, shows SAVING while the last samples are
written, then RIDE SAVED. Ending always saves, a ride of no distance too.

### Ride saved

Ending a ride saves it and shows Ride saved: the distance, the moving time,
the climb, normalized power, the average heart rate and the minutes in each
power zone. Without power the ride's route takes the zones' place. Any key or
a tap goes Home. A ride
kept in memory that the phone has not saved says SYNC TO SAVE in amber
instead.

## Turning itself off

Tornante turns off after 15 minutes without use, with a warning for the last 30 s
that any button closes. A ride that is open, or being written, always keeps
it on. Each of these also counts as use, so a full 15 minutes start when it
ends:

- USB power.
- Movement: a speed from any sensor, or 30 m by GPS.
- Data from a sensor.
- A sensor search the rider asked for. Tornante's own search for a saved sensor
  goes on for ever and does not count.
- Shaking, by the accelerometer. Alone it holds for an hour at most, so a
  device left in a car does not run flat; a button or a ride starts the hour
  again.
- A Di2 hood button.

The session trace names what held it (`power.auto_off_held`).

## Battery log

Battery opens from two places: a swipe to the right on Home, or ACT or a tap
on This device, the first row of SENSORS. It shows the bike computer's own
charge and time left (green while charging), how long a full charge lasts,
the battery's health, the full charges it has taken and one session of the
log with its detail. MOVE or ACT steps to an older session. BACK, or a tap on
the header's back chevron, returns where it opened: Home after the swipe, or
SENSORS with This device focused after the device row.

A session is one spell on USB power or off it, with its start, its length and
the charge at both ends. A charge taken while the device was off is logged at
the next start, without a length. The newest 24 are kept in `battery.dat` on
FILES. The log is written when a session changes, every 5 points and before
the device turns off, never while the recorder writes a ride. Without a card nothing is logged.

Each Di2 groupset's percentage and learned drain are kept in `shift.dat` on
FILES, up to four groupsets, least recently seen dropped; an ANT+ shifting
sensor (type 34) never makes a record. The time left is an estimate from the
drain observed while riding and is absent until enough was seen. Forgetting
the groupset removes its record too.

Health compares the runtime of the newest three long drains (20 points and an
hour or more, the middle one of the three) with the best this device has had.
It is an estimate, not a measured capacity: brightness, radios and cold change
the runtime too, and the percent itself is not calibrated. It says "after 3
rides" until there are three.

`CHARGES` in the terminal reports the same and the newest six sessions.

## Rides kept in memory

Some devices have no ride storage that survives power-off. Their internal
journal is in memory, and every ride recorded to it is lost when the device
turns off. Rides on a memory card are not affected. Tornante protects each ride
in memory from its start until the phone saves a whole copy (see
[Connect phone](#connect-phone)), or until the rider clears it. While any
ride is protected:

- Home's status line says NOT SAVED, and the ride pages show a NOT SAVED
  toast. A low-storage toast takes its place while one shows.
- RIDE SAVED says SYNC TO SAVE in its place, and so does a toast that would
  say RIDE SAVED.
- The TURN OFF sheet says SYNC RIDE FIRST, or SYNC RIDES FIRST for more than
  one, in place of RIDES ARE SAVED, and shows no ACT corner. Every button
  closes the sheet, and the device stays on.
- The idle timer never turns the device off. It refuses with no message,
  because Home already says NOT SAVED.

A ride counts as saved once the phone page confirms it, and the ride then
shows as on any other device. The rider loses a protected ride only by
answering a CLEAR (below), or by a forced reboot: holding BACK for 10 s, a
crash or a power cut. A forced reboot loses every ride in memory, saved or
not.

The journal in memory takes 16 rides between clears, saved and unsaved
alike. After the 16th ride starts, RIDE starts no ride until the rides are
cleared.

A CLEAR of the journal in memory, from the phone page's **Clear rides** or
the terminal's `RIDE CLEAR CONFIRM`, empties it without a question when
every ride is saved. With unsaved rides the device first asks LOSE n
UNSAVED RIDES? (LOSE 1 UNSAVED RIDE? for one), over THEY CANNOT COME BACK
(IT CANNOT COME BACK).
ACT (red trash cue) clears the journal and the unsaved rides with it. BACK
keeps every ride, refuses the CLEAR and returns Home.

## Sensors

```text
Home ──> SENSORS ── ACT on ADD SENSOR ──────────────> NEARBY (searches)
   (straight to NEARBY              │ ACT on a sensor     ^          │ ACT on a sensor: connect it and
    when nothing is saved)          v                     │ BACK     │ stay; BACK: SENSORS, on it
                               Sensor's page ─────────────┘
                                 │ trash cue
                                 v
                               FORGET SENSOR?
                                 trash cue: forget; back cue: the sensor's page

SENSORS ── ACT or tap on This device ──> Battery ── BACK: SENSORS, on This device
```

SENSORS lists the bike computer itself first, This device, then the saved
sensors, each with its state and live reading, its charge and its time left,
then ADD SENSOR. MOVE walks the rows and wraps; ACT on This device opens the
Battery page; ACT on a saved sensor opens its page; ACT on ADD SENSOR opens
NEARBY; BACK leaves for where Sensors opened from. Opening SENSORS focuses
the first saved sensor, not This device. With nothing saved, Sensors opens
straight on NEARBY, and BACK there leaves too.

NEARBY searches as it opens, and only there: leaving it stops the
search. It lists each nearby sensor not saved yet, strongest signal first
(by signal bars, so rows do not swap on every packet). ACT on one saves it,
even when a sensor of its type is saved already: NEARBY stays open, counts
the sensors this visit added (2 ADDED) in green until the next message,
focuses the next sensor found and keeps listing the others, so several pair
from one search. BACK then returns to SENSORS with the sensor added last
focused. A sensor the search no longer reports says NOT SEEN - SEARCH
AGAIN. With all ten slots used, NEARBY says FULL - FORGET ONE. Once the
search is over, ACT with nothing listed, or a tap on the refresh mark,
searches again; with sensors listed, BACK and ADD SENSOR again does.

Several sensors of one type may be saved, such as two bikes' power meters.
The radio has one channel per type, so it connects the one used last. When
that one has sent nothing for a while (12 s, or 30 s while a ride records),
Tornante runs its own 3 s discovery, at most every 30 s and never while the
sensor pages are open. It moves the channel to the saved sensor heard after
the active one fell silent, the strongest if several, and saves it as the one
used last. The radio connects nothing during those 3 s. A recording ride
never switches otherwise, and a discovery started before the ride stops when
it starts. The other sensors of the type say IN RANGE or NOT IN RANGE on
SENSORS.

A sensor's page shows its state, battery and number with button cues: back
beside BACK, and the trash beside ACT, or beside MOVE on a power meter, whose
ACT zeroes it, and on a speed sensor, whose ACT checks its wheel (see The
ride). Its battery graphic and the line under it say what is known: a
percentage and time left for a Di2, a level word for a sensor that reports
only levels, or that no report has come; a sensor last heard earlier says
when it was last known. The card under it names its state, live value or
maker and number and link. The trash asks FORGET SENSOR? with the sensor's
name and number; ACT forgets it and returns to SENSORS, BACK returns to its
page. MOVE does nothing on these pages but a power meter's and a speed
sensor's. A forgotten sensor is never connected again until it is chosen on
NEARBY.

### By ear

By ear, in the swipe-down sheet or `OPTION AUDIO_NAV ON`, leaves the course to
the ears. While a ride records and follows its course, the screen goes dark
after 10 s, and the turns, off course, back on course and the arrival sound
even with SOUNDS off. A turn does not light the screen; a press or a touch
does, and that first one does nothing else. A pause, the end of the course and
leaving By ear light it again. The switch keeps through a restart, and is off
until the rider turns it on.

The paired iPhone is told each of these events over Bluetooth. The app speaks
it over the music ("In 300 meters, turn left"), so it can say how far and how
sharp, which the buzzer cannot. The app asks iOS for background audio, so it
can speak with the iPhone locked. A phone that was not connected at that moment
is never told: a late turn is a wrong one.

## Bell

Bell, in the swipe-down sheet, lists the bells: Ring and five phrases. MOVE
steps, ACT or a tap rings, and the bell last rung keeps the focus, so it is
one press away. It opens on a ride too, and ringing one there goes back to the
ride. `BELL` rings from the terminal, `BELL PASSING_LEFT` rings a phrase, and
the paired iPhone may `POST /api/bell?say=thanks`. A bell sounds with SOUNDS
off: the rider asked for it.

| Bell | Notes |
| --- | --- |
| Ring | high, high |
| Passing left | high, high, rest, high, high |
| Car back | the alarm, three times |
| Thanks | low, high, high |
| Stopping | high, middle, low |
| Coffee stop | middle, high, rest, middle, high |

## Find the device

Find My Bike Computer, on the iPhone app's Device tab, makes the device beep
every 3 s and flash its whole screen once a second at full light, for a
minute, under TAP TO STOP. A touch or a button stops it and does nothing else.
The phone's Bluetooth has to reach the device, and the device has to be on.
While the bike moves, or a ride records without a speed, it refuses (409), and
it stops as the bike moves off, so the screen never flashes under a rider. `FIND` and `FIND STOP` do the same from the terminal.

## Connect phone

The terminal's `PHONE START` opens a phone session on Tornante's own Wi-Fi
(`PHONE START HOME` on the home network), and `PHONE STOP` ends it. The
phone's page lists the rides, downloads them as FIT files and loads a course
or a workout (see Course and Today's workout). The session also ends
after 10 minutes without a request from the phone, or when a ride starts. A
device without Wi-Fi has no phone feature.

The Tornante iPhone app needs no session. It pairs by iOS Bluetooth pairing
while the device's pairing window is open: while the device holds no bond
and records no ride. To pair another phone, the rider first taps Forget on
the device's Phone page, or forgets the device in the app. The phone and
the device show the same six digits; the rider confirms them on the phone
and the device confirms by itself. From then on the device keeps one
encrypted Bluetooth link with the phone whenever it is near, through rides
too, and answers its requests as they come. While a ride records, the app can
read the status, ring the bell and find the parked bike only; every other request answers 503 `ride` with a `Retry-After`, and the app syncs
once the ride is saved, which is also when the device next tells it to. A
Wi-Fi session takes the phone's requests over while it is open. Only the
bonded phone reads or writes the sync service; a new bond replaces the one
before.

On a device that keeps rides in memory
([Rides kept in memory](#rides-kept-in-memory)), the page marks each
unsaved ride with "Not saved yet: only this phone can keep it." Its
**Download .fit** button then saves the ride in four steps:

1. The page fetches the whole FIT file. Tornante sends it with a receipt, a
   number drawn for this download only.
2. The page checks the file's FIT CRC against the CRC in its last two bytes.
   A short file, a wrong CRC or a missing receipt fails the save.
3. The page hands the file to the phone's browser to keep.
4. The page sends Tornante the receipt and the CRC. Tornante counts the ride as
   saved only when both match the newest download of that ride, so an older
   or cut download confirms nothing.

The page then says "Saved to this phone. Tornante no longer needs to keep it."
Any failure says "Not confirmed:", the reason and "Tornante keeps the ride. Try
again." A saved ride downloads as on any other device.

On such a device the page also shows **Clear rides** under the list, once
the list is read. It empties the journal in memory, so the next 16 rides can
start. With unsaved rides the page says "Confirm on the device." while
Tornante asks LOSE n UNSAVED RIDES?, and "Rides kept." when the rider answers
BACK. A device whose rides survive power-off refuses a clear from the page,
and the page shows no such button.

## Buttons

Three buttons control everything, and each keeps one role on every screen:
BottomRight is ACT, BottomLeft is MOVE and TopLeft is BACK. Touch is a
shortcut for navigation only; [UI](ui.md#input) gives the gestures.

| Button | Home | Sensors | Ride |
| --- | --- | --- | --- |
| BottomRight (ACT) | Open the focused card | Open the focused row (This device opens Battery); on a sensor's page, zero a power meter, check a speed sensor's wheel or ask FORGET SENSOR?; answer a question | Pause, resume; on the NEW FTP sheet, save it |
| BottomLeft (MOVE) | Focus the next card; held 1.5 s: mark the moment (MARK n) | Focus the next row (wraps); on a power meter's page, ask FORGET SENSOR? | Next page (wraps); while paused, the paused screen is one of the pages (a manual pause, or an automatic one without a course, opens on it; an automatic pause on a course opens on the ride page); held 1.5 s: mark the moment (MARK n), except on the workout page during a running step, where it extends the step (+1 MIN, +0.5 KM), and on the map while following a course, where it stops following (COURSE OFF) |
| TopLeft (BACK / MARK) | Turn off, after the TURN OFF sheet confirms, on a device that can turn off | Back a page: SENSORS, then where Sensors opened from | LAP while recording, which during a workout also ends the step (next step); asks END RIDE? while paused; on the NEW FTP sheet, keep the old FTP |

| Button | End ride? | Ride saved |
| --- | --- | --- |
| BottomRight (ACT) | End and save it | Home |
| BottomLeft (MOVE) | Keep the ride, paused | Home |
| TopLeft (BACK) | Keep the ride, paused | Home |

With buttons only, MOVE held for 1.5 s opens the swipe-down sheet in place of
marking, on Home and on the ride pages whose hold has no other job. MOVE then
steps through the tiles, ACT runs one and BACK closes the sheet. Zooming and
dragging the map need touch.

The rider's mark writes the moment into the session trace, so whoever reads
the trace later starts where the rider noticed something. MOVE held for 1.5 s
marks once per hold, while the button is still down, with three middle notes
and a `MARK n` toast that counts the marks since power-on, so it confirms with
SOUNDS OFF too. The hold's first report is an ordinary MOVE; the mark puts
back the page or focus it changed, and the repeats before it change nothing.
The mark names the time of that first report and the page shown before it.
Lists keep their own held MOVE, so nothing marks there. Two
ride pages give the hold the job touch does there: on the workout page during
a running step it extends the step, and on the map while a course is
followed it stops following. Both put the page back as a mark does, and mark
nothing.

Holding TopLeft for 10 s reboots the device from any state, even one that
draws nothing. The device firmware watches for it below Tornante, so a stuck
screen cannot swallow it. The hold's first report still acts as a press
(LAP, or the TURN OFF sheet on Home); a ride in progress resumes as a
recovered ride.

### Di2 hood buttons

E-Tube puts a hood button on a D-Fly channel. Each channel has one job in
Tornante, so the rider chooses which button does what in E-Tube:

| D-Fly channel | Short press | Double press | Long press, and while held |
| --- | --- | --- | --- |
| 1 | Next ride page | Previous ride page | Bell |
| 2 | Lap | Lap | Bell |
| 3 | Bell | Bell | Bell |
| 4 | Previous ride page | Next ride page | Bell |

When Tornante asks something, a short press of channel 1, 2 or 4 answers that
first, always the safe way: TURN OFF? stays on, END RIDE? keeps the ride,
Ride saved goes Home, and a warning toast closes. A toast for a state that
lasts, such as STORAGE ERROR, stays. A hood button never starts, pauses,
resumes or ends a ride, and never turns the device off.

The bell sounds with SOUNDS OFF too. The Di2's first message after it connects
only says where its buttons were, so a press that wakes the Di2 may do
nothing.

## Sounds

Cues are short runs of three notes. Tornante takes the buzzer's patterns of
150 ms or less as low, middle and high notes by pitch, and the longest
pattern of 300 ms or less as the alarm. A buzzer with one short pattern plays
it for every note. Rising runs mean go, falling ones stop.

| Event | Notes |
| --- | --- |
| Ride starts | middle, high |
| Resumes | high |
| Pauses, by hand or automatically | high, middle |
| Riding on while paused by ACT (see Paused) | middle, middle, high |
| Lap | middle |
| Ride saved | low, middle, high |
| Battery low or critical, and BATTERY n LEFT | low, low |
| Workout step's last three seconds | low, once a second |
| Workout step begins, workout ends or a test measures FTP (in place of the lap chime) | high, high |
| A limit broken (HR, power or cadence) | high, high |
| EAT AND DRINK | middle, middle |
| Weather changing, sunset or last light near, or the pacer passed | middle, low |
| Following a course, or back on it | low, high |
| A course's turn 300 m ahead | the notes at the turn, a rest, and the same again |
| 30 m before a left turn | middle, low |
| 30 m before a right turn | low, middle |
| 30 m before a U-turn | low, middle, low |
| Off the course being followed, and once again 15 s later | high, low |
| End of the course reached | high, rest, high, high |
| The rider's bell | see [Bell](#bell) |
| The iPhone looks for the device, every 3 s | alarm, high, alarm, high |
| Vehicle appears behind | the alarm |
| Nearest vehicle near (under 60 m or 7 s), repeating every 1.5 s | low, once |
| Nearest vehicle close (under 30 m or 4 s), repeating every 1 s | middle, once |
| Nearest vehicle passing (under 15 m or 2 s), repeating every 0.5 s | high, once |
| Road empty for 2 s after vehicles (ALL CLEAR setting) | low, high |
| The rider marks a moment (MOVE held 1.5 s) | middle, middle, middle |
| The rider rings the bike bell (BELL) | high, high |

Each note waits for the previous one's guard. A newer cue replaces one that
waits or sounds, and a cue that cannot start within 1 s of its event is
dropped. The radar's cues for vehicles are safety cues: while one waits or
sounds, every other cue is dropped, and only another radar cue replaces it.
SOUNDS OFF mutes every cue but those, the bell (a BELL function key rings
it too) and the search; By ear keeps the
navigation cues too. A rest is 0.4 s of silence.

A bell waits only for a radar cue that sounds, for up to 2 s, then rings to
its end. A vehicle that appears, or comes nearer than the radar last warned,
cuts it; a warning only repeated gives way to it.

Navigation cues (off course, back on course, the turn ahead, the sound at a
turn and the end of the course) wait apart instead. One of each kind waits
until no other cue waits or sounds, however long that takes, and one cut off
by a newer cue waits again. Waiting cues play in this order: off course, back
on course, the sound at a turn, the turn ahead and the end of the course. Each
is dropped once it no longer holds: its turn is passed, the off-course or
back-on-course state it told of has ended, or the end of the course was
reached more than 10 s ago, since a later chime would tell of nothing.

The nearest vehicle sets the radar's pace, by its range or its time to reach
the rider, whichever is nearer. A vehicle holding the rider's speed sounds
only the alarm. When the road empties, the next vehicle sounds the alarm
again.
