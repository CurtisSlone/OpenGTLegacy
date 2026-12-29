GT Legacy CourseRunner (v2)
===========================

Every installed course of GT1 to GT4, drawn by the common renderer (the same one the Showroom and the menu test
use), with overlays from the course's physics record and the course's facts. A viewer only: no driving, no
editing.

Launch
------
Double-click courserunner.exe. A console window opens beside it; it shows the graphics adapter, the installs it
found and any error. The same lines go to courserunner.log in this folder.

Installed content
-----------------
Nothing from a disc ships with it. Courses are read from the ovol_root lines in courserunner.cfg, which point at
the installs on the WSL side, so WSL has to be running. Put a # in front of a line to leave that title out.

Window
------
Left: the course list (every course of every install), a search box, a checkbox per title and a layout filter.
Click a course to load it (a big GT3 or GT4 course takes a few seconds); "< prev" / "next >" or the Left / Right
keys step through the list.
Middle: the course, and a status line under it.
Right: the camera, the overlays (with what each color means) and the facts.

Cameras
-------
  start grid     behind the pole slot, looking down the grid (the view a course opens in)
  overview       the whole course from above, straight down at first (north up)
  free fly       starts where the camera is
  run the line   the camera moves along the racing line (or the longest AI line, or the route)

Controls (when the pointer is over the course, not a panel)
  Overview / start grid   left drag turn, right drag move, wheel zoom (dragging the grid view turns it into an orbit)
  Free fly                left drag look, W A S D move, Q / E down / up, Shift faster
  Run the line            Space pause, wheel faster / slower (also the slider on the right)
  F                       free fly from where the camera is
  Left / Right            previous / next course in the list
"Save shot" writes the course view as a PNG (the view's size) to the shots folder here (or the folder a
"shots = ..." line in courserunner.cfg names).

Overlays
--------
  sections   road triangles colored by route section, and each section's start line
  surfaces   road triangles colored by surface (gray tarmac, red kerb, green grass, ...; GT2 courses carry only the
             codes, so their colors are per code)
  pit        road flagged as pit lane, and the pit AI lines
  walls      the walls raised as fences (red and blue: which side they face)
  grid       grid slots or start points (white: pole)
  sectors    the timing lines (white start / finish, yellow splits) and the disc's own sector sets (cyan: data
             logger lines on GT3)
  ai-lines   the AI lines (red: racing line)
  minimap    the course's map from the disc laid over the world, half see-through (GT2 courses only)
Replay cameras are not in the records yet, so there is no overlay for them.

Facts
-----
"As raced" gives length in kilometers and miles, layout, surface, time of day, reverse, edition, region, pit, grid
and racing line where the records hold them, and says so where they do not. "As stored" lists the records' own
fields.

Not tested before you
---------------------
This was built on Linux and checked offscreen there (every course drawn from the grid camera with every overlay
on). The window, the panels and reading the installs over \\wsl.localhost have not been run on Windows yet. If no
course is listed, courserunner.log says which ovol_root could not be opened.
