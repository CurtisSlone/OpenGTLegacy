GT Legacy: test build
=====================

This is an early test build: the title screen, the tile menu, the Dealerships screen, the tool screens (Showroom,
CourseRunner, OVol Explorer) and free drive: one car on one course on GT2's classic physics (or the port's modern
physics). The car and the course can be GT2's or another installed title's (GT1, GT3, GT4): Arcade Mode in the
menu lists them all.

Files
-----
game.exe          the game
game.cfg          settings: where the installs are (ovol_root lines), text mode, where recordings and logs go
content\game      the game's own files: the menu layout, the background, the logos

Nothing from a disc ships with the game. Fonts, menu pictures, cars and courses are read from the OVol installs
that game.cfg's ovol_root lines name. With none found, the menu runs with a stand-in font and no pictures.

Running
-------
Double-click game.exe, or from a command prompt:

  game.exe                  the window, starting at the title screen
  game.exe --skip-title     the window, starting at the menu
  game.exe --no-record      the window, without recording the session
  game.exe --drive -        free drive: B-10's license car on its own course
  game.exe --drive laguna   free drive on a GT2 course (the name after gt2- in the install's courses folder:
                            laguna, mountain, seattle, grindel, highway, tahiti_t, rev_roma, ...)
  game.exe --drive laguna:12   the same with license demo 12's car (0 to 59)
  game.exe --drive tahiti_t --garage C:\path\to\slot3.gt2s
                            free drive with the current car of a GT2 save's garage (a .gt2s slot file from the
                            port, or a memory card file); the save is only read, never written or copied
  game.exe --drive laguna --physics modern
                            the same on the modern physics (see Physics options)
  game.exe --drive gt4-nurburgring:car:gt3-am0006
                            free drive on another title's course with any installed car: the course and car ids
                            are the ones Arcade Mode shows (gt2-laguna, gt1-highway, gt2-nr33n, gt4-...)

The drive-*.bat files start the common ones.

Title screen
------------
Up and Down pick a row and Cross (Enter, or a click) opens it; the arrows show that the list goes on. Start Game goes on with
your career. New Game and Load Game open the
Saves page: a new career, or one of those you have. Options and Library open their pages; Circle (Esc) goes back to the
title. Exit closes the game. With no disc installed the list starts on Library.

Importing a Gran Turismo 2 save
-------------------------------
Put a copy of the memory card file into the saves folder (.mcr, .mcd, .gme, .vmp, .mcs and others are read). It shows in New
Game under Start with, and in the Garage under Import cars, also while the game runs; one that cannot be used says why.
Its cars come with their parts, settings and colors. Money, licenses and events do not. The file is only read.

Dealer Exclusives
-----------------
GT Mode, Buy Cars, New Cars: 26 models have parts made for them, sold only at their maker's dealer. The car's page says so
under its figures; Square (Tab) shows the parts. To buy one you need a car of that model in the Garage and the license it names.
Each is there about half of the time and the stock changes every 10 career days. Fit it in GT Auto. Turning
graded parts off in Options hides them.

Used Cars
---------
GT Mode, Buy Cars, Used Car Lot: pick a maker, then one of its used cars. The lot changes every 10 career days. GT2's lots are the
disc's own; older GT1, GT3 and GT4 cars stand beside them, priced by age and mileage (the game's own rule). Each car comes in
the paint it has. The color chips need GT2 installed again with this version's installer.

GT Auto
-------
GT Mode, GT Auto: parts and settings for the current car of the Garage. L1 / R1 go between its four pages.
Shop: pick a category, then a part. The stages go across and the makers down; the orange one is on the car. Cross fits a
part you own or asks to buy one. Two parts of one maker and stage share a place: Cross opens them.
Installed: what is on the car, and what you own for it. Cross fits, Start sells. Parts on other cars are not listed.
Settings: Up / Down pick a value, Left / Right change it, and the mouse can drag the bars. Start puts one back, Square the
whole group, Triangle opens three presets.
Machine Test: 400 m, 1000 m and top speed.
An NA tune and a turbo take each other off, and the page asks first.
Engine parts come from fourteen makers in four tiers. Budget costs less and gives a little less power than Gran Turismo 2's
part, Club is about its level, Tuned and Works are better. Each maker is good at one thing. Budget and Club are always for
sale; the others change every 10 career days. Two or three parts of one maker on the car add a little more. Bonuses on
power and torque are smaller on the lower stages, and some work in one part of the revs only: low, middle or high. New parts
lists the ones that can go on the car now.
Turbos and NA tunes of a maker go stage by stage: for its stage 3 you need its stages 1 and 2 for that car. Gran Turismo 2's
own turbos and NA tunes are no longer sold. Those you have stay, fit and sell as before.
The pictures need Gran Turismo 2 and 3 installed again with this version's installers; without them the page has plain boxes.

Events
------
GT Mode, Go Race: a row for each league, Open to Master, then Endurance. The Open and Amateur Leagues have 23 events each of their own, with
cars and courses of every game you have installed; none asks for a license. Legacy Races has each game's own lists: GT League,
Events, Endurance and Rally, GT2's first. L1 / R1 change the page, Cross enters with the
current car of the Garage, Triangle shows the next prize car. Entering costs a day. Prize money is paid at every finish; an event with
one prize car gives it on the first win, the others give one of their cars per win. An event with a
license word needs that license or a higher one. A rally of Gran Turismo 2 needs dirt tires on the car (GT Auto) and is a run against one ghost, a lap GT2's developers drove; only
first place pays. Your opponents come from the cars of every game you have installed, matched to be about as fast as
GT2's own and to fit the event (wagons in a wagon race, French cars in a French one); so do the rivals of an Arcade Single Race and of Split Screen; Options > Game > Mixed fields (mixed-fields = off in game.cfg) gives GT2's own opponents back. The events need GT2 installed again with this version's installer.
Endurance races wear the tires, those of GT1, GT3 and GT4 too. For new ones drive into the pit road: the game takes the car to its box and
gives it back on the way out (no button; not on the last lap). The courses of Gran Turismo 1, 3 and 4 need
those games installed again with this version's installer, which now makes their racing lines and pit lanes; until then the
game says so at their events and in Arcade.

Square goes on to the events of the next game installed (Gran Turismo, 3 and 4), which open with the same licenses. A cup
of theirs is a set of single races: win them all and its car is yours. No single prize is above 500,000 Cr., and a prize
car sells for no more than that. Rallies of Gran Turismo 3 and 4 are raced against one rival on the road. Where they ask for
dirt tires, for snow as well, buy them at GT Auto; rally cars can too. Events marked "Not yet" cannot be raced: missions,
races by the clock of more than two hours and a few courses the opponents cannot drive. On these games' courses an
opponent that has stood still for 15 seconds is put back on the road.

Licenses
--------
GT Mode, License Center: GT2's six licenses of ten tests, a page each (L1 / R1). Cross starts the highlighted test in
its own car, Square plays the developers' demonstration of it, Triangle shows the test's car and the license's prize car. Passing all
ten gives the license and opens the next one; ten golds give its prize car. On the results Square tries again. The first
start of a test costs a day, trying again does not.

Arcade Mode
-----------
Arcade Mode on the menu's left column opens the race card: Single Race, Time Trial or Rally, a course, a car and the
setting chips. The course and car pickers list every installed car and the mode's courses: Rally lists the dirt and
snow courses, Single Race and Time Trial the paved ones. L1 / R1 (Q / E) change the title, Cross (Enter) picks,
Circle (Esc) goes back. Time Trial and Rally are driven alone against the clock and can show the ghost of your best lap. Exit and
the results come back to the card. The physics chip starts at the one in game.cfg (the physics line).

Split Screen is for two to four players on one screen. In its lobby, Cross on a free controller (or Enter on the
keyboard) joins. Everyone picks a car (Cross) and says ready (Triangle); Player 1 also sets the course, the laps, the
computer's cars (Rivals; six cars in all). Two players share the screen top
and bottom, three and four have a quarter each. Any player can pause. The race ends when every player has finished.

Cars and courses from GT1, GT3 and GT4 are fitted to GT2's physics as the port fits them (the port's import
rules): a car gets its own GT2 car rows from its specs, with a GT2 car of the same size and power as the stand-in
for what its record does not give; a course is scaled and placed as the port places it. Some records cannot be
fitted yet (GT1 cars with no specs, GT1 arcade bodies, three-wheelers): picking one shows why at the top of the
car list. Imported cars draw without separate wheels, and imported courses without their own lighting.

Free drive
----------
The car is one of GT2's license demo cars on its stored setup, a car picked in Arcade Mode (stock setup,
automatic), or with --garage (or a "garage = PATH" line in game.cfg) the current car of a GT2 save with all its
parts and settings, built by GT2's own car builder. A plain text line for speed, gear, rpm, lap and
time. Free drive has no tire wear.
The game runs 30 times a second; the car and the camera are drawn between the last two of those
steps at the display's own rate, so the picture is one step (1/30 s) behind.

The controller works as in the earlier port's "original (test)" launcher: it is a PlayStation pad to GT2,
and GT2's own controller setup decides what each button does. With GT2's default setup on a DualShock in analog
mode: left stick steer, Cross accelerate, Square brake, R2 shift up, L2 shift down, Circle handbrake, Triangle
reverse, R1 change the view, L1 look back, Start pause (Continue or Exit). Select+R1 is the next song, Select+L1 the one
before (. and , on the keyboard). Select+R3 is the ANALOG button: in
digital mode the D-pad and the left stick steer. Keyboard: Up or W accelerate, Down or S brake, Left / Right or
A / D steer, E / Q shift up / down, Space handbrake, R reverse, V change the view, C look back, Esc pause; arrows and Enter in the pause menu.
The keyboard plays as the port's keyboard does (these keys press the same pad buttons), as a digital pad when no
controller is in; with a controller in analog mode the keyboard's steering does nothing, as in the port. Exit
shows the results (laps, top speed, best lap); Cross, Circle or Start goes back (to the menu).

Options
-------
The menu's Options item sets the physics, the units, the players' controls, the picture and the sound, and writes
them to game.cfg. Each of the four players has a tab. Its first row is what the player plays with: a controller or
the keyboard (players 2 to 4 also none), and the rows below are that device's buttons or keys. One player at a time
has the keyboard: when another picks it, the page says who lost it and what that player has now. Until player 1
chooses, the first controller and the keyboard both drive, as before. Players 2 to 4 are for split screen; its lobby
gives each player the device he joins with, with that player's buttons from here.
To set a button or a key: Cross on its row, then the button or the key; Start (Esc) leaves it as it is. One already
in use changes places with it. The arrows, Enter and Esc always work the menus. "Held now" shows what the player
holds, to try it out. A controller that is turned off in a race pauses it. A trigger (or a
stick) as the throttle or the brake gives part throttle. The sections below are the same settings as lines in
game.cfg, and a few more.

Controller options
------------------
Lines in game.cfg (or the same as flags: --pad dualshock and so on). The defaults are the port launcher's
(--pad dualshock --analog on --stick-shape gt2, both groups at deadzone=0.05,sens=1,curve=1, axes auto):

  pad = dualshock            digital, dualshock or negcon (a Namco neGcon: left stick X twist, R2 I, L2 II;
                             Cross / Square / L1 press I / II / L fully, as the port)
  analog = on                a DualShock's ANALOG mode at the start (Select+R3 switches it while driving)
  stick-shape = gt2          gt2: any stick movement past a small dead zone reaches GT2 (GT2's own dead zone is
                             skipped) and the rest of the throw spreads to the ends; off: the stick as it is
  stick-steer = deadzone=0.05,sens=1,curve=1,axis=auto
                             the steering axis: dead zone (fraction of the throw, 0 to 0.9), sensitivity (gain,
                             0.1 to 10), curve (exponent, 0.2 to 5; above 1 finer near the center), axis (auto:
                             GT2's controller setup, or rx, ry, lx, ly)
  stick-pedals = deadzone=0.05,sens=1,curve=1,axis=auto
                             the same for throttle and brake on a stick half (GT2's default setup has them on
                             buttons; a setup with them on the right stick uses this)
  controller-setup = gt2     gt2: GT2's default controller setup; garage: player 1's setup from the --garage save
  camera-lag = save          how the chase camera trails the car: save: the save's Chase View option (what GT2
                             and the port use; 0 with no save), 0: follows the car's body, 1: follows the
                             direction the car travels (swings more in a slide)
  vibration = medium         off, low, medium or high (Options, Controllers)
  playstation-pads = on      on: PlayStation 5 and PlayStation 4 controllers are read directly on Windows, by USB and
                             Bluetooth; off: only through another program (Steam, DS4Windows)
  row-digital, row-analog, trigger-axes
                             the buttons, as the Options page writes them
  garage = PATH              the save for free drive (as --garage)

The port's options page saves only the steering group: if you changed it there, your port options.txt has the
values (for example a steer dead zone of 0.02 is "stick-steer = deadzone=0.02" here). Each recording keeps the
options it ran with (controls.cfg in its -start folder), so a replay needs neither game.cfg nor the save.

Physics options
---------------
Lines in game.cfg (or flags: --physics modern and so on). Each recording keeps them (controls.cfg in its -start
folder), so a replay runs on the physics it was recorded with:

  physics = classic          classic: the physics of Gran Turismo 2; amateur, professional, master: below; modern:
                             the modern- lines here.
                             Options, the pause menu and the Arcade card's Physics chip go through the levels:
                             classic; amateur (GT3's handling at 60 steps a second, with a little extra grip);
                             professional (from GT3's handling toward a real car's, at 120; races start on cold
                             tires, which wear slowly); master (nearest to a real car, at 360; walls cost more
                             speed, tires wear slowly and grip best warm: the tire panel shows blue cold, green
                             right, red too hot)
  modern-defaults = 13       which generation of the modern defaults (1 to 13; 13 is the current one)
  modern-rate = 120          modern steps per second (60, 120, 150, 300, 360 or 600)
  modern-set = NAME=VALUE,...
                             single modern settings by name, as the port's GT2_MODERN_* settings (for example
                             modern-set = stab_model=gt2,asc=off); empty: the defaults. A value out of
                             its range is refused with a message

Players, as Options writes them (a line that is wrong is left out, and the menu and game.log say so):

  p1-device = any            any (the first controller and the keyboard, until Options is used), keyboard, pad1 to pad4
  p2-device = none           none, keyboard, pad1 to pad4 (the same for p3 and p4)
  p1-keys = throttle=KeyW    a player's keys, CONTROL=KEY, commas between, KEY+KEY for two
  p2-row-analog, ...         the controller's lines above for players 2 to 4, with p2-, p3- or p4- before the name

drive-camaro-tahiti-modern.bat runs the camaro bat's drive on modern physics.

Picture options
---------------
Lines in game.cfg (or flags: --interp off and so on). They change how pictures are shown, not the game:

  interp = on                on: the car and camera are drawn between the last two game steps at the display's
                             rate; off: each step is drawn as it is, once (30 pictures a second, as the port's
                             interp=off)
  present = vsync            vsync: wait for the display's refresh; immediate: show each picture when done (with
                             a VRR display the display follows the game, as the port on VRR); mailbox: the newest
                             picture at each refresh. A mode the system does not offer falls back to the nearest
                             one; game.log says which mode was used.
  frame-rate = 60            the most pictures drawn a second: 30 to 1000, or off for no limit. With present =
                             immediate the game also stays a little under the display's own rate, which a VRR
                             display needs to follow it. Off with immediate runs the graphics card at full load
  fullscreen = off           on: the game opens in full screen. F11, Alt+Enter and Options, Display change this line;
                             without the line it opens in a window

drive-camaro-tahiti-legacy-style.bat runs with interp off and present immediate, to compare with the port.
Setting GTL_FRAMELOG=FILE writes one line of frame timing per race picture (the camaro bats set it).

Controls
--------
Controller: D-pad or left stick move, Cross select, Circle back, L1 / R1 previous / next page, Start. Buttons have
their PlayStation names everywhere. On an XInput controller, by place: A is Cross, B Circle, X Square, Y Triangle,
LB / RB are L1 / R1, LT / RT are L2 / R2 and Back is Select (by place, not by letter).
Keyboard: arrows move, Enter or Space select, Esc or Backspace back, Q / E previous / next page.
Mouse: point and click, right click back, wheel to change pages.
F11 or Alt+Enter: full screen on / off, kept for the next start (Options, Display has it too). Esc on a tool screen: back to the menu.

What it writes
--------------
game-error.txt             why the game had to close, when it did (also opened in Notepad)
game-error.log             the log of that session
game.log, game-tools.log   what happened this run (emptied at each start). A normal end writes "game ended" as
                           the last line; a crash in the game writes "panic ..." with a backtrace, a graphics
                           error "wgpu error ..." or "device lost ...". A log that stops with none of these lines
                           ended outside the game's reach (the graphics driver, or the system closed it).
recordings\               one recording per session: game-<date>-<time>.rec (every tick's input and a check of
                           the game state every second) and game-<date>-<time>-start\ (the files it started from)
shots\                     tool screen pictures

Please send game.log and the session's recording (the .rec file and its -start folder) with any report. A
recording can be played back to the same game state with:

  game.exe --replay recordings\game-<date>-<time>.rec

which prints EXACT when the playback matches what was recorded.
