"""OpenStreetMap base-map features and the multi-zoom map tile pyramid.

The base-map half of an area pack (docs/terrain.md owns the format). Features
come from the same OSM extract as the road graph, are clipped to standard
Web-Mercator tiles at zooms 10..17 and stored with geometry already filtered
and simplified for each zoom. Tiles are small fixed-record blobs that a phone
or the bike can select individually.

Feature classes are stable bytes shared with the device reader. Unknown bytes
are treated as the least detailed class by the renderer.
"""

from __future__ import annotations

import itertools
import math
import struct
import zlib
from dataclasses import dataclass, field

import numpy as np
import osmium

TILE_MAGIC = b'VM'
MAP_VERSION = 1
MAP_HEADER = 32
MAP_LEVEL = 24
MAP_LEVEL_VERSION = 1
MAX_MAP_TILE_BYTES = 96 * 1024
ZOOMS = tuple(range(9, 18))
SIMPLIFY_LOCAL = 64.0
MAX_TILE_COORD = 0xFFFF
# A tile is drawn about 256 px wide. An area under 4 px is noise there.
PIXEL_LOCAL = 256.0
MIN_AREA_LOCAL = 4 * PIXEL_LOCAL**2
# The device keeps 8,192 points for all the tiles of a view. Above this many
# in one tile the builder drops areas, the least useful and smallest first.
TILE_POINTS = 2048
# The device fills an area of at most this many rings.
AREA_RINGS = 16

# Area classes.
AREA_SEA = 1
AREA_WATER = 2
AREA_WOOD = 3
AREA_GREEN = 4
AREA_FARMLAND = 5
AREA_URBAN = 6
AREA_SAND = 7
AREA_LANDUSE = 8
AREA_BUILDING = 9

# Line classes.
LINE_COASTLINE = 1
LINE_RIVER = 2
LINE_CANAL = 3
LINE_STREAM = 4

# Map road classes (separate from the terrain road graph's classes).
ROAD_MOTORWAY = 10
ROAD_TRUNK = 11
ROAD_PRIMARY = 12
ROAD_SECONDARY = 13
ROAD_TERTIARY = 14
ROAD_RESIDENTIAL = 15
ROAD_SERVICE = 16
ROAD_TRACK = 17
ROAD_CYCLEWAY = 18
ROAD_PATH = 19

ROAD_MIN_ZOOM = {
    ROAD_MOTORWAY: 9,
    ROAD_TRUNK: 9,
    ROAD_PRIMARY: 10,
    ROAD_SECONDARY: 11,
    ROAD_TERTIARY: 12,
    ROAD_RESIDENTIAL: 13,
    ROAD_SERVICE: 15,
    ROAD_TRACK: 15,
    ROAD_CYCLEWAY: 13,
    ROAD_PATH: 15,
}
# Areas dropped first when a tile is over TILE_POINTS.
AREA_SHED_ORDER = (
    AREA_BUILDING,
    AREA_LANDUSE,
    AREA_URBAN,
    AREA_FARMLAND,
    AREA_SAND,
    AREA_GREEN,
    AREA_WOOD,
    AREA_WATER,
    AREA_SEA,
)
AREA_MIN_ZOOM = {
    AREA_SEA: 9,
    AREA_WATER: 9,
    AREA_WOOD: 10,
    AREA_GREEN: 10,
    AREA_FARMLAND: 10,
    AREA_URBAN: 11,
    AREA_SAND: 11,
    AREA_LANDUSE: 11,
    AREA_BUILDING: 15,
}
LINE_MIN_ZOOM = {
    LINE_COASTLINE: 9,
    LINE_RIVER: 9,
    LINE_CANAL: 11,
    LINE_STREAM: 13,
}

ROAD_TAGS = {
    'motorway': ROAD_MOTORWAY,
    'motorway_link': ROAD_MOTORWAY,
    'trunk': ROAD_TRUNK,
    'trunk_link': ROAD_TRUNK,
    'primary': ROAD_PRIMARY,
    'primary_link': ROAD_PRIMARY,
    'secondary': ROAD_SECONDARY,
    'secondary_link': ROAD_SECONDARY,
    'tertiary': ROAD_TERTIARY,
    'tertiary_link': ROAD_TERTIARY,
    'unclassified': ROAD_RESIDENTIAL,
    'residential': ROAD_RESIDENTIAL,
    'living_street': ROAD_RESIDENTIAL,
    'road': ROAD_RESIDENTIAL,
    'service': ROAD_SERVICE,
    'track': ROAD_TRACK,
    'cycleway': ROAD_CYCLEWAY,
    'path': ROAD_PATH,
    'footway': ROAD_PATH,
    'pedestrian': ROAD_PATH,
    'bridleway': ROAD_PATH,
    'steps': ROAD_PATH,
}


def road_class(tags) -> int | None:
    highway = tags.get('highway')
    if highway is None or tags.get('area') == 'yes':
        return None
    return ROAD_TAGS.get(highway)


def waterway_class(tags) -> int | None:
    kind = tags.get('waterway')
    if kind in ('river',):
        return LINE_RIVER
    if kind in ('canal',):
        return LINE_CANAL
    if kind in ('stream', 'drain', 'ditch'):
        return LINE_STREAM
    return None


def area_class(tags) -> int | None:
    building = tags.get('building')
    if building is not None and building != 'no':
        return AREA_BUILDING
    natural = tags.get('natural')
    waterway = tags.get('waterway')
    landuse = tags.get('landuse')
    leisure = tags.get('leisure')
    amenity = tags.get('amenity')
    if natural == 'water' or waterway == 'riverbank' or landuse in ('reservoir', 'basin'):
        return AREA_WATER
    if natural == 'sea' or tags.get('place') == 'sea':
        return AREA_SEA
    if natural in ('wood',) or landuse == 'forest':
        return AREA_WOOD
    if (
        leisure in ('park', 'garden', 'playground', 'pitch', 'nature_reserve')
        or landuse in ('grass', 'meadow', 'recreation_ground', 'village_green', 'cemetery', 'allotments', 'orchard')
        or natural in ('grassland', 'scrub', 'heath', 'wetland')
    ):
        return AREA_GREEN
    if landuse == 'farmland':
        return AREA_FARMLAND
    if landuse in ('residential', 'commercial', 'industrial', 'retail', 'military', 'construction', 'railway') or (
        amenity in ('parking', 'school', 'kindergarten', 'university', 'hospital')
    ):
        return AREA_URBAN
    if natural in ('beach', 'sand'):
        return AREA_SAND
    if landuse is not None:
        return AREA_LANDUSE
    return None


def mercator(lat: np.ndarray, lon: np.ndarray) -> np.ndarray:
    """WGS-84 degrees to Web-Mercator normalised [0, 1] x [0, 1]."""
    lat = np.clip(lat, -85.05112878, 85.05112878)
    s = np.sin(np.radians(lat))
    x = (lon + 180.0) / 360.0
    y = 0.5 - np.log((1.0 + s) / (1.0 - s)) / (4.0 * math.pi)
    return np.column_stack((x, y))


def mercator_bbox(bbox: tuple[float, float, float, float]) -> tuple[float, float, float, float]:
    """(south, west, north, east) degrees to a normalised Mercator bbox."""
    south, west, north, east = bbox
    corners = mercator(np.array([south, north]), np.array([west, east]))
    return (
        float(corners[:, 0].min()),
        float(corners[:, 1].min()),
        float(corners[:, 0].max()),
        float(corners[:, 1].max()),
    )


@dataclass
class MapFeature:
    kind: str  # 'area' or 'line'
    cls: int
    min_zoom: int
    rings: list[np.ndarray]  # normalised Web-Mercator rings (area) or one line (line)


@dataclass
class MapTile:
    zoom: int
    x: int
    y: int
    areas: list[tuple[int, list[list[tuple[int, int]]]]] = field(default_factory=list)
    lines: list[tuple[int, list[tuple[int, int]]]] = field(default_factory=list)


@dataclass
class MapLevel:
    zoom: int
    x0: int
    y0: int
    cols: int
    rows: int
    tiles: dict[tuple[int, int], bytes] = field(default_factory=dict)

    def entry_count(self) -> int:
        return self.cols * self.rows


@dataclass
class MapTiles:
    levels: list[MapLevel]


class _Collector(osmium.SimpleHandler):
    def __init__(self, bbox: tuple[float, float, float, float] | None):
        super().__init__()
        self.bbox = bbox
        self.features: list[MapFeature] = []

    def _overlaps(self, lat: np.ndarray, lon: np.ndarray) -> bool:
        if self.bbox is None:
            return True
        south, west, north, east = self.bbox
        return bool(lat.min() <= north and lat.max() >= south and lon.min() <= east and lon.max() >= west)

    def way(self, w):
        tags = w.tags
        cls = road_class(tags)
        if cls is None:
            cls = LINE_COASTLINE if tags.get('natural') == 'coastline' else waterway_class(tags)
        if cls is None:
            return
        lat, lon = [], []
        for node in w.nodes:
            if not node.location.valid():
                return
            lat.append(node.location.lat)
            lon.append(node.location.lon)
        if len(lat) < 2:
            return
        lat_a = np.array(lat, dtype=float)
        lon_a = np.array(lon, dtype=float)
        if not self._overlaps(lat_a, lon_a):
            return
        min_zoom = ROAD_MIN_ZOOM.get(cls, LINE_MIN_ZOOM.get(cls, 10))
        self.features.append(MapFeature('line', cls, min_zoom, [mercator(lat_a, lon_a)]))

    def area(self, a):
        cls = area_class(a.tags)
        if cls is None:
            return
        min_zoom = AREA_MIN_ZOOM.get(cls, 12)
        for outer in a.outer_rings():
            ring = [(node.lat, node.lon) for node in outer]
            if len(ring) < 3:
                continue
            lat_a = np.array([p[0] for p in ring], dtype=float)
            lon_a = np.array([p[1] for p in ring], dtype=float)
            if not self._overlaps(lat_a, lon_a):
                continue
            rings = [mercator(lat_a, lon_a)]
            for inner in a.inner_rings(outer):
                hole = [(node.lat, node.lon) for node in inner]
                if len(hole) >= 3:
                    rings.append(
                        mercator(
                            np.array([p[0] for p in hole], dtype=float),
                            np.array([p[1] for p in hole], dtype=float),
                        )
                    )
            if rings:
                self.features.append(MapFeature('area', cls, min_zoom, rings))


def read_base_features(pbf: str, bbox: tuple[float, float, float, float] | None = None) -> list[MapFeature]:
    """Collect base-map areas and lines from an OSM extract whose bounding
    box meets `bbox` (south, west, north, east)."""
    collector = _Collector(bbox)
    collector.apply_file(pbf, locations=True, idx='flex_mem')
    return collector.features


# --- Clipping and simplification --------------------------------------------


def _clip_edge(points: list[tuple[float, float]], inside, intersect) -> list[tuple[float, float]]:
    if not points:
        return []
    out: list[tuple[float, float]] = []
    previous = points[-1]
    previous_in = inside(previous)
    for current in points:
        current_in = inside(current)
        if current_in:
            if not previous_in:
                out.append(intersect(previous, current))
            out.append(current)
        elif previous_in:
            out.append(intersect(previous, current))
        previous, previous_in = current, current_in
    return out


def clip_ring(ring: np.ndarray, x0: float, y0: float, x1: float, y1: float) -> np.ndarray:
    """Sutherland-Hodgman clip of a ring to an axis-aligned rectangle."""
    points = _closed_ring(ring)
    if len(points) < 3:
        return np.zeros((0, 2))
    for axis, bound, keep_less in ((0, x0, False), (0, x1, True), (1, y0, False), (1, y1, True)):

        def inside(p, axis=axis, bound=bound, keep_less=keep_less):
            return p[axis] <= bound if keep_less else p[axis] >= bound

        def intersect(a, b, axis=axis, bound=bound):
            return _intersection(a, b, axis, bound)

        points = _clip_edge(points, inside, intersect)
        if len(points) < 3:
            return np.zeros((0, 2))
    return np.array(points)


def _closed_ring(ring: np.ndarray) -> list[tuple[float, float]]:
    points = [(float(x), float(y)) for x, y in ring]
    if len(points) > 1 and points[0] == points[-1]:
        points.pop()
    return points


def _intersection(a: tuple[float, float], b: tuple[float, float], axis: int, bound: float) -> tuple[float, float]:
    if a[axis] == b[axis]:
        return (a[0], a[1])
    t = (bound - a[axis]) / (b[axis] - a[axis])
    other = 1 - axis
    return (bound, a[other] + (b[other] - a[other]) * t) if axis == 0 else (a[other] + (b[other] - a[other]) * t, bound)


def clip_line(line: np.ndarray, x0: float, y0: float, x1: float, y1: float) -> list[np.ndarray]:
    """Liang-Barsky clip of a polyline to a rectangle; returns its inside
    pieces as separate polylines."""
    if len(line) < 2:
        return []
    pieces: list[np.ndarray] = []
    current: list[tuple[float, float]] = []
    for a, b in itertools.pairwise(line):
        clipped = _clip_segment((float(a[0]), float(a[1])), (float(b[0]), float(b[1])), x0, y0, x1, y1)
        if clipped is None:
            if len(current) >= 2:
                pieces.append(np.array(current))
            current = []
            continue
        start, end = clipped
        if current and current[-1] == start:
            current.append(end)
        else:
            if len(current) >= 2:
                pieces.append(np.array(current))
            current = [start, end]
        if end != (float(b[0]), float(b[1])):
            if len(current) >= 2:
                pieces.append(np.array(current))
            current = []
    if len(current) >= 2:
        pieces.append(np.array(current))
    return pieces


def _clip_segment(a: tuple[float, float], b: tuple[float, float], x0: float, y0: float, x1: float, y1: float):
    dx = b[0] - a[0]
    dy = b[1] - a[1]
    t0, t1 = 0.0, 1.0
    for p, q in ((-dx, a[0] - x0), (dx, x1 - a[0]), (-dy, a[1] - y0), (dy, y1 - a[1])):
        if p == 0:
            if q < 0:
                return None
            continue
        t = q / p
        if p < 0:
            if t > t1:
                return None
            t0 = max(t0, t)
        else:
            if t < t0:
                return None
            t1 = min(t1, t)
    start = (a[0] + dx * t0, a[1] + dy * t0)
    end = (a[0] + dx * t1, a[1] + dy * t1)
    return start, end


def _simplify(points: list[tuple[float, float]], tolerance: float) -> list[tuple[float, float]]:
    if len(points) < 3:
        return points
    keep = [False] * len(points)
    keep[0] = keep[-1] = True
    stack = [(0, len(points) - 1)]
    while stack:
        first, last = stack.pop()
        if last - first < 2:
            continue
        ax, ay = points[first]
        bx, by = points[last]
        dx, dy = bx - ax, by - ay
        length2 = dx * dx + dy * dy
        worst = -1.0
        at = -1
        for index in range(first + 1, last):
            px, py = points[index]
            if length2 == 0:
                distance = math.hypot(px - ax, py - ay)
            else:
                t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / length2))
                distance = math.hypot(px - (ax + t * dx), py - (ay + t * dy))
            if distance > worst:
                worst = distance
                at = index
        if worst > tolerance:
            keep[at] = True
            stack.append((first, at))
            stack.append((at, last))
    return [point for point, kept in zip(points, keep, strict=True) if kept]


def _simplify_ring(points: list[tuple[float, float]], tolerance: float) -> list[tuple[float, float]]:
    if len(points) < 4:
        return points
    # Split the closed ring at its farthest point from the first, simplify
    # both arcs, and keep the ring closed.
    ax, ay = points[0]
    far = max(range(1, len(points)), key=lambda i: math.hypot(points[i][0] - ax, points[i][1] - ay))
    first = _simplify(points[: far + 1], tolerance)
    second = _simplify([*points[far:], points[0]], tolerance)
    out = first[:-1] + second[:-1]
    return out if len(out) >= 3 else points


def _ring_area(points: list[tuple[int, int]]) -> float:
    pairs = zip(points, [*points[1:], points[0]], strict=True)
    return abs(sum(ax * by - bx * ay for (ax, ay), (bx, by) in pairs)) / 2


# --- Tiles ------------------------------------------------------------------


def _join_lines(lines: list[tuple[int, list[tuple[int, int]]]]) -> list[tuple[int, list[tuple[int, int]]]]:
    """Join lines of one class end to start, so a street of many blocks is
    one polyline that simplifies as a whole."""
    starts: dict[tuple[int, tuple[int, int]], list[int]] = {}
    for index, (cls, points) in enumerate(lines):
        starts.setdefault((cls, points[0]), []).append(index)
    ends = {(cls, points[-1]) for cls, points in lines}
    used = [False] * len(lines)
    joined = []
    # Lines nothing leads into go first, so a chain is walked from its start.
    order = sorted(range(len(lines)), key=lambda i: (lines[i][0], lines[i][1][0]) in ends)
    for index in order:
        if used[index]:
            continue
        used[index] = True
        cls, points = lines[index]
        chain = list(points)
        while True:
            following = next((i for i in starts.get((cls, chain[-1]), ()) if not used[i]), None)
            if following is None:
                break
            used[following] = True
            chain.extend(lines[following][1][1:])
        joined.append((cls, _simplify(chain, SIMPLIFY_LOCAL)))
    return joined


def generalise(tile: MapTile) -> None:
    """Bring a tile to what the device can hold and a rider can see: join
    lines, then coarsen areas up to a pixel, then drop areas, until it has at
    most TILE_POINTS points. Lines are never dropped."""
    tile.lines = _join_lines(tile.lines)
    tile.areas = [
        (cls, [rings[0], *sorted(rings[1:], key=_ring_area, reverse=True)[: AREA_RINGS - 1]])
        for cls, rings in tile.areas
    ]
    for tolerance in (2 * SIMPLIFY_LOCAL, PIXEL_LOCAL):
        points = sum(len(line) for _, line in tile.lines) + sum(len(r) for _, rings in tile.areas for r in rings)
        if points <= TILE_POINTS:
            return
        tile.areas = [(cls, [_simplify_ring(ring, tolerance) for ring in rings]) for cls, rings in tile.areas]
    sizes = [sum(len(ring) for ring in rings) for _, rings in tile.areas]
    excess = sum(sizes) + sum(len(line) for _, line in tile.lines) - TILE_POINTS
    if excess <= 0:
        return
    order = sorted(
        range(len(tile.areas)),
        key=lambda i: (AREA_SHED_ORDER.index(tile.areas[i][0]), _ring_area(tile.areas[i][1][0])),
    )
    dropped = set()
    for index in order:
        if excess <= 0:
            break
        dropped.add(index)
        excess -= sizes[index]
    tile.areas = [area for index, area in enumerate(tile.areas) if index not in dropped]


def _to_local(points: np.ndarray, zoom: int, tx: int, ty: int) -> list[tuple[int, int]]:
    scale = float(1 << zoom)
    out = []
    for x, y in points:
        lx = min(max((x * scale - tx) * MAX_TILE_COORD, 0.0), float(MAX_TILE_COORD))
        ly = min(max((y * scale - ty) * MAX_TILE_COORD, 0.0), float(MAX_TILE_COORD))
        out.append((round(lx), round(ly)))
    return out


def _tile_range(bbox: tuple[float, float, float, float], zoom: int):
    min_x, min_y, max_x, max_y = bbox
    scale = float(1 << zoom)
    limit = (1 << zoom) - 1
    x0 = max(0, min(limit, math.floor(min_x * scale)))
    y0 = max(0, min(limit, math.floor(min_y * scale)))
    x1 = max(0, min(limit, math.ceil(max_x * scale) - 1))
    y1 = max(0, min(limit, math.ceil(max_y * scale) - 1))
    if x1 < x0:
        x1 = x0
    if y1 < y0:
        y1 = y0
    return x0, y0, x1, y1


def build_map_tiles(
    features: list[MapFeature],
    bbox: tuple[float, float, float, float] | None = None,
    zooms: tuple[int, ...] = ZOOMS,
) -> MapTiles:
    """Clip, generalise and encode every feature into Web-Mercator tiles."""
    if bbox is None:
        if not features:
            return MapTiles([])
        mins = np.array([min(float(r[:, 0].min()) for r in f.rings) for f in features])
        maxs = np.array([max(float(r[:, 0].max()) for r in f.rings) for f in features])
        minys = np.array([min(float(r[:, 1].min()) for r in f.rings) for f in features])
        maxys = np.array([max(float(r[:, 1].max()) for r in f.rings) for f in features])
        bbox = (float(mins.min()), float(minys.min()), float(maxs.max()), float(maxys.max()))
    levels = []
    for zoom in zooms:
        x0, y0, x1, y1 = _tile_range(bbox, zoom)
        cols = x1 - x0 + 1
        rows = y1 - y0 + 1
        tile_map: dict[tuple[int, int], MapTile] = {}
        scale = float(1 << zoom)
        for feature in features:
            if zoom < feature.min_zoom:
                continue
            if feature.kind == 'area':
                outer = feature.rings[0]
                fx0 = max(x0, math.floor(float(outer[:, 0].min()) * scale))
                fx1 = min(x1, math.floor(float(outer[:, 0].max()) * scale))
                fy0 = max(y0, math.floor(float(outer[:, 1].min()) * scale))
                fy1 = min(y1, math.floor(float(outer[:, 1].max()) * scale))
                for ty in range(fy0, fy1 + 1):
                    for tx in range(fx0, fx1 + 1):
                        outer_piece = clip_ring(
                            feature.rings[0], tx / scale, ty / scale, (tx + 1) / scale, (ty + 1) / scale
                        )
                        if len(outer_piece) < 3:
                            continue
                        clipped = [_simplify_ring(_to_local(outer_piece, zoom, tx, ty), SIMPLIFY_LOCAL)]
                        if len(clipped[0]) < 3 or _ring_area(clipped[0]) < MIN_AREA_LOCAL:
                            continue
                        for ring in feature.rings[1:]:
                            piece = clip_ring(ring, tx / scale, ty / scale, (tx + 1) / scale, (ty + 1) / scale)
                            if len(piece) >= 3:
                                local = _simplify_ring(_to_local(piece, zoom, tx, ty), SIMPLIFY_LOCAL)
                                if len(local) >= 3 and _ring_area(local) >= MIN_AREA_LOCAL:
                                    clipped.append(local)
                        if not clipped:
                            continue
                        tile = tile_map.setdefault((tx, ty), MapTile(zoom, tx, ty))
                        tile.areas.append((feature.cls, clipped))
            else:
                for line in feature.rings:
                    if len(line) < 2:
                        continue
                    fx0 = max(x0, math.floor(float(line[:, 0].min()) * scale))
                    fx1 = min(x1, math.floor(float(line[:, 0].max()) * scale))
                    fy0 = max(y0, math.floor(float(line[:, 1].min()) * scale))
                    fy1 = min(y1, math.floor(float(line[:, 1].max()) * scale))
                    for ty in range(fy0, fy1 + 1):
                        for tx in range(fx0, fx1 + 1):
                            for piece in clip_line(line, tx / scale, ty / scale, (tx + 1) / scale, (ty + 1) / scale):
                                local = _to_local(piece, zoom, tx, ty)
                                local = _simplify(local, SIMPLIFY_LOCAL)
                                if len(local) < 2:
                                    continue
                                tile = tile_map.setdefault((tx, ty), MapTile(zoom, tx, ty))
                                tile.lines.append((feature.cls, local))
        for tile in tile_map.values():
            generalise(tile)
        encoded = {key: encode_map_tile(tile) for key, tile in tile_map.items()}
        levels.append(MapLevel(zoom, x0, y0, cols, rows, encoded))
    return MapTiles(levels)


def encode_map_tile(tile: MapTile) -> bytes:
    area_count = len(tile.areas)
    line_count = len(tile.lines)
    if area_count > 0xFFFF or line_count > 0xFFFF:
        raise ValueError(f'map tile {tile.zoom}/{tile.x}/{tile.y} has too many features')
    points: list[tuple[int, int]] = []
    rings: list[tuple[int, int]] = []
    areas = bytearray()
    for cls, area_rings in tile.areas:
        first_ring = len(rings)
        for ring in area_rings:
            rings.append((len(points), len(ring)))
            points.extend(ring)
        areas += struct.pack('<BBHI', cls, 0, len(area_rings), first_ring)
    lines = bytearray()
    for cls, line in tile.lines:
        lines += struct.pack('<BBHII', cls, 0, 0, len(points), len(line))
        points.extend(line)
    ring_bytes = b''.join(struct.pack('<II', start, count) for start, count in rings)
    point_bytes = b''.join(struct.pack('<HH', x, y) for x, y in points)
    header = bytearray(MAP_HEADER)
    header[0:2] = TILE_MAGIC
    header[2] = MAP_VERSION
    header[3] = tile.zoom & 0xFF
    struct.pack_into('<II', header, 4, tile.x, tile.y)
    struct.pack_into('<HH', header, 12, area_count, line_count)
    struct.pack_into('<II', header, 16, len(rings), len(points))
    body = bytes(header) + bytes(areas) + bytes(lines) + ring_bytes + point_bytes
    crc = zlib.crc32(body[:24] + b'\0\0\0\0' + body[28:])
    body = body[:24] + struct.pack('<I', crc) + body[28:]
    if len(body) > MAX_MAP_TILE_BYTES:
        raise ValueError(f'map tile {tile.zoom}/{tile.x}/{tile.y} is {len(body)} bytes, over {MAX_MAP_TILE_BYTES}')
    return body


# --- Reading and validation -------------------------------------------------


@dataclass
class DecodedMapTile:
    zoom: int
    x: int
    y: int
    areas: list[tuple[int, list[list[tuple[int, int]]]]]
    lines: list[tuple[int, list[tuple[int, int]]]]


def decode_map_tile(data: bytes) -> DecodedMapTile:
    if len(data) < MAP_HEADER or data[:2] != TILE_MAGIC or data[2] != MAP_VERSION:
        raise ValueError('bad map tile magic')
    zoom = data[3]
    x, y = struct.unpack_from('<II', data, 4)
    area_count, line_count = struct.unpack_from('<HH', data, 12)
    ring_count, point_count = struct.unpack_from('<II', data, 16)
    if zlib.crc32(data[:24] + b'\0\0\0\0' + data[28:]) != struct.unpack_from('<I', data, 24)[0]:
        raise ValueError(f'map tile {zoom}/{x}/{y} CRC mismatch')
    area_off = MAP_HEADER
    line_off = area_off + area_count * 8
    ring_off = line_off + line_count * 12
    point_off = ring_off + ring_count * 8
    if point_off + point_count * 4 != len(data):
        raise ValueError(f'map tile {zoom}/{x}/{y} length mismatch')
    points = [struct.unpack_from('<HH', data, point_off + i * 4) for i in range(point_count)]
    rings = [struct.unpack_from('<II', data, ring_off + i * 8) for i in range(ring_count)]
    lines: list[tuple[int, list[tuple[int, int]]]] = []
    for i in range(line_count):
        cls, _flags, _reserved, start, count = struct.unpack_from('<BBHII', data, line_off + i * 12)
        if start + count > point_count:
            raise ValueError(f'map tile {zoom}/{x}/{y} line outside points')
        lines.append((cls, points[start : start + count]))
    areas: list[tuple[int, list[list[tuple[int, int]]]]] = []
    for i in range(area_count):
        cls, _flags, ring_count_here, first_ring = struct.unpack_from('<BBHI', data, area_off + i * 8)
        if first_ring + ring_count_here > ring_count:
            raise ValueError(f'map tile {zoom}/{x}/{y} area outside rings')
        area_rings = []
        for start, count in rings[first_ring : first_ring + ring_count_here]:
            if start + count > point_count:
                raise ValueError(f'map tile {zoom}/{x}/{y} ring outside points')
            area_rings.append(points[start : start + count])
        areas.append((cls, area_rings))
    return DecodedMapTile(zoom, x, y, areas, lines)
