#!/bin/bash
# shots-cars.sh OUT: car pictures of another build's showroom beside `render-check shot` from the same camera in
# the car's frame (front -z, y up, meters), each tool's own stage light, software adapter.
# env: LEGACY_BIN (the other showroom), LEGACY_DATA (its data folder, read only), GTL_BIN (render-check), OVOL (the
# installs, one folder per title). Pictures and data stay under OUT.
set -u
out=$1; mkdir -p "$out/legacy" "$out/gtl" "$out/pairs"
LB=${LEGACY_BIN:-$HOME/.cache/FINAL-SWEEP/bin/showroom}
LD=${LEGACY_DATA:-$HOME/.cache/gt-legacy/drawaudit/legacy-data}
GB=${GTL_BIN:-${CARGO_TARGET_DIR:-target}/release/render-check}
OV=${OVOL:-$HOME/.cache/gt-legacy/ovol}
SBS=${SBS:-$(dirname "$0")/sbs.py}
CARS=${CARS:-"gt1-arcade-00 gt1-car-058 gt1-car-176 gt2-nr34n gt2-a-a7r gt2-d-pgr gt3-am0006 gt3-ho0068 gt3-ni0026 gt4-niss0007 gt4-asl-0001 gt4-mazd0028"}
ulimit -v 9000000
add() { python3 -I -c "import sys; a=[float(x) for x in sys.argv[1].split(',')]; b=[float(x) for x in sys.argv[2].split(',')]; print(','.join('%.3f'%(a[i]+b[i]) for i in range(3)))" "$1" "$2"; }
for id in $CARS; do
  t=${id%%-*}
  b=$(SDL_VIDEO_DRIVER=offscreen "$LB" bounds --data "$LD" --ids "$id" 2>/dev/null | tail -1)
  c=$(python3 -I -c "import json,sys; j=json.loads(sys.argv[1]); print(','.join('%.3f'%((j['lo'][i]+j['hi'][i])/2) for i in range(3)))" "$b") || continue
  for v in "front34 3.0,0.8,-4.2 0,0,0" "rear34 -3.0,0.8,4.2 0,0,0" "side 5.2,0.2,0 0,0,0" "low 1.9,-0.35,-2.7 0.55,-0.3,-1.25"; do
    set -- $v; name=$1; eye=$(add "$c" "$2"); tgt=$(add "$c" "$3")
    SDL_VIDEO_DRIVER=offscreen VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json LP_NUM_THREADS=2 MALLOC_ARENA_MAX=2 nice -n 19 \
      "$LB" shot --data "$LD" --out "$out/legacy" --ids "$id" --size 640x400 --eye "$eye" --target "$tgt" --fov 35 --floor off --bg 96,96,96 --name "$id-$name" > "$out/legacy/$id-$name.log" 2>&1
    GTL_RENDER_ADAPTER=software MALLOC_ARENA_MAX=2 RV_FOV_DEG=35 nice -n 19 \
      "$GB" shot "$OV/$t" car "$id" "$out/gtl/$id-$name.png" --size 640x400 --eye "$eye" --target "$tgt" > "$out/gtl/$id-$name.log" 2>&1
    python3 -I "$SBS" "$out/pairs/$id-$name.png" "$out/legacy/$id-$name.png" "$out/gtl/$id-$name.png" 2>/dev/null
    echo "$id $name"
  done
done
