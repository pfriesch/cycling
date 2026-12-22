//! Multi-zoom OpenStreetMap base-map tiles inside an area pack.
//!
//! The base map is a Web-Mercator tile pyramid (zooms 10..17 in the builder),
//! stored after the terrain section of pack version 4 and read through the
//! same [`Source`](crate::Source). Each tile is self-contained: drawable
//! areas (water, green, landuse, buildings) and lines (waterways, coastline,
//! roads) with coordinates normalised to the tile's 0..=65535 square. The
//! builder has already filtered and simplified the geometry for each zoom.
//!
//! Record layout, little-endian:
//!
//! | Part | Record | Fields |
//! | --- | --- | --- |
//! | Tile header | 32 B | magic `VM`, version 1, zoom, x u32, y u32, areas u16, lines u16, rings u32, points u32, CRC32 at 24, reserved |
//! | Area | 8 B | class, flags, ring count u16, first ring u32 |
//! | Line | 12 B | class, flags, reserved u16, first point u32, point count u32 |
//! | Ring | 8 B | first point u32, point count u32 |
//! | Point | 4 B | x u16, y u16 |
//!
//! An area's rings are its outer ring followed by its holes; all rings are
//! filled with the even-odd rule. The level table at `Header::map_levels`
//! holds 24-byte records: zoom, flags, reserved u16, x0, y0, cols, rows,
//! directory offset; each directory cell is the usual 8-byte offset/length.

use crate::pack::{Error, Header, Source, u16_at, u32_at};
use crate::tile::crc32_skipping;

pub const MAGIC: &[u8; 2] = b"VM";
pub const VERSION: u8 = 1;
pub const MAP_FORMAT: u16 = 1;
pub const TILE_HEADER: usize = 32;
pub const LEVEL_BYTES: usize = 24;
pub const MAX_MAP_TILE_BYTES: usize = 96 * 1024;
const ENTRY_BYTES: usize = 8;
const AREA_BYTES: usize = 8;
const LINE_BYTES: usize = 12;
const RING_BYTES: usize = 8;
const POINT_BYTES: usize = 4;

/// Area feature classes (the builder's `basemap.py` owns the list).
pub mod area {
    pub const SEA: u8 = 1;
    pub const WATER: u8 = 2;
    pub const WOOD: u8 = 3;
    pub const GREEN: u8 = 4;
    pub const FARMLAND: u8 = 5;
    pub const URBAN: u8 = 6;
    pub const SAND: u8 = 7;
    pub const LANDUSE: u8 = 8;
    pub const BUILDING: u8 = 9;
}

/// Line feature classes.
pub mod line {
    pub const COASTLINE: u8 = 1;
    pub const RIVER: u8 = 2;
    pub const CANAL: u8 = 3;
    pub const STREAM: u8 = 4;
    pub const ROAD_MOTORWAY: u8 = 10;
    pub const ROAD_TRUNK: u8 = 11;
    pub const ROAD_PRIMARY: u8 = 12;
    pub const ROAD_SECONDARY: u8 = 13;
    pub const ROAD_TERTIARY: u8 = 14;
    pub const ROAD_RESIDENTIAL: u8 = 15;
    pub const ROAD_SERVICE: u8 = 16;
    pub const ROAD_TRACK: u8 = 17;
    pub const ROAD_CYCLEWAY: u8 = 18;
    pub const ROAD_PATH: u8 = 19;
}

/// A tile of one zoom level in the pack's map pyramid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapLevel {
    pub zoom: u8,
    pub x0: u32,
    pub y0: u32,
    pub cols: u32,
    pub rows: u32,
    pub directory: u32,
}

impl MapLevel {
    pub fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x0 && y >= self.y0 && x - self.x0 < self.cols && y - self.y0 < self.rows
    }
}

impl Header {
    pub fn map_level(&self, source: &mut impl Source, index: u16) -> Result<MapLevel, Error> {
        if self.map_format != MAP_FORMAT || index >= self.map_level_count {
            return Err(Error::Range);
        }
        let mut buf = [0u8; LEVEL_BYTES];
        let at = u64::from(self.map_levels) + u64::from(index) * LEVEL_BYTES as u64;
        source.read(at, &mut buf)?;
        let zoom = buf[0];
        if zoom > 22 || buf[1] != 0 {
            return Err(Error::Corrupt);
        }
        let level = MapLevel {
            zoom,
            x0: u32_at(&buf, 4),
            y0: u32_at(&buf, 8),
            cols: u32_at(&buf, 12),
            rows: u32_at(&buf, 16),
            directory: u32_at(&buf, 20),
        };
        let world = 1u64 << zoom;
        let entries = u64::from(level.cols) * u64::from(level.rows) * ENTRY_BYTES as u64;
        if level.cols == 0
            || level.rows == 0
            || u64::from(level.x0) + u64::from(level.cols) > world
            || u64::from(level.y0) + u64::from(level.rows) > world
            || u64::from(level.directory)
                < u64::from(self.map_levels) + u64::from(self.map_level_count) * LEVEL_BYTES as u64
            || u64::from(level.directory) + entries > u64::from(self.total)
        {
            return Err(Error::Corrupt);
        }
        Ok(level)
    }

    /// The tile's (offset, length) in the pack, `None` when that cell holds
    /// no feature data.
    pub fn map_tile_entry(
        &self,
        source: &mut impl Source,
        level: &MapLevel,
        x: u32,
        y: u32,
    ) -> Result<Option<(u32, u32)>, Error> {
        if !level.contains(x, y) {
            return Ok(None);
        }
        let cell = (u64::from(y - level.y0) * u64::from(level.cols) + u64::from(x - level.x0))
            * ENTRY_BYTES as u64;
        let mut buf = [0u8; ENTRY_BYTES];
        source.read(u64::from(level.directory) + cell, &mut buf)?;
        let offset = u32_at(&buf, 0);
        let length = u32_at(&buf, 4);
        if length == 0 {
            return Ok(None);
        }
        if length as usize > MAX_MAP_TILE_BYTES
            || offset < self.map_levels
            || u64::from(offset) + u64::from(length) > u64::from(self.total)
        {
            return Err(Error::Corrupt);
        }
        Ok(Some((offset, length)))
    }
}

/// A checked view of one map tile's bytes.
#[derive(Clone, Copy, Debug)]
pub struct MapTile<'a> {
    bytes: &'a [u8],
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
    areas: usize,
    lines: usize,
    rings: usize,
    points: usize,
}

impl<'a> MapTile<'a> {
    pub fn parse(bytes: &'a [u8], zoom: u8, x: u32, y: u32) -> Result<Self, Error> {
        if bytes.len() < TILE_HEADER
            || &bytes[..2] != MAGIC
            || bytes[2] != VERSION
            || crc32_skipping(bytes, 24) != u32_at(bytes, 24)
        {
            return Err(Error::Corrupt);
        }
        let tile = Self {
            bytes,
            zoom: bytes[3],
            x: u32_at(bytes, 4),
            y: u32_at(bytes, 8),
            areas: usize::from(u16_at(bytes, 12)),
            lines: usize::from(u16_at(bytes, 14)),
            rings: u32_at(bytes, 16) as usize,
            points: u32_at(bytes, 20) as usize,
        };
        if (tile.zoom, tile.x, tile.y) != (zoom, x, y) {
            return Err(Error::Corrupt);
        }
        let length = tile.length().ok_or(Error::Corrupt)?;
        if length != bytes.len() {
            return Err(Error::Corrupt);
        }
        // Every range stays inside its array, so the accessors never panic.
        for index in 0..tile.rings {
            let (first, count) = tile.ring_range(index);
            if first.checked_add(count).is_none_or(|end| end > tile.points) {
                return Err(Error::Corrupt);
            }
        }
        for index in 0..tile.areas {
            let (class, _flags, first, count) = tile.area_record(index);
            if class == 0
                || count == 0
                || first.checked_add(count).is_none_or(|end| end > tile.rings)
            {
                return Err(Error::Corrupt);
            }
            let (first_point, point_count) = tile.ring_range(first);
            if point_count < 3 || first_point + point_count > tile.points {
                return Err(Error::Corrupt);
            }
        }
        for index in 0..tile.lines {
            let (class, _flags, first, count) = tile.line_record(index);
            if class == 0
                || count < 2
                || first.checked_add(count).is_none_or(|end| end > tile.points)
            {
                return Err(Error::Corrupt);
            }
        }
        Ok(tile)
    }

    fn length(&self) -> Option<usize> {
        let areas = self.areas.checked_mul(AREA_BYTES)?;
        let lines = self.lines.checked_mul(LINE_BYTES)?;
        let rings = self.rings.checked_mul(RING_BYTES)?;
        let points = self.points.checked_mul(POINT_BYTES)?;
        TILE_HEADER
            .checked_add(areas)?
            .checked_add(lines)?
            .checked_add(rings)?
            .checked_add(points)
    }

    fn area_offset(&self, index: usize) -> usize {
        TILE_HEADER + index * AREA_BYTES
    }

    fn line_offset(&self, index: usize) -> usize {
        TILE_HEADER + self.areas * AREA_BYTES + index * LINE_BYTES
    }

    fn ring_offset(&self, index: usize) -> usize {
        TILE_HEADER + self.areas * AREA_BYTES + self.lines * LINE_BYTES + index * RING_BYTES
    }

    fn point_offset(&self, index: usize) -> usize {
        TILE_HEADER
            + self.areas * AREA_BYTES
            + self.lines * LINE_BYTES
            + self.rings * RING_BYTES
            + index * POINT_BYTES
    }

    fn area_record(&self, index: usize) -> (u8, u8, usize, usize) {
        let at = self.area_offset(index);
        (
            self.bytes[at],
            self.bytes[at + 1],
            u32_at(self.bytes, at + 4) as usize,
            usize::from(u16_at(self.bytes, at + 2)),
        )
    }

    fn line_record(&self, index: usize) -> (u8, u8, usize, usize) {
        let at = self.line_offset(index);
        (
            self.bytes[at],
            self.bytes[at + 1],
            u32_at(self.bytes, at + 4) as usize,
            u32_at(self.bytes, at + 8) as usize,
        )
    }

    fn ring_range(&self, index: usize) -> (usize, usize) {
        let at = self.ring_offset(index);
        (
            u32_at(self.bytes, at) as usize,
            u32_at(self.bytes, at + 4) as usize,
        )
    }

    pub fn area_count(&self) -> usize {
        self.areas
    }

    pub fn line_count(&self) -> usize {
        self.lines
    }

    pub fn ring_count(&self) -> usize {
        self.rings
    }

    pub fn point_count(&self) -> usize {
        self.points
    }

    pub fn area(&self, index: usize) -> Option<MapArea<'a>> {
        (index < self.areas).then(|| {
            let (class, _flags, first_ring, ring_count) = self.area_record(index);
            MapArea {
                tile: *self,
                class,
                first_ring,
                ring_count,
            }
        })
    }

    pub fn line(&self, index: usize) -> Option<MapLine<'a>> {
        (index < self.lines).then(|| {
            let (class, _flags, first_point, point_count) = self.line_record(index);
            MapLine {
                class,
                points: PointRange {
                    tile: *self,
                    first: first_point,
                    count: point_count,
                },
            }
        })
    }

    fn point(&self, index: usize) -> (u16, u16) {
        let at = self.point_offset(index);
        (u16_at(self.bytes, at), u16_at(self.bytes, at + 2))
    }
}

#[derive(Clone, Copy, Debug)]
struct PointRange<'a> {
    tile: MapTile<'a>,
    first: usize,
    count: usize,
}

impl<'a> PointRange<'a> {
    fn len(&self) -> usize {
        self.count
    }

    fn points(&self) -> impl Iterator<Item = (u16, u16)> + 'a {
        let tile = self.tile;
        let first = self.first;
        (0..self.count).map(move |offset| tile.point(first + offset))
    }
}

pub struct MapArea<'a> {
    tile: MapTile<'a>,
    class: u8,
    first_ring: usize,
    ring_count: usize,
}

impl<'a> MapArea<'a> {
    pub fn class(&self) -> u8 {
        self.class
    }

    pub fn ring_count(&self) -> usize {
        self.ring_count
    }

    pub fn rings(&self) -> impl Iterator<Item = MapRing<'a>> + '_ {
        let tile = self.tile;
        let first = self.first_ring;
        (0..self.ring_count).map(move |offset| {
            let (start, count) = tile.ring_range(first + offset);
            MapRing {
                points: PointRange {
                    tile,
                    first: start,
                    count,
                },
            }
        })
    }
}

pub struct MapLine<'a> {
    class: u8,
    points: PointRange<'a>,
}

impl<'a> MapLine<'a> {
    pub fn class(&self) -> u8 {
        self.class
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn points(&self) -> impl Iterator<Item = (u16, u16)> + 'a {
        self.points.points()
    }
}

pub struct MapRing<'a> {
    points: PointRange<'a>,
}

impl<'a> MapRing<'a> {
    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn points(&self) -> impl Iterator<Item = (u16, u16)> + 'a {
        self.points.points()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{ENTRY_BYTES, HEADER_BYTES, MAGIC as HEADER_MAGIC, MAP_VERSION};
    use crate::tile::crc32;
    use std::vec;
    use std::vec::Vec;

    pub(super) fn map_tile() -> Vec<u8> {
        // One area with an outer ring and a hole, then one river line.
        let mut out = vec![0u8; TILE_HEADER];
        out[..2].copy_from_slice(MAGIC);
        out[2] = VERSION;
        out[3] = 12;
        out[4..8].copy_from_slice(&3412u32.to_le_bytes());
        out[8..12].copy_from_slice(&1706u32.to_le_bytes());
        out[12..14].copy_from_slice(&1u16.to_le_bytes());
        out[14..16].copy_from_slice(&1u16.to_le_bytes());
        out[16..20].copy_from_slice(&2u32.to_le_bytes());
        out[20..24].copy_from_slice(&6u32.to_le_bytes());
        out.extend_from_slice(&[area::WATER, 0]);
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&[line::RIVER, 0, 0, 0]);
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        // Rings: outer 0..4, hole 0..4, line 4..6.
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        for (x, y) in [
            (10, 10),
            (100, 10),
            (100, 100),
            (10, 100),
            (20, 20),
            (40, 20),
        ] {
            out.extend_from_slice(&(x as u16).to_le_bytes());
            out.extend_from_slice(&(y as u16).to_le_bytes());
        }
        let crc = crc32(&out);
        out[24..28].copy_from_slice(&crc.to_le_bytes());
        out
    }

    pub(super) fn pack_v4(tile: &[u8]) -> Vec<u8> {
        let directory = HEADER_BYTES as u32;
        let data = directory + ENTRY_BYTES as u32;
        let levels = data;
        let level_table = 24u32;
        let map_directory = levels + level_table;
        let map_data = map_directory + ENTRY_BYTES as u32;
        let total = map_data + tile.len() as u32;
        let mut out = vec![0u8; total as usize];
        out[..16].copy_from_slice(HEADER_MAGIC);
        out[16] = MAP_VERSION;
        out[18..20].copy_from_slice(&1u16.to_le_bytes());
        out[20..24].copy_from_slice(&15_625u32.to_le_bytes());
        out[32..34].copy_from_slice(&1u16.to_le_bytes());
        out[34..36].copy_from_slice(&1u16.to_le_bytes());
        out[36..40].copy_from_slice(&directory.to_le_bytes());
        out[40..44].copy_from_slice(&data.to_le_bytes());
        out[44..48].copy_from_slice(&total.to_le_bytes());
        out[100..104].copy_from_slice(&levels.to_le_bytes());
        out[104..106].copy_from_slice(&1u16.to_le_bytes());
        out[106..108].copy_from_slice(&MAP_FORMAT.to_le_bytes());
        out[108..112].copy_from_slice(&1u32.to_le_bytes());
        let mut table = [0u8; LEVEL_BYTES];
        table[0] = 12;
        table[4..8].copy_from_slice(&3412u32.to_le_bytes());
        table[8..12].copy_from_slice(&1706u32.to_le_bytes());
        table[12..16].copy_from_slice(&1u32.to_le_bytes());
        table[16..20].copy_from_slice(&1u32.to_le_bytes());
        table[20..24].copy_from_slice(&map_directory.to_le_bytes());
        out[levels as usize..levels as usize + LEVEL_BYTES].copy_from_slice(&table);
        out[map_directory as usize..map_directory as usize + 4]
            .copy_from_slice(&map_data.to_le_bytes());
        out[map_directory as usize + 4..map_directory as usize + 8]
            .copy_from_slice(&(tile.len() as u32).to_le_bytes());
        let crc = crc32(&out[levels as usize..map_directory as usize + 8]);
        out[124..128].copy_from_slice(&crc.to_le_bytes());
        out[map_data as usize..].copy_from_slice(tile);
        let crc = crc32(&out[..HEADER_BYTES - 4]);
        out[HEADER_BYTES - 4..HEADER_BYTES].copy_from_slice(&crc.to_le_bytes());
        out
    }

    #[test]
    fn a_v4_pack_exposes_levels_and_areas_lines_points() {
        let tile = map_tile();
        let pack = pack_v4(&tile);
        let header = Header::parse(pack[..HEADER_BYTES].try_into().unwrap()).unwrap();
        assert_eq!(header.map_level_count, 1);
        assert_eq!(header.map_format, MAP_FORMAT);
        let mut source: &[u8] = &pack;
        let level = header.map_level(&mut source, 0).unwrap();
        assert_eq!(
            (level.zoom, level.x0, level.y0, level.cols, level.rows),
            (12, 3412, 1706, 1, 1)
        );
        let (offset, length) = header
            .map_tile_entry(&mut source, &level, 3412, 1706)
            .unwrap()
            .unwrap();
        let bytes = &pack[offset as usize..(offset + length) as usize];
        let parsed = MapTile::parse(bytes, 12, 3412, 1706).unwrap();
        assert_eq!((parsed.area_count(), parsed.line_count()), (1, 1));
        let area = parsed.area(0).unwrap();
        assert_eq!(area.class(), area::WATER);
        assert_eq!(area.ring_count(), 2);
        let rings: Vec<Vec<(u16, u16)>> =
            area.rings().map(|ring| ring.points().collect()).collect();
        assert_eq!(rings.len(), 2);
        assert_eq!(rings[0], vec![(10, 10), (100, 10), (100, 100), (10, 100)]);
        assert_eq!(rings[1], vec![(10, 10), (100, 10), (100, 100), (10, 100)]);
        let line = parsed.line(0).unwrap();
        assert_eq!(line.class(), line::RIVER);
        assert_eq!(line.len(), 2);
        assert_eq!(line.points().collect::<Vec<_>>(), vec![(20, 20), (40, 20)]);
        assert!(
            header
                .map_tile_entry(&mut source, &level, 0, 0)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn corrupt_map_tiles_and_headers_are_refused() {
        let tile = map_tile();
        let pack = pack_v4(&tile);
        let header = Header::parse(pack[..HEADER_BYTES].try_into().unwrap()).unwrap();
        let mut source: &[u8] = &pack;
        let level = header.map_level(&mut source, 0).unwrap();
        let (offset, length) = header
            .map_tile_entry(&mut source, &level, 3412, 1706)
            .unwrap()
            .unwrap();
        let mut corrupt = pack[offset as usize..(offset + length) as usize].to_vec();
        corrupt[40] ^= 0xff;
        assert_eq!(
            MapTile::parse(&corrupt, 12, 3412, 1706).map(|_| ()),
            Err(Error::Corrupt)
        );
        assert_eq!(
            MapTile::parse(&pack[offset as usize..(offset + length) as usize], 12, 0, 0)
                .map(|_| ()),
            Err(Error::Corrupt)
        );
        let mut bad = pack.clone();
        bad[20..24].copy_from_slice(&0u32.to_le_bytes());
        let crc = crc32(&bad[..HEADER_BYTES - 4]);
        bad[HEADER_BYTES - 4..HEADER_BYTES].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(
            Header::parse(bad[..HEADER_BYTES].try_into().unwrap()),
            Err(Error::Unsupported)
        );
        let mut bad = pack.clone();
        bad[106..108].copy_from_slice(&9u16.to_le_bytes());
        let crc = crc32(&bad[..HEADER_BYTES - 4]);
        bad[HEADER_BYTES - 4..HEADER_BYTES].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(
            Header::parse(bad[..HEADER_BYTES].try_into().unwrap()),
            Err(Error::Unsupported)
        );
    }
}

/// A map tile address in the pack's Web-Mercator pyramid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MapKey {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
}

/// What a [`MapCache`] holds for a key.
#[derive(Clone, Copy, Debug)]
pub enum MapLookup<'t> {
    Ready(MapTile<'t>),
    /// No feature data, too large, corrupt or no such zoom: treat as empty.
    Missing,
    /// Not loaded yet.
    Absent,
}

const MAP_PAGE_BYTES: usize = crate::cache::PAGE_BYTES;
const MAP_CHUNK: usize = crate::cache::CHUNK;
const MAX_MAP_PAGES: usize = 32;
const MAP_MISSING: usize = 64;

#[derive(Clone, Copy, Debug, Default)]
struct MapSlot {
    key: Option<MapKey>,
    len: usize,
    ready: bool,
    part_of: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
struct MapLoading {
    key: MapKey,
    slot: usize,
    offset: u32,
    len: usize,
    done: usize,
}

fn map_span(len: usize) -> usize {
    len.div_ceil(MAP_PAGE_BYTES).max(1)
}

/// Recently used base-map tiles in a caller-owned PSRAM arena. Mirrors the
/// terrain tile cache: a tile takes consecutive pages up to
/// [`MAX_MAP_TILE_BYTES`], loads in bounded chunks, and evicts the run whose
/// newest use is oldest. The map asks for tiles with `want`; loading stays
/// one bounded step per call so the look-ahead keeps priority.
pub struct MapCache<'a> {
    arena: &'a mut [u8],
    slots: [MapSlot; MAX_MAP_PAGES],
    used: [core::cell::Cell<u32>; MAX_MAP_PAGES],
    count: usize,
    missing: [Option<MapKey>; MAP_MISSING],
    next_missing: usize,
    clock: core::cell::Cell<u32>,
    loading: Option<MapLoading>,
    /// Tiles read since start, for diagnostics.
    pub loads: u32,
}

impl<'a> MapCache<'a> {
    pub fn new(arena: &'a mut [u8]) -> Self {
        let count = (arena.len() / MAP_PAGE_BYTES).min(MAX_MAP_PAGES);
        Self {
            arena,
            slots: [MapSlot::default(); MAX_MAP_PAGES],
            used: core::array::from_fn(|_| core::cell::Cell::new(0)),
            count,
            missing: [None; MAP_MISSING],
            next_missing: 0,
            clock: core::cell::Cell::new(0),
            loading: None,
            loads: 0,
        }
    }

    pub fn pages(&self) -> usize {
        self.count
    }

    pub fn clear(&mut self) {
        self.slots = [MapSlot::default(); MAX_MAP_PAGES];
        self.missing = [None; MAP_MISSING];
        self.loading = None;
    }

    pub fn get(&self, key: MapKey) -> MapLookup<'_> {
        if self.missing.contains(&Some(key)) {
            return MapLookup::Missing;
        }
        for (index, slot) in self.slots[..self.count].iter().enumerate() {
            if slot.ready && slot.key == Some(key) {
                let now = self.clock.get().wrapping_add(1);
                self.clock.set(now);
                self.used[index].set(now);
                let start = index * MAP_PAGE_BYTES;
                return match MapTile::parse(
                    &self.arena[start..start + slot.len],
                    key.zoom,
                    key.x,
                    key.y,
                ) {
                    Ok(tile) => MapLookup::Ready(tile),
                    Err(_) => MapLookup::Missing,
                };
            }
        }
        MapLookup::Absent
    }

    fn forget(&mut self, key: MapKey) {
        self.missing[self.next_missing] = Some(key);
        self.next_missing = (self.next_missing + 1) % MAP_MISSING;
    }

    fn locate(
        &self,
        source: &mut impl Source,
        header: &Header,
        key: MapKey,
    ) -> Result<Option<(u32, u32)>, Error> {
        if header.map_format != MAP_FORMAT {
            return Ok(None);
        }
        for index in 0..header.map_level_count {
            let level = header.map_level(source, index)?;
            if level.zoom == key.zoom {
                return header.map_tile_entry(source, &level, key.x, key.y);
            }
        }
        Ok(None)
    }

    /// One bounded step towards having `key`: a directory read or one
    /// chunk. Returns true once the tile is ready or known missing.
    pub fn step(
        &mut self,
        source: &mut impl Source,
        header: &Header,
        key: MapKey,
    ) -> Result<bool, Error> {
        if !matches!(self.get(key), MapLookup::Absent) {
            return Ok(true);
        }
        if self.count == 0 {
            self.forget(key);
            return Ok(true);
        }
        let loading = match self.loading {
            Some(loading) if loading.key == key => loading,
            _ => {
                if let Some(abandoned) = self.loading.take() {
                    self.evict(abandoned.slot, 1);
                }
                let Some((offset, len)) = self.locate(source, header, key)? else {
                    self.forget(key);
                    return Ok(true);
                };
                let len = len as usize;
                let pages = map_span(len);
                let Some(slot) = self.victim(pages).filter(|_| len <= MAX_MAP_TILE_BYTES) else {
                    self.forget(key);
                    return Ok(true);
                };
                self.evict(slot, pages);
                self.slots[slot] = MapSlot {
                    key: Some(key),
                    len,
                    ready: false,
                    part_of: None,
                };
                for part in &mut self.slots[slot + 1..slot + pages] {
                    part.part_of = Some(slot);
                }
                let loading = MapLoading {
                    key,
                    slot,
                    offset,
                    len,
                    done: 0,
                };
                self.loading = Some(loading);
                return Ok(false);
            }
        };
        let start = loading.slot * MAP_PAGE_BYTES;
        let take = (loading.len - loading.done).min(MAP_CHUNK);
        let into = &mut self.arena[start + loading.done..start + loading.done + take];
        if let Err(error) = source.read(u64::from(loading.offset) + loading.done as u64, into) {
            self.loading = None;
            self.evict(loading.slot, 1);
            return Err(error);
        }
        let done = loading.done + take;
        if done < loading.len {
            self.loading = Some(MapLoading { done, ..loading });
            return Ok(false);
        }
        self.loading = None;
        let valid = MapTile::parse(
            &self.arena[start..start + loading.len],
            loading.key.zoom,
            loading.key.x,
            loading.key.y,
        )
        .is_ok();
        if valid {
            self.slots[loading.slot].ready = true;
            let now = self.clock.get().wrapping_add(1);
            self.clock.set(now);
            self.used[loading.slot].set(now);
            self.loads = self.loads.wrapping_add(1);
        } else {
            self.evict(loading.slot, 1);
            self.forget(key);
        }
        Ok(true)
    }

    fn victim(&self, pages: usize) -> Option<usize> {
        let now = self.clock.get();
        let age = |page: usize| {
            let head = self.slots[page].part_of.unwrap_or(page);
            if self.slots[head].key.is_none() {
                u32::MAX
            } else {
                now.wrapping_sub(self.used[head].get())
            }
        };
        (0..=self.count.checked_sub(pages)?)
            .rev()
            .max_by_key(|&start| (start..start + pages).map(age).min().unwrap_or(u32::MAX))
    }

    fn evict(&mut self, first: usize, pages: usize) {
        for page in first..first + pages {
            let head = self.slots[page].part_of.unwrap_or(page);
            let whole = if self.slots[head].key.is_some() {
                map_span(self.slots[head].len)
            } else {
                1
            };
            for part in head..(head + whole).min(self.count) {
                self.slots[part] = MapSlot::default();
                self.used[part].set(0);
            }
        }
    }
}

#[cfg(test)]
mod cache_tests {
    use super::tests::*;
    use super::*;
    use crate::pack::HEADER_BYTES;
    use std::vec;

    #[test]
    fn the_map_cache_loads_a_tile_in_bounded_steps_and_remembers_missing() {
        let pack = pack_v4(&map_tile());
        let header = Header::parse(pack[..HEADER_BYTES].try_into().unwrap()).unwrap();
        let mut arena = vec![0u8; 4 * crate::cache::PAGE_BYTES];
        let mut cache = MapCache::new(&mut arena);
        let mut source: &[u8] = &pack;
        let key = MapKey {
            zoom: 12,
            x: 3412,
            y: 1706,
        };
        assert!(matches!(cache.get(key), MapLookup::Absent));
        let mut steps = 0;
        while !cache.step(&mut source, &header, key).unwrap() {
            steps += 1;
            assert!(steps < 20);
        }
        let MapLookup::Ready(tile) = cache.get(key) else {
            panic!("tile should be ready");
        };
        assert_eq!(tile.area_count(), 1);
        let missing = MapKey {
            zoom: 12,
            x: 3411,
            y: 1706,
        };
        assert!(cache.step(&mut source, &header, missing).unwrap());
        assert!(matches!(cache.get(missing), MapLookup::Missing));
        let other_zoom = MapKey {
            zoom: 11,
            x: 3412,
            y: 1706,
        };
        assert!(cache.step(&mut source, &header, other_zoom).unwrap());
        assert!(matches!(cache.get(other_zoom), MapLookup::Missing));
    }
}
