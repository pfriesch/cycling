"""A GPX route's bounding box with a buffer, for route-sized area packs."""

from __future__ import annotations

import math
import xml.etree.ElementTree as ET
from pathlib import Path

from .graph import METRES_PER_DEGREE


def read_track(path: str | Path) -> list[tuple[float, float]]:
    """(lat, lon) points of a GPX track/route, or its waypoints if neither."""
    root = ET.parse(path).getroot()
    points: list[tuple[float, float]] = []
    for wanted in ({'trkpt'}, {'rtept'}, {'wpt'}):
        for element in root.iter():
            tag = element.tag.rsplit('}', 1)[-1]
            if tag in wanted:
                try:
                    points.append((float(element.attrib['lat']), float(element.attrib['lon'])))
                except KeyError, ValueError:
                    continue
        if points:
            break
    if not points:
        raise ValueError(f'no GPX points in {path}')
    return points


def buffer_bounds(points: list[tuple[float, float]], buffer_m: float) -> tuple[float, float, float, float]:
    """(south, west, north, east) degrees around `points` by `buffer_m`."""
    if not points:
        raise ValueError('no points')
    south = min(lat for lat, _ in points)
    north = max(lat for lat, _ in points)
    west = min(lon for _, lon in points)
    east = max(lon for _, lon in points)
    lat_buffer = buffer_m / METRES_PER_DEGREE
    mean_lat = (south + north) / 2
    lon_buffer = buffer_m / (METRES_PER_DEGREE * max(math.cos(math.radians(mean_lat)), 0.01))
    return (
        max(south - lat_buffer, -85.0),
        max(west - lon_buffer, -180.0),
        min(north + lat_buffer, 85.0),
        min(east + lon_buffer, 180.0),
    )


def route_bounds(path: str | Path, buffer_m: float) -> tuple[float, float, float, float]:
    return buffer_bounds(read_track(path), buffer_m)
