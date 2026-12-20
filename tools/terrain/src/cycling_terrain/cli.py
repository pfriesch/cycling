"""cycling-terrain: download sources, build and validate terrain packs.

Big inputs and outputs belong in ignored `.local/terrain/`. Only the small
sample pack under `packages/terrain/tests/data/` is committed.
"""

from __future__ import annotations

import argparse
import datetime
import json
import sys
import time
import urllib.request
from pathlib import Path

import osmium

from . import areas, basemap, course, graph, osm, pack, route, trace
from . import dem as dem_module

GEOFABRIK = 'https://download.geofabrik.de/south-america/chile-latest.osm.pbf'
OSM_ATTRIBUTION = (
    'Base map and road data (c) OpenStreetMap contributors, available under the Open Database License (ODbL) 1.0: '
    'https://www.openstreetmap.org/copyright. This pack is a derived database under the ODbL; '
    'tools/terrain in https://github.com/patrikduksin/cycling rebuilds it from the OSM extract named below.'
)
# Mainland Chile with its Andean border roads (Rapa Nui and Juan Fernandez need their own packs).
CHILE = (-56.0, -76.0, -17.4, -66.0)
# The committed sample: the Farellones road (G-21) from Corral Quemado up to Farellones, Santiago.
SAMPLE = (-33.40, -70.49, -33.33, -70.27)
DEFAULT_TILE = 15_625  # 1/64 degree


def bbox(text: str) -> tuple[float, float, float, float]:
    values = tuple(float(v) for v in text.split(','))
    if len(values) != 4 or values[0] >= values[2] or values[1] >= values[3]:
        raise argparse.ArgumentTypeError('bbox is south,west,north,east')
    return values  # type: ignore[return-value]


def osm_timestamp(pbf: Path) -> tuple[int, str]:
    reader = osmium.io.Reader(str(pbf), osmium.osm.osm_entity_bits.NOTHING)
    stamp = reader.header().get('osmosis_replication_timestamp', '')
    reader.close()
    if stamp:
        when = datetime.datetime.fromisoformat(stamp.replace('Z', '+00:00'))
        return int(when.timestamp()), f'osm {when:%Y-%m-%d}'
    return int(pbf.stat().st_mtime), f'osm {pbf.name[:24]}'


def download(args) -> int:
    args.cache.mkdir(parents=True, exist_ok=True)
    target = args.cache / Path(args.url).name
    if not target.exists():
        print(f'downloading {args.url}', file=sys.stderr)
        partial = target.with_suffix('.partial')
        urllib.request.urlretrieve(args.url, partial)
        partial.rename(target)
    dem = dem_module.Dem(args.cache / 'dem')
    keys = dem.keys(*args.bbox)
    for number, key in enumerate(keys, 1):
        dem.tile(key)
        dem.tiles.clear()
        print(f'dem {number}/{len(keys)} {dem_module.tile_name(*key)}', file=sys.stderr)
    return 0


def build(args) -> int:
    started = time.monotonic()
    bbox = args.bbox
    if args.route is not None:
        if args.buffer_m < 0:
            print('--buffer-m must not be negative', file=sys.stderr)
            return 2
        bbox = route.route_bounds(args.route, args.buffer_m)
        print(
            'route bbox {:.6f},{:.6f},{:.6f},{:.6f}'.format(*bbox),
            file=sys.stderr,
        )
    grid = graph.Grid.around(*bbox, args.tile)
    # Every way that touches a tile of the grid, so border tiles are whole.
    ways = osm.read_ways(str(args.pbf), grid.bounds())
    print(f'{len(ways)} ways in {time.monotonic() - started:.0f}s', file=sys.stderr)
    dem = dem_module.Dem(args.dem, offline=args.offline)
    edges = graph.build_edges(ways, dem)
    print(f'{len(edges)} edges in {time.monotonic() - started:.0f}s', file=sys.stderr)
    tiles = graph.cut_into_tiles(edges, grid)
    map_tiles = None
    if not args.no_map:
        features = basemap.read_base_features(str(args.pbf), grid.bounds())
        print(f'{len(features)} base-map features in {time.monotonic() - started:.0f}s', file=sys.stderr)
        map_tiles = basemap.build_map_tiles(features, basemap.mercator_bbox(grid.bounds()))
        print(
            f'{sum(len(level.tiles) for level in map_tiles.levels)} map tiles in {time.monotonic() - started:.0f}s',
            file=sys.stderr,
        )
    created, source = osm_timestamp(args.pbf)
    attribution = f'{OSM_ATTRIBUTION} Source: {source}.\n{dem_module.ATTRIBUTION}\n'
    blob = pack.encode_pack(tiles, attribution, source, created, map_tiles)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(blob)
    stats = pack.validate(blob)
    stats['seconds'] = round(time.monotonic() - started)
    print(json.dumps(stats))
    return 0


def trace_road(args) -> int:
    points = trace.road(args.pack.read_bytes(), args.road)
    if not points:
        print(f'no road {args.road!r} in the pack', file=sys.stderr)
        return 1
    args.out.write_text(trace.csv(points))
    return 0


def course_gpx(args) -> int:
    points = course.walk(args.pack.read_bytes(), args.start, args.km * 1000, args.seed)
    if len(points) < 2:
        print('no rideable road near the start', file=sys.stderr)
        return 1
    args.out.write_text(course.gpx(args.name, points))
    return 0


def point(text: str) -> tuple[float, float]:
    values = tuple(float(v) for v in text.split(','))
    if len(values) != 2:
        raise argparse.ArgumentTypeError('a point is lat,lon')
    return values


def build_areas(args) -> int:
    items = [(path.stem, path.read_bytes()) for path in args.packs]
    blob = areas.encode_container(items)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(blob)
    entries = areas.read_container(blob)
    print(
        json.dumps(
            {
                'bytes': len(blob),
                'areas': [
                    {
                        'name': entry.name,
                        'offset': entry.offset,
                        'length': entry.length,
                        'south': entry.south,
                        'west': entry.west,
                        'north': entry.north,
                        'east': entry.east,
                    }
                    for entry in entries
                ],
            }
        )
    )
    return 0


def validate(args) -> int:
    blob = args.pack.read_bytes()
    try:
        stats = pack.validate(blob)
    except ValueError as error:
        print(f'invalid: {error}', file=sys.stderr)
        return 1
    header = pack.read_header(blob)
    stats.update(
        source=header.source,
        rows=header.rows,
        cols=header.cols,
        tile_udeg=header.tile,
        south=header.south,
        west=header.west,
    )
    print(json.dumps(stats))
    if args.attribution:
        print(header.attribution)
    return 0 if stats['unmatched_portals'] == 0 or args.allow_dead_ends else 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog='cycling-terrain', description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    local = Path('.local/terrain')

    p = sub.add_parser('download', help='fetch the Chile OSM extract and the DEM tiles for a bbox')
    p.add_argument('--cache', type=Path, default=local)
    p.add_argument('--bbox', type=bbox, default=CHILE)
    p.add_argument('--url', default=GEOFABRIK, help='OSM PBF URL to download')
    p.set_defaults(run=download)

    p = sub.add_parser('build', help='build a pack from an OSM extract and the DEM cache')
    p.add_argument('--pbf', type=Path, default=local / 'chile-latest.osm.pbf')
    p.add_argument('--dem', type=Path, default=local / 'dem')
    p.add_argument('--bbox', type=bbox, default=CHILE)
    p.add_argument('--route', type=Path, help='GPX track/route; its buffered bounds replace --bbox')
    p.add_argument('--buffer-m', type=float, default=2_000.0, help='buffer around --route in metres')
    p.add_argument('--tile', type=int, default=DEFAULT_TILE, help='tile size in micro-degrees')
    p.add_argument('--offline', action='store_true', help='never download DEM tiles; missing ones are sea level')
    p.add_argument('--sample', action='store_const', dest='bbox', const=SAMPLE, help='the committed sample bbox')
    p.add_argument('--no-map', action='store_true', help='write a v3 terrain-only pack without base-map tiles')
    p.add_argument('--out', type=Path, default=local / 'chile.terrain')
    p.set_defaults(run=build)

    p = sub.add_parser('areas', help='combine area packs into one selectable TERRAIN container')
    p.add_argument('--out', type=Path, default=local / 'areas.pack')
    p.add_argument('packs', type=Path, nargs='+')
    p.set_defaults(run=build_areas)

    p = sub.add_parser('validate', help='check a pack and print its statistics')
    p.add_argument('pack', type=Path)
    p.add_argument('--attribution', action='store_true', help='print the attribution it carries')
    p.add_argument('--allow-dead-ends', action='store_true', help='accept roads that end on a tile boundary')
    p.set_defaults(run=validate)

    p = sub.add_parser('trace', help="write a named road's longest chain as a lat,lon,elevation track")
    p.add_argument('pack', type=Path)
    p.add_argument('road', help='its ref or name, for example G-21')
    p.add_argument('--out', type=Path, required=True)
    p.set_defaults(run=trace_road)

    p = sub.add_parser('course', help="write a synthetic GPX course along a pack's streets")
    p.add_argument('pack', type=Path)
    p.add_argument('--start', type=point, required=True, help='lat,lon; the course starts at the junction nearest it')
    p.add_argument('--km', type=float, default=6.0)
    p.add_argument('--seed', type=int, default=1, help='picks the legs and turns')
    p.add_argument('--name', default='Synthetic course')
    p.add_argument('--out', type=Path, required=True)
    p.set_defaults(run=course_gpx)

    args = parser.parse_args(argv)
    return args.run(args)


if __name__ == '__main__':
    raise SystemExit(main())
