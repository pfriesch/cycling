# Terrain packs

Host pipeline for the offline road and elevation pack behind Tornante's climb
look-ahead. The design, data sources, licences and pack format are in
[docs/terrain.md](../../docs/terrain.md). It is a hand-run uv project: run it
from the repository root in `nix develop .#python`.

```sh
uv run --project tools/terrain --locked cycling-terrain download            # Geofabrik Chile + Copernicus GLO-30 into .local/terrain
uv run --project tools/terrain --locked cycling-terrain build               # .local/terrain/chile.terrain (about 40 min, 84 MB)
uv run --project tools/terrain --locked cycling-terrain build --pbf FILE --bbox=S,W,N,E # any area, with base-map tiles (pack v4)
uv run --project tools/terrain --locked cycling-terrain build --pbf FILE --route TRACK.gpx --buffer-m 2000 --out area.terrain # a GPX route + buffer
uv run --project tools/terrain --locked cycling-terrain build --no-map      # terrain/roads only (pack v3)
uv run --project tools/terrain --locked cycling-terrain validate .local/terrain/chile.terrain --allow-dead-ends
uv run --project tools/terrain --locked cycling-terrain build --sample --out packages/terrain/tests/data/farellones.terrain
uv run --project tools/terrain --locked cycling-terrain trace packages/terrain/tests/data/farellones.terrain G-21 --out track.csv
uv run --project tools/terrain --locked cycling-terrain course packages/terrain/tests/data/santiago-centro.terrain --start=-33.4378,-70.6505 --out course.gpx
```

Downloads and national packs stay in the ignored `.local/terrain`. The small
Farellones and central-Santiago packs are committed for tests, with their
attribution in
[packages/terrain/tests/data](../../packages/terrain/tests/data/README.md).

By default `build` also extracts OpenStreetMap base-map features (water, sea,
green/landuse, buildings, waterways, coastline and roads) and writes zooms
9–17 as Web-Mercator tiles (see `docs/terrain.md`, "Base-map tiles"). The
`download` command takes `--url` for another Geofabrik extract; a small
example is `.local/terrain/monaco-latest.osm.pbf`.

Combine several area packs into one selectable TERRAIN container:

```sh
uv run --project tools/terrain --locked cycling-terrain areas --out .local/terrain/areas.pack a.terrain b.terrain
```

The device picks the area whose bounds contain the rider's fix (nearest when
outside all); the format is in `docs/terrain.md`.
