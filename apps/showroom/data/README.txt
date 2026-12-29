GT Legacy Showroom (S1), first version
=======================================

Every installed car of GT1, GT2, GT3 and GT4 in one list, drawn in 3D through the common renderer, with its make,
model and spec on the right. It is also the car render check: go through the cars, and flag the ones that look
wrong.

Start: showroom.exe. The cars come from the installs that showroom.cfg names (ovol_root lines; the WSL folders are
read while WSL is running). showroom.log next to the exe says which folders opened and anything that failed.

Left: the car list
  Search box (words in the ID, name, maker or year), a switch per title, a maker filter.
  "< prev" / "next >" or Left / Right (also P / N, Page Up / Page Down) go through the cars the filters show.

Middle: the car
  Views: front, side, three-quarter, rear, top (keys 1 to 5). R resets the view.
  Mouse: left drag turns, right or middle drag pans, the wheel zooms.
  "save shot" (or S): the 3D view as a PNG in the shots folder, named by car, view and the settings changed.
  "flag as broken": adds the car, the view, the settings and the note you typed to shots\flagged.txt.

  Finish switches (each reloads the car; "defaults" puts them back):
    reflections, fade         GT2's reflection passes and their strength (1 = the race's clean car;
                              the menus use 0.667)
    own map / a course        the car's own reflection map, or the one a GT2 course gives its cars
    brake lamps (or B)        the braking variants
    night set                 GT2's night models
    two-sided                 every face from both sides (a winding check)
    light row (masks)         a GT2 course's car light row (0, 1, 2) on the cars' light masks
    light                     default, studio (the menus' light, GT4 at x 2), or a GT3 / GT4 course's car light
    lighting                  the title's rule (GT1 / GT2 unlit, GT3 / GT4 lit), or all lit, or all unlit
    GT3 paint terms           GT3's paint emission, ambient and diffuse (off: base color times the light)
    GT2 tread black           the tread black, as GT2's menus draw it (off: the record's tread color)
    paint, LOD                the car's paints and levels of detail

  The defaults are what render-view draws today. Several are open questions: which of
  these looks is right is for you to say.

Right: make, model and spec
  Maker, model, variant, year, title, content ID; what was drawn (triangles, parts, the converter's notes); then
  every field of the car record except the drawing data. "Real units" shows the values in units (kW / hp,
  N.m, mm, kg, degrees, rpm, km/h, %); "Source" shows them as stored. Click a group to fold it; the filter box
  finds fields by name.

Nothing is written into the installs. User tags and fields over cars are not in this version.
