"""A container of several area packs in the TERRAIN volume.

The device keeps several selected areas in one pack file and uses the one
whose bounds hold the rider's fix (nearest when outside all). Each area is a
normal terrain/base-map pack (versions 3 or 4) at its own aligned offset.
"""

from __future__ import annotations

import struct
import zlib
from dataclasses import dataclass

from . import pack

MAGIC = b'VANA-AREAS\0\0\0\0\0\0'
VERSION = 1
SECTOR = 512
ENTRY = 64
HEADER = struct.Struct('<16sBBHIII')
HEADER_CRC_AT = SECTOR - 4
ENTRY_STRUCT = struct.Struct('<32sIIIiiiiI')


@dataclass
class AreaEntry:
    name: str
    offset: int
    length: int
    crc: int
    south: int
    west: int
    north: int
    east: int

    def contains(self, lat: int, lon: int) -> bool:
        return self.south <= lat <= self.north and self.west <= lon <= self.east

    def centre(self) -> tuple[int, int]:
        return ((self.south + self.north) // 2, (self.west + self.east) // 2)


def _bounds(blob: bytes) -> tuple[int, int, int, int]:
    header = pack.read_header(blob)
    return (
        header.south,
        header.west,
        header.south + header.rows * header.tile,
        header.west + header.cols * header.tile,
    )


def encode_container(items: list[tuple[str, bytes]]) -> bytes:
    """Pack (name, pack bytes) items into one area container."""
    if not items:
        raise ValueError('a container needs at least one area pack')
    entries_offset = SECTOR
    data_start = ((entries_offset + len(items) * ENTRY + SECTOR - 1) // SECTOR) * SECTOR
    directory = bytearray(len(items) * ENTRY)
    data = bytearray()
    entries = []
    for index, (name, blob) in enumerate(items):
        pack.validate(blob)
        encoded_name = name.encode('utf-8')
        if len(encoded_name) > 32:
            raise ValueError(f'area name {name!r} is longer than 32 bytes')
        south, west, north, east = _bounds(blob)
        data += bytes((-(data_start + len(data))) % SECTOR)
        offset = data_start + len(data)
        crc = zlib.crc32(blob)
        entries.append(AreaEntry(name, offset, len(blob), crc, south, west, north, east))
        ENTRY_STRUCT.pack_into(
            directory,
            index * ENTRY,
            encoded_name.ljust(32, b'\0'),
            offset,
            len(blob),
            crc,
            south,
            west,
            north,
            east,
            0,
        )
        data += blob
    total = data_start + len(data)
    header = bytearray(SECTOR)
    HEADER.pack_into(header, 0, MAGIC, VERSION, 0, len(items), entries_offset, total, zlib.crc32(bytes(directory)))
    struct.pack_into('<I', header, HEADER_CRC_AT, zlib.crc32(bytes(header[:HEADER_CRC_AT])))
    prefix = bytes(header) + bytes(directory)
    prefix += bytes(data_start - len(prefix))
    return prefix + bytes(data)


def read_container(blob: bytes) -> list[AreaEntry]:
    if len(blob) < SECTOR:
        raise ValueError('area container shorter than its header')
    header = blob[:SECTOR]
    if struct.unpack_from('<I', header, HEADER_CRC_AT)[0] != zlib.crc32(header[:HEADER_CRC_AT]):
        raise ValueError('area container header CRC mismatch')
    magic, version, reserved, count, entries_offset, total, directory_crc = HEADER.unpack_from(header)
    if magic != MAGIC or version != VERSION or reserved != 0:
        raise ValueError('not a version 1 area container')
    if total != len(blob):
        raise ValueError(f'container is {len(blob)} bytes, header says {total}')
    if entries_offset != SECTOR or entries_offset + count * ENTRY > total:
        raise ValueError('area directory outside the container')
    directory = blob[entries_offset : entries_offset + count * ENTRY]
    if zlib.crc32(directory) != directory_crc:
        raise ValueError('area directory CRC mismatch')
    data_start = entries_offset + count * ENTRY
    entries = []
    for index in range(count):
        raw_name, offset, length, crc, south, west, north, east, reserved = ENTRY_STRUCT.unpack_from(
            directory, index * ENTRY
        )
        if reserved != 0 or offset < data_start or offset + length > total:
            raise ValueError(f'area {index} outside the container')
        if offset % SECTOR:
            raise ValueError(f'area {index} is not sector aligned')
        if zlib.crc32(blob[offset : offset + length]) != crc:
            raise ValueError(f'area {index} pack CRC mismatch')
        name = raw_name.rstrip(b'\0').decode('utf-8')
        entries.append(AreaEntry(name, offset, length, crc, south, west, north, east))
    return entries


def is_container(header: bytes) -> bool:
    return len(header) >= 16 and header[:16] == MAGIC
