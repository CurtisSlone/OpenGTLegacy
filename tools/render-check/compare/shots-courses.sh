#!/bin/bash
# shots-courses.sh OUT: course pictures of another build's course viewer (its line camera at --at meters, 50
# degrees) beside `render-check shot` from the same eye and direction, software adapter, 960x540.
# Lines of $SPOTS: COURSE AT_M. Env as shots-cars.sh (LEGACY_CR: the other course viewer).
set -u
out=$1; mkdir -p "$out/legacy" "$out/gtl" "$out/pairs"
LC=${LEGACY_CR:-$HOME/.cache/FINAL-SWEEP/bin/courserunner}
LD=${LEGACY_DATA:-$HOME/.cache/gt-legacy/drawaudit/legacy-data}
GB=${GTL_BIN:-${CARGO_TARGET_DIR:-target}/release/render-check}
OV=${OVOL:-$HOME/.cache/gt-legacy/ovol}
SBS=${SBS:-$(dirname "$0")/sbs.py}
SPOTS=${SPOTS:-"gt1-mountain 60
gt1-mountain 1500
gt1-highway 600
gt2-laguna 30
gt2-seattle 400
gt2-roma_night 300
gt3-laguna 30
gt3-smtnorth 900
gt3-route5-dry 600
gt4-laguna 30
gt4-trialmt 900
gt4-route5 600
gt4-ss-snow 500"}
ulimit -v 9000000
echo "$SPOTS" | while read -r id at; do
  [ -n "$id" ] || continue
  t=${id%%-*}; n="$id-at$at"
  cam=$(SDL_VIDEO_DRIVER=offscreen VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json LP_NUM_THREADS=2 MALLOC_ARENA_MAX=2 nice -n 19 \
    "$LC" shot --data "$LD" --out "$out/legacy" --ids "$id" --cam line --at "$at" --size 960x540 --name "$n" 2> "$out/legacy/$n.log" | grep '^camera' ; grep '^camera' "$out/legacy/$n.log")
  eye=$(echo "$cam" | head -1 | sed -E 's/.*eye \[([^]]*)\].*/\1/' | tr -d ' ')
  fwd=$(echo "$cam" | head -1 | sed -E 's/.*fwd \[([^]]*)\].*/\1/' | tr -d ' ')
  [ -n "$eye" ] || { echo "$n: no legacy camera"; continue; }
  tgt=$(python3 -I -c "import sys; e=[float(x) for x in sys.argv[1].split(',')]; f=[float(x) for x in sys.argv[2].split(',')]; print(','.join(str(e[i]+12*f[i]) for i in range(3)))" "$eye" "$fwd")
  GTL_RENDER_ADAPTER=software RV_FOV_DEG=50 MALLOC_ARENA_MAX=2 nice -n 19 "$GB" shot "$OV/$t" course "$id" "$out/gtl/$n.png" --size 960x540 --eye "$eye" --target "$tgt" > "$out/gtl/$n.log" 2>&1
  python3 -I "$SBS" "$out/pairs/$n.png" "$out/legacy/$n.png" "$out/gtl/$n.png" 2>/dev/null && echo "$n ok" || echo "$n FAILED"
done
