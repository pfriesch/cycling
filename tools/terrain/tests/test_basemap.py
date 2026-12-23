"""Base-map feature extraction, tiling and pack v4 rules on synthetic input."""

import itertools

import numpy as np
import pytest

from cycling_terrain import basemap, pack
from cycling_terrain.graph import Grid, Tiles

BBOX = (-33.44, -70.66, -33.43, -70.65)


def ring(lat, lon):
    return basemap.mercator(np.array(lat), np.array(lon))


def test_base_map_tags_become_classes_and_zoom_thresholds():
    assert basemap.area_class({'natural': 'water'}) == basemap.AREA_WATER
    assert basemap.area_class({'landuse': 'reservoir'}) == basemap.AREA_WATER
    assert basemap.area_class({'natural': 'wood'}) == basemap.AREA_WOOD
    assert basemap.area_class({'leisure': 'park'}) == basemap.AREA_GREEN
    assert basemap.area_class({'landuse': 'farmland'}) == basemap.AREA_FARMLAND
    assert basemap.area_class({'landuse': 'residential'}) == basemap.AREA_URBAN
    assert basemap.area_class({'building': 'yes'}) == basemap.AREA_BUILDING
    assert basemap.area_class({'landuse': 'military'}) == basemap.AREA_URBAN
    assert basemap.area_class({'highway': 'path'}) is None
    assert basemap.road_class({'highway': 'primary'}) == basemap.ROAD_PRIMARY
    assert basemap.road_class({'highway': 'residential', 'area': 'yes'}) is None
    assert basemap.road_class({'highway': 'steps'}) == basemap.ROAD_PATH
    assert basemap.waterway_class({'waterway': 'river'}) == basemap.LINE_RIVER
    assert basemap.waterway_class({'waterway': 'riverbank'}) is None
    assert basemap.AREA_MIN_ZOOM[basemap.AREA_BUILDING] == 15
    assert basemap.ROAD_MIN_ZOOM[basemap.ROAD_PRIMARY] < basemap.ROAD_MIN_ZOOM[basemap.ROAD_RESIDENTIAL]


def test_rings_and_lines_are_clipped_to_a_tile():
    clip = basemap.clip_ring(
        np.array([[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]),
        0.5,
        0.5,
        1.5,
        1.5,
    )
    assert len(clip) >= 3
    assert clip[:, 0].min() >= 0.5 and clip[:, 0].max() <= 1.5
    assert clip[:, 1].min() >= 0.5 and clip[:, 1].max() <= 1.5
    pieces = basemap.clip_line(np.array([[-1.0, 1.0], [2.0, 1.0]]), 0.0, 0.0, 1.0, 1.0)
    assert len(pieces) == 1
    assert pieces[0][0].tolist() == [0.0, 1.0]
    assert pieces[0][-1].tolist() == [1.0, 1.0]


def test_multi_zoom_tiles_filter_by_min_zoom_and_round_trip():
    water = basemap.MapFeature(
        'area',
        basemap.AREA_WATER,
        9,
        [ring([-33.435, -33.435, -33.434, -33.434], [-70.655, -70.654, -70.654, -70.655])],
    )
    building = basemap.MapFeature(
        'area',
        basemap.AREA_BUILDING,
        15,
        [ring([-33.435, -33.435, -33.434, -33.434], [-70.655, -70.654, -70.654, -70.655])],
    )
    line = basemap.MapFeature(
        'line',
        basemap.LINE_RIVER,
        9,
        [ring([-33.435, -33.434], [-70.655, -70.654])],
    )
    tiles = basemap.build_map_tiles([water, building, line], basemap.mercator_bbox(BBOX))
    assert [level.zoom for level in tiles.levels] == list(basemap.ZOOMS)
    for level in tiles.levels:
        assert level.tiles, f'zoom {level.zoom} has features'
        assert all(level.x0 <= x < level.x0 + level.cols for x, _ in level.tiles)
        assert all(level.y0 <= y < level.y0 + level.rows for _, y in level.tiles)
        for blob in level.tiles.values():
            decoded = basemap.decode_map_tile(blob)
            assert decoded.zoom == level.zoom
            for cls, rings in decoded.areas:
                assert cls in (basemap.AREA_WATER, basemap.AREA_BUILDING)
                assert len(rings[0]) >= 3
                if level.zoom < 15:
                    assert cls != basemap.AREA_BUILDING
            for cls, points in decoded.lines:
                assert cls == basemap.LINE_RIVER
                assert len(points) >= 2
            for _cls, rings in decoded.areas:
                for points in rings:
                    assert all(0 <= x <= 65535 and 0 <= y <= 65535 for x, y in points)


def test_pack_v4_carries_map_tiles_and_rejects_corruption():
    water = basemap.MapFeature(
        'area',
        basemap.AREA_WATER,
        9,
        [
            ring([-33.435, -33.435, -33.434, -33.434], [-70.655, -70.654, -70.654, -70.655]),
            ring([-33.4347, -33.4347, -33.4345, -33.4345], [-70.6547, -70.6543, -70.6543, -70.6547]),
        ],
    )
    tiles = basemap.build_map_tiles([water], basemap.mercator_bbox(BBOX))
    grid = Grid.around(*BBOX, 15_625)
    blob = pack.encode_pack(Tiles(grid), 'test attribution', 'test', 0, tiles)
    header = pack.read_header(blob)
    assert header.version == pack.MAP_VERSION
    stats = pack.validate(blob)
    assert stats['map_levels'] == len(basemap.ZOOMS)
    assert stats['map_tiles'] > 0
    assert stats['map_max_tile_bytes'] <= basemap.MAX_MAP_TILE_BYTES

    corrupt = bytearray(blob)
    corrupt[-1] ^= 0xFF
    with pytest.raises(ValueError):
        pack.validate(bytes(corrupt))

    decoded = basemap.decode_map_tile(next(iter(tiles.levels[-1].tiles.values())))
    assert any(len(rings) == 2 for _cls, rings in decoded.areas)
    with pytest.raises(ValueError):
        basemap.decode_map_tile(b'{}\0' * 40)


def test_a_v3_terrain_only_pack_stays_v3():
    grid = Grid.around(*BBOX, 15_625)
    blob = pack.encode_pack(Tiles(grid), 'test', 'test', 0)
    header = pack.read_header(blob)
    assert header.version == pack.VERSION
    assert header.map_level_count == 0
    stats = pack.validate(blob)
    assert 'map_tiles' not in stats


def test_simplification_keeps_endpoints_and_rings():
    points = [(0.0, 0.0), (10.0, 0.01), (20.0, 0.0)]
    assert basemap._simplify(points, 1.0) == [points[0], points[-1]]
    ring_points = [(0.0, 0.0), (10.0, 0.01), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)]
    simplified = basemap._simplify_ring(ring_points, 1.0)
    assert len(simplified) >= 3
    assert len(basemap._simplify_ring(ring_points[:3], 1.0)) == 3


def test_an_area_container_keeps_each_pack_and_its_bounds():
    from cycling_terrain import areas

    grid = Grid.around(*BBOX, 15_625)
    first = pack.encode_pack(Tiles(grid), 'first', 'test', 0)
    second = pack.encode_pack(Tiles(grid), 'second', 'test', 0)
    blob = areas.encode_container([('first', first), ('second', second)])
    entries = areas.read_container(blob)
    assert [entry.name for entry in entries] == ['first', 'second']
    assert all(entry.offset % 512 == 0 for entry in entries)
    assert all(entry.contains(entry.south, entry.west) for entry in entries)
    assert blob[entries[0].offset : entries[0].offset + entries[0].length] == first
    assert blob[entries[1].offset : entries[1].offset + entries[1].length] == second
    corrupt = bytearray(blob)
    corrupt[-1] ^= 0xFF
    with pytest.raises(ValueError):
        areas.read_container(bytes(corrupt))
    with pytest.raises(ValueError):
        areas.encode_container([])


def square(x, y, side):
    return [(x, y), (x + side, y), (x + side, y + side), (x, y + side)]


def test_a_tile_over_its_points_drops_the_smallest_buildings_and_no_road():
    tile = basemap.MapTile(16, 0, 0)
    tile.areas = [(basemap.AREA_BUILDING, [square(0, 0, 1_000 + side)]) for side in range(1_000)]
    tile.areas.append((basemap.AREA_WATER, [square(0, 0, 600)]))
    tile.lines = [(basemap.ROAD_PATH, [(0, y), (500, y)]) for y in range(100)]
    basemap.generalise(tile)
    points = sum(len(r) for _, rings in tile.areas for r in rings) + sum(len(line) for _, line in tile.lines)
    assert basemap.TILE_POINTS - 4 < points <= basemap.TILE_POINTS
    assert len(tile.lines) == 100
    assert tile.areas[-1][0] == basemap.AREA_WATER
    assert min(rings[0][1][0] for cls, rings in tile.areas if cls == basemap.AREA_BUILDING) > 1_500


def test_the_blocks_of_a_street_become_one_line():
    blocks = [(basemap.ROAD_RESIDENTIAL, [(x, 0), (x + 100, 0)]) for x in (200, 0, 100)]
    other = (basemap.ROAD_PRIMARY, [(300, 0), (300, 900)])
    assert sorted(basemap._join_lines([*blocks, other])) == [other, (basemap.ROAD_RESIDENTIAL, [(0, 0), (300, 0)])]


def test_a_loop_of_streets_keeps_its_shape():
    corners = [(0, 0), (9_000, 0), (9_000, 9_000), (0, 9_000), (0, 0)]
    sides = [(basemap.ROAD_RESIDENTIAL, list(side)) for side in itertools.pairwise(corners)]
    [(_, loop)] = basemap._join_lines(sides)
    assert loop[0] == loop[-1] and set(loop) == set(corners)


def test_an_area_keeps_the_rings_the_device_fills():
    holes = [square(5_000 * i, 5_000, 600 + i) for i in range(1, 21)]
    tile = basemap.MapTile(13, 0, 0, areas=[(basemap.AREA_WOOD, [square(0, 0, 65_000), *holes])])
    basemap.generalise(tile)
    [(_, rings)] = tile.areas
    assert len(rings) == basemap.AREA_RINGS and holes[0] not in rings and holes[-1] in rings
