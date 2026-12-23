//! Base-map tiles for the map page: a small extracted-feature cache and a
//! class raster for one frame.
//!
//! The terrain pack's map pyramid (zooms 9–17) is read by `terrain::MapCache`
//! in the app; this module copies ready tiles into fixed arrays of ride-frame
//! geometry, following the road cache's shape (up to 16 tiles, bounds on
//! areas, rings, lines and points). A fill rasterises them into a per-pixel
//! class buffer; `paint` turns those classes into theme colours. When no base
//! tiles are present the map keeps its existing terrain-road drawing.
use super::GROUND_ROWS;
use super::pose::Projection;
use terrain::PackId;
use terrain::basemap::{self, MapKey, MapTile};
use tornante_domain::ride::geo::Frame as RideFrame;
use tornante_draw::chrome::Rect;
use tornante_draw::limits::WIDTH;

pub const TILES: usize = 16;
pub const AREAS: usize = 2048;
pub const RINGS: usize = 4096;
pub const LINES: usize = 2048;
pub const POINTS: usize = 8192;
pub const WANTS: usize = 16;
const SCRATCH: usize = 1024;
const SCRATCH_RINGS: usize = 16;
const _: () = assert!(AREAS <= u16::MAX as usize);
const _: () = assert!(RINGS <= u16::MAX as usize);
const _: () = assert!(LINES <= u16::MAX as usize);
const _: () = assert!(POINTS <= u16::MAX as usize);

type Point = (f32, f32);

#[derive(Clone, Copy, Debug, Default)]
struct Held {
    key: Option<MapKey>,
    corner: Point,
    scale: Point,
    area_end: u16,
    ring_end: u16,
    line_end: u16,
    point_end: u16,
    /// Some of its features did not fit.
    cut: bool,
    /// Its place in the view's order, nearest first, when it was copied.
    rank: u8,
}

#[derive(Clone, Copy, Debug, Default)]
struct Area {
    class: u8,
    first_ring: u16,
    rings: u16,
}

#[derive(Clone, Copy, Debug, Default)]
struct Ring {
    first_point: u16,
    points: u16,
}

#[derive(Clone, Copy, Debug, Default)]
struct Line {
    class: u8,
    first_point: u16,
    points: u16,
}

#[derive(Clone)]
pub struct BaseMap {
    source: Option<(PackId, RideFrame)>,
    held: [Held; TILES],
    tiles: usize,
    areas: [Area; AREAS],
    rings: [Ring; RINGS],
    lines: [Line; LINES],
    points: [(u16, u16); POINTS],
    scratch: [(f32, f32); SCRATCH],
    generation: u32,
}

impl Default for BaseMap {
    fn default() -> Self {
        Self {
            source: None,
            held: [Held::default(); TILES],
            tiles: 0,
            areas: [Area::default(); AREAS],
            rings: [Ring::default(); RINGS],
            lines: [Line::default(); LINES],
            points: [(0, 0); POINTS],
            scratch: [(0.0, 0.0); SCRATCH],
            generation: 0,
        }
    }
}

impl BaseMap {
    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn has_features(&self) -> bool {
        self.tiles > 0
            && self
                .held
                .get(self.tiles - 1)
                .is_some_and(|held| held.point_end > 0 || held.area_end > 0 || held.line_end > 0)
    }

    pub fn hold(&mut self, pack: Option<PackId>, frame: Option<RideFrame>) {
        let source = pack.zip(frame);
        if self.source != source {
            self.source = source;
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.tiles = 0;
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn holds(&self, key: MapKey) -> bool {
        self.held[..self.tiles]
            .iter()
            .any(|held| held.key == Some(key))
    }

    fn ends(&self) -> (usize, usize, usize, usize) {
        match self.tiles.checked_sub(1) {
            Some(last) => {
                let held = self.held[last];
                (
                    usize::from(held.area_end),
                    usize::from(held.ring_end),
                    usize::from(held.line_end),
                    usize::from(held.point_end),
                )
            }
            None => (0, 0, 0, 0),
        }
    }

    fn keep(&mut self, keep: impl Fn(&Held) -> bool) {
        let (mut tiles, mut areas, mut rings, mut lines, mut points) = (0, 0, 0, 0, 0);
        let (mut a0, mut r0, mut l0, mut p0) = (0, 0, 0, 0);
        for t in 0..self.tiles {
            let held = self.held[t];
            let (ae, re, le, pe) = (
                usize::from(held.area_end),
                usize::from(held.ring_end),
                usize::from(held.line_end),
                usize::from(held.point_end),
            );
            if keep(&held) {
                let ring_shift = r0 - rings;
                let point_shift = p0 - points;
                for i in a0..ae {
                    let mut area = self.areas[i];
                    area.first_ring -= ring_shift as u16;
                    self.areas[areas + i - a0] = area;
                }
                for i in r0..re {
                    let mut ring = self.rings[i];
                    ring.first_point -= point_shift as u16;
                    self.rings[rings + i - r0] = ring;
                }
                for i in l0..le {
                    let mut line = self.lines[i];
                    line.first_point -= point_shift as u16;
                    self.lines[lines + i - l0] = line;
                }
                self.points.copy_within(p0..pe, points);
                let (ad, rd, ld, pd) = (ae - a0, re - r0, le - l0, pe - p0);
                areas += ad;
                rings += rd;
                lines += ld;
                points += pd;
                self.held[tiles] = Held {
                    area_end: areas as u16,
                    ring_end: rings as u16,
                    line_end: lines as u16,
                    point_end: points as u16,
                    ..held
                };
                tiles += 1;
            }
            (a0, r0, l0, p0) = (ae, re, le, pe);
        }
        if tiles != self.tiles {
            self.tiles = tiles;
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// Let go of tiles outside `view` (nearest first), and of a cut tile that
    /// may fit now: one that came nearer, or any once a tile has left.
    pub fn look_at(&mut self, view: &[MapKey]) {
        let rank = |held: &Held| view.iter().position(|&key| held.key == Some(key));
        let left = self.held[..self.tiles]
            .iter()
            .any(|held| rank(held).is_none());
        self.keep(|held| {
            rank(held).is_some_and(|rank| !held.cut || (!left && rank >= usize::from(held.rank)))
        });
    }

    fn fits(&self, tile: &MapTile<'_>) -> bool {
        let (areas, rings, lines, points) = self.ends();
        self.tiles < TILES
            && areas + tile.area_count() <= AREAS
            && rings + tile.ring_count() <= RINGS
            && lines + tile.line_count() <= LINES
            && points + tile.point_count() <= POINTS
    }

    /// Copy a map tile of `view` (nearest first) into the cache, in place of
    /// farther tiles while it does not fit. Returns false when it still did
    /// not and some lower-priority features were dropped.
    pub fn insert(
        &mut self,
        view: &[MapKey],
        key: MapKey,
        tile: MapTile<'_>,
        frame: RideFrame,
    ) -> bool {
        self.look_at(view);
        if self.holds(key) {
            return false;
        }
        let rank = |key: Option<MapKey>| view.iter().position(|&k| key == Some(k));
        let own = rank(Some(key)).unwrap_or(view.len());
        while !self.fits(&tile) {
            let farthest = self.held[..self.tiles]
                .iter()
                .filter_map(|held| rank(held.key))
                .max();
            let Some(farthest) = farthest.filter(|&farthest| farthest > own) else {
                break;
            };
            self.keep(|held| held.key != Some(view[farthest]));
        }
        if self.tiles == TILES {
            return false;
        }
        let (mut areas, mut rings, mut lines, mut points) = self.ends();
        let mut full = false;
        // Lines before areas, so a full cache never costs the rider a road.
        for index in 0..tile.line_count() {
            let Some(line) = tile.line(index) else {
                continue;
            };
            let count = line.len();
            if lines + 1 > LINES || points + count > POINTS {
                full = true;
                continue;
            }
            let first_point = points;
            for point in line.points() {
                self.points[points] = point;
                points += 1;
            }
            self.lines[lines] = Line {
                class: line.class(),
                first_point: first_point as u16,
                points: count as u16,
            };
            lines += 1;
        }
        // Other areas next, so buildings are the first features dropped.
        for buildings in [false, true] {
            for index in 0..tile.area_count() {
                let Some(area) = tile.area(index) else {
                    continue;
                };
                if (area.class() == basemap::area::BUILDING) != buildings {
                    continue;
                }
                let ring_count = area.ring_count();
                let point_count: usize = area.rings().map(|ring| ring.len()).sum();
                if areas + 1 > AREAS || rings + ring_count > RINGS || points + point_count > POINTS
                {
                    full = true;
                    continue;
                }
                let first_ring = rings;
                for ring in area.rings() {
                    let first_point = points;
                    for point in ring.points() {
                        self.points[points] = point;
                        points += 1;
                    }
                    self.rings[rings] = Ring {
                        first_point: first_point as u16,
                        points: (points - first_point) as u16,
                    };
                    rings += 1;
                }
                self.areas[areas] = Area {
                    class: area.class(),
                    first_ring: first_ring as u16,
                    rings: ring_count as u16,
                };
                areas += 1;
            }
        }
        let (corner, scale) = tile_affine(key, frame);
        self.held[self.tiles] = Held {
            key: Some(key),
            corner,
            scale,
            area_end: areas as u16,
            ring_end: rings as u16,
            line_end: lines as u16,
            point_end: points as u16,
            cut: full,
            rank: own as u8,
        };
        self.tiles += 1;
        self.generation = self.generation.wrapping_add(1);
        !full
    }

    fn area_range(&self, tile: usize) -> (usize, usize) {
        let end = usize::from(self.held[tile].area_end);
        let start = if tile == 0 {
            0
        } else {
            usize::from(self.held[tile - 1].area_end)
        };
        (start, end)
    }

    fn line_range(&self, tile: usize) -> (usize, usize) {
        let end = usize::from(self.held[tile].line_end);
        let start = if tile == 0 {
            0
        } else {
            usize::from(self.held[tile - 1].line_end)
        };
        (start, end)
    }

    /// Rasterise all base features into `pixels`, where row 0 is the
    /// ground's top row `top`.
    pub fn draw(
        &mut self,
        at: &Projection,
        drawn: &Rect,
        pixels: &mut [[u8; WIDTH]; GROUND_ROWS],
        plain_water: bool,
    ) {
        let rows = drawn.height().min(GROUND_ROWS);
        for row in &mut pixels[..rows] {
            row.fill(0);
        }
        if !self.has_features() {
            return;
        }
        // Areas in priority order: land uses first, water over them, then
        // buildings on top.
        for rank in 0..=8u8 {
            for tile in 0..self.tiles {
                let (first, end) = self.area_range(tile);
                for index in first..end {
                    let area = self.areas[index];
                    if area_rank(area.class) != rank {
                        continue;
                    }
                    if plain_water
                        && matches!(area.class, basemap::area::SEA | basemap::area::WATER)
                    {
                        continue;
                    }
                    self.fill_area(tile, &area, at, drawn, pixels);
                }
            }
        }
        // Lines: coastline and waterways, then minor to major roads.
        for rank in 0..=LAST_LINE_RANK {
            for tile in 0..self.tiles {
                let (first, end) = self.line_range(tile);
                for index in first..end {
                    let line = self.lines[index];
                    if line_rank(line.class) != rank {
                        continue;
                    }
                    if plain_water
                        && matches!(
                            line.class,
                            basemap::line::COASTLINE
                                | basemap::line::RIVER
                                | basemap::line::CANAL
                                | basemap::line::STREAM
                        )
                    {
                        continue;
                    }
                    self.draw_line(tile, &line, at, drawn, pixels);
                }
            }
        }
    }

    fn world(&self, tile: usize, x: u16, y: u16) -> Point {
        let held = self.held[tile];
        (
            held.corner.0 + f32::from(x) * held.scale.0,
            held.corner.1 + f32::from(y) * held.scale.1,
        )
    }

    fn fill_area(
        &mut self,
        tile: usize,
        area: &Area,
        at: &Projection,
        drawn: &Rect,
        pixels: &mut [[u8; WIDTH]; GROUND_ROWS],
    ) {
        let rings_start = usize::from(area.first_ring);
        let rings_end = rings_start + usize::from(area.rings);
        let mut scratch_len = 0usize;
        let mut ring_ranges: heapless::Vec<(u16, u16), SCRATCH_RINGS> = heapless::Vec::new();
        for ring in &self.rings[rings_start..rings_end.min(self.rings.len())] {
            let count = usize::from(ring.points);
            if scratch_len + count > SCRATCH || ring_ranges.is_full() {
                return;
            }
            let start = scratch_len;
            let first = usize::from(ring.first_point);
            for &(x, y) in &self.points[first..first + count] {
                let world = self.world(tile, x, y);
                self.scratch[scratch_len] = at.at(world);
                scratch_len += 1;
            }
            let _ = ring_ranges.push((start as u16, count as u16));
        }
        if scratch_len < 3 {
            return;
        }
        let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
        for &(_, y) in &self.scratch[..scratch_len] {
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let top = drawn.top as f32;
        let bottom = drawn.bottom as f32;
        if max_y < top || min_y >= bottom {
            return;
        }
        let from = libm::ceilf(min_y.max(top) - 0.5).max(top) as usize;
        let to = libm::ceilf(max_y.min(bottom) - 0.5).min(bottom) as usize;
        for y in from..to.min(from + GROUND_ROWS) {
            let scan = y as f32 + 0.5;
            let mut xs: heapless::Vec<f32, 64> = heapless::Vec::new();
            for &(start, count) in &ring_ranges {
                let ring = &self.scratch[usize::from(start)..usize::from(start + count)];
                for i in 0..ring.len() {
                    let a = ring[i];
                    let b = ring[(i + 1) % ring.len()];
                    if (a.1 <= scan) != (b.1 <= scan) && (b.1 - a.1).abs() > f32::EPSILON {
                        let t = (scan - a.1) / (b.1 - a.1);
                        if xs.push(a.0 + t * (b.0 - a.0)).is_err() {
                            break;
                        }
                    }
                }
            }
            xs.sort_unstable_by(|a, b| a.total_cmp(b));
            let Some(row) = y.checked_sub(drawn.top).and_then(|r| pixels.get_mut(r)) else {
                continue;
            };
            let (pairs, _) = xs.as_chunks::<2>();
            for pair in pairs {
                let (left, right) = (pair[0], pair[1]);
                let left = libm::ceilf(left - 0.5).max(drawn.left as f32) as usize;
                let right = libm::ceilf(right - 0.5).min(drawn.right as f32) as usize;
                if left < right {
                    row[left.min(WIDTH)..right.min(WIDTH)].fill(area.class);
                }
            }
        }
    }

    fn draw_line(
        &self,
        tile: usize,
        line: &Line,
        at: &Projection,
        drawn: &Rect,
        pixels: &mut [[u8; WIDTH]; GROUND_ROWS],
    ) {
        let first = usize::from(line.first_point);
        let count = usize::from(line.points);
        if count < 2 {
            return;
        }
        let width = line_width(line.class);
        let project = |(x, y): (u16, u16)| {
            let world = self.world(tile, x, y);
            at.at(world)
        };
        let mut previous = project(self.points[first]);
        for &point in &self.points[first + 1..first + count] {
            let current = project(point);
            draw_segment(
                pixels,
                drawn,
                previous,
                current,
                line_pixel(line.class),
                width,
            );
            previous = current;
        }
    }
}

/// Rasterise one segment with a small square brush, clipped to `drawn`.
fn draw_segment(
    pixels: &mut [[u8; WIDTH]; GROUND_ROWS],
    drawn: &Rect,
    a: Point,
    b: Point,
    class: u8,
    width: i32,
) {
    let (left, right) = (drawn.left as f32 - 1.0, drawn.right as f32 + 1.0);
    let (top, bottom) = (drawn.top as f32 - 1.0, drawn.bottom as f32 + 1.0);
    let Some((a, b)) = clip_segment(a, b, left, top, right, bottom) else {
        return;
    };
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let steps = libm::ceilf(dx.abs().max(dy.abs())) as i32;
    let steps = if steps <= 0 { 1 } else { steps.min(4096) };
    let half = width / 2;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = libm::roundf(a.0 + dx * t) as i32;
        let y = libm::roundf(a.1 + dy * t) as i32;
        for oy in -half..=half {
            let py = y + oy;
            if py < drawn.top as i32 || py >= drawn.bottom as i32 {
                continue;
            }
            let row = &mut pixels[py as usize - drawn.top];
            for ox in -half..=half {
                let px = x + ox;
                if px < drawn.left as i32
                    || px >= drawn.right as i32
                    || px < 0
                    || px >= WIDTH as i32
                {
                    continue;
                }
                row[px as usize] = class;
            }
        }
    }
}

fn clip_segment(
    a: Point,
    b: Point,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) -> Option<(Point, Point)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, a.0 - left),
        (dx, right - a.0),
        (-dy, a.1 - top),
        (dy, bottom - a.1),
    ] {
        if p.abs() < f32::EPSILON {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            if t > t1 {
                return None;
            }
            t0 = t0.max(t);
        } else {
            if t < t0 {
                return None;
            }
            t1 = t1.min(t);
        }
    }
    Some((
        (a.0 + dx * t0, a.1 + dy * t0),
        (a.0 + dx * t1, a.1 + dy * t1),
    ))
}

fn area_rank(class: u8) -> u8 {
    match class {
        basemap::area::SEA => 0,
        basemap::area::LANDUSE => 1,
        basemap::area::FARMLAND => 2,
        basemap::area::URBAN => 3,
        basemap::area::SAND => 4,
        basemap::area::WOOD => 5,
        basemap::area::GREEN => 6,
        basemap::area::WATER => 7,
        basemap::area::BUILDING => 8,
        _ => 1,
    }
}

/// The rank of motorways, drawn over every other line.
const LAST_LINE_RANK: u8 = 10;

fn line_rank(class: u8) -> u8 {
    match class {
        basemap::line::COASTLINE => 0,
        basemap::line::RIVER | basemap::line::CANAL | basemap::line::STREAM => 1,
        basemap::line::ROAD_PATH => 2,
        basemap::line::ROAD_SERVICE | basemap::line::ROAD_TRACK => 3,
        basemap::line::ROAD_CYCLEWAY => 4,
        basemap::line::ROAD_RESIDENTIAL => 5,
        basemap::line::ROAD_TERTIARY => 6,
        basemap::line::ROAD_SECONDARY => 7,
        basemap::line::ROAD_PRIMARY => 8,
        basemap::line::ROAD_TRUNK => 9,
        basemap::line::ROAD_MOTORWAY => LAST_LINE_RANK,
        _ => 3,
    }
}

fn line_width(class: u8) -> i32 {
    match class {
        basemap::line::ROAD_MOTORWAY | basemap::line::ROAD_TRUNK | basemap::line::ROAD_PRIMARY => 3,
        basemap::line::ROAD_SECONDARY
        | basemap::line::ROAD_TERTIARY
        | basemap::line::ROAD_RESIDENTIAL
        | basemap::line::ROAD_CYCLEWAY => 2,
        basemap::line::RIVER => 3,
        basemap::line::CANAL => 2,
        _ => 1,
    }
}

/// The pixel code for a line feature, distinct from area codes 1..9.
fn line_pixel(class: u8) -> u8 {
    match class {
        basemap::line::COASTLINE => 10,
        basemap::line::RIVER => 11,
        basemap::line::CANAL => 12,
        basemap::line::STREAM => 13,
        basemap::line::ROAD_MOTORWAY => 20,
        basemap::line::ROAD_TRUNK => 21,
        basemap::line::ROAD_PRIMARY => 22,
        basemap::line::ROAD_SECONDARY => 23,
        basemap::line::ROAD_TERTIARY => 24,
        basemap::line::ROAD_RESIDENTIAL => 25,
        basemap::line::ROAD_SERVICE => 26,
        basemap::line::ROAD_TRACK => 27,
        basemap::line::ROAD_CYCLEWAY => 28,
        basemap::line::ROAD_PATH => 29,
        _ => 25,
    }
}

/// The theme colour for a base-map pixel code (0 is the ground).
pub fn color(code: u8) -> u16 {
    use tornante_draw::chrome::rgb;
    match code {
        0 => super::GROUND_COLOR,
        basemap::area::SEA => rgb(0x18, 0x2a, 0x42),
        basemap::area::WATER => rgb(0x24, 0x3c, 0x58),
        basemap::area::WOOD => rgb(0x1a, 0x36, 0x20),
        basemap::area::GREEN => rgb(0x1e, 0x30, 0x22),
        basemap::area::FARMLAND => rgb(0x2a, 0x2a, 0x22),
        basemap::area::URBAN => rgb(0x24, 0x26, 0x2a),
        basemap::area::SAND => rgb(0x34, 0x30, 0x24),
        basemap::area::LANDUSE => rgb(0x26, 0x28, 0x2a),
        basemap::area::BUILDING => rgb(0x38, 0x38, 0x40),
        10 => rgb(0x40, 0x70, 0xb0),
        11..=13 => rgb(0x3a, 0x62, 0x86),
        29 => rgb(0x4a, 0x3a, 0x2e),
        26 | 27 => rgb(0x3a, 0x34, 0x30),
        28 => rgb(0x30, 0x38, 0x58),
        25 => rgb(0x36, 0x36, 0x3a),
        24 => rgb(0x40, 0x40, 0x44),
        23 => rgb(0x4c, 0x4c, 0x50),
        22 => rgb(0x58, 0x50, 0x48),
        21 => rgb(0x64, 0x54, 0x48),
        20 => rgb(0x70, 0x54, 0x54),
        _ => super::GROUND_COLOR,
    }
}

fn mercator_y(lat: f32) -> f32 {
    let s = libm::sinf(lat * core::f32::consts::PI / 180.0).clamp(-0.999_999, 0.999_999);
    0.5 - libm::logf((1.0 + s) / (1.0 - s)) / (4.0 * core::f32::consts::PI)
}

fn lat_from_y(y: f32) -> f32 {
    let n = core::f32::consts::PI * (1.0 - 2.0 * y);
    libm::atanf(libm::expf(n)) * 2.0 * 180.0 / core::f32::consts::PI - 90.0
}

/// The tile's affine map into ride-frame metres, using straight-line
/// latitude across a tile (exact longitude; sub-pixel at close zooms).
fn tile_affine(key: MapKey, frame: RideFrame) -> (Point, Point) {
    let world = (1u64 << key.zoom) as f32;
    let x0 = key.x as f32 / world;
    let x1 = (key.x + 1) as f32 / world;
    let y0 = key.y as f32 / world;
    let y1 = (key.y + 1) as f32 / world;
    let (lon_west, lon_east) = (x0 * 360.0 - 180.0, x1 * 360.0 - 180.0);
    let (lat_north, lat_south) = (lat_from_y(y0), lat_from_y(y1));
    let e7 = |lat: f32, lon: f32| {
        (
            libm::roundf(lat * 1e7) as i32,
            libm::roundf(lon * 1e7) as i32,
        )
    };
    let (nw, ne, sw) = (
        e7(lat_north, lon_west),
        e7(lat_north, lon_east),
        e7(lat_south, lon_west),
    );
    let nw = frame.place(nw.0, nw.1);
    let ne = frame.place(ne.0, ne.1);
    let sw = frame.place(sw.0, sw.1);
    let scale = ((ne.0 - nw.0) / 65535.0, (sw.1 - nw.1) / 65535.0);
    (nw, scale)
}

/// The zoom best matching the current screen scale, 9..=17.
pub fn zoom_for(px_per_m: f32, lat_e7: i32) -> u8 {
    if !px_per_m.is_finite() || px_per_m <= 0.0 {
        return 17;
    }
    let screen_m = 1.0 / px_per_m;
    let cos = libm::cosf(lat_e7 as f32 * 1e-7 * core::f32::consts::PI / 180.0)
        .abs()
        .max(0.05);
    let mut best = 17u8;
    let mut best_ratio = f32::INFINITY;
    for zoom in 9..=17u8 {
        let resolution = 156_543.03 * cos / (1u32 << zoom) as f32;
        let ratio = if resolution > screen_m {
            resolution / screen_m
        } else {
            screen_m / resolution
        };
        if ratio < best_ratio {
            best_ratio = ratio;
            best = zoom;
        }
    }
    best
}

/// Web-Mercator tile keys covering a convex lat/lon view, nearest first.
pub fn view_keys(
    zoom: u8,
    corners: &[(i32, i32); 4],
    centre: (i32, i32),
) -> heapless::Vec<MapKey, WANTS> {
    let mut keys = heapless::Vec::<MapKey, WANTS>::new();
    let mercator = |(lat, lon): (i32, i32)| {
        (
            (lon as f32 / 1e7 + 180.0) / 360.0,
            mercator_y(lat as f32 / 1e7),
        )
    };
    let points = corners.map(mercator);
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
    );
    for (x, y) in points {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let world = (1u64 << zoom) as f32;
    let limit = (1i64 << zoom) - 1;
    let range = |low: f32, high: f32| -> (i64, i64) {
        let first = libm::floorf(low * world) as i64;
        let last = libm::ceilf(high * world) as i64 - 1;
        (first.clamp(0, limit), last.clamp(0, limit))
    };
    let (x0, x1) = range(min_x, max_x);
    let (y0, y1) = range(min_y, max_y);
    let (cx, cy) = mercator(centre);
    let centre_tx = libm::floorf(cx * world) as i64;
    let centre_ty = libm::floorf(cy * world) as i64;
    let mut candidates = heapless::Vec::<(u64, MapKey), 64>::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x - centre_tx;
            let dy = y - centre_ty;
            let distance = (dx * dx + dy * dy) as u64;
            let _ = candidates.push((
                distance,
                MapKey {
                    zoom,
                    x: x.clamp(0, limit) as u32,
                    y: y.clamp(0, limit) as u32,
                },
            ));
        }
    }
    candidates.sort_unstable_by_key(|&(distance, _)| distance);
    for (_, key) in candidates {
        if keys.push(key).is_err() {
            break;
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;
    use terrain::tile::crc32;

    fn tile_bytes() -> Vec<u8> {
        let mut out = std::vec![0u8; 32];
        out[..2].copy_from_slice(b"VM");
        out[2] = 1;
        out[3] = 9;
        out[4..8].copy_from_slice(&256u32.to_le_bytes());
        out[8..12].copy_from_slice(&256u32.to_le_bytes());
        out[12..14].copy_from_slice(&1u16.to_le_bytes());
        out[14..16].copy_from_slice(&1u16.to_le_bytes());
        out[16..20].copy_from_slice(&1u32.to_le_bytes());
        out[20..24].copy_from_slice(&6u32.to_le_bytes());
        out.extend_from_slice(&[basemap::area::WATER, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&[basemap::line::ROAD_PRIMARY, 0, 0, 0]);
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        for (x, y) in [
            (0, 0),
            (65535, 0),
            (65535, 65535),
            (0, 65535),
            (32767, 0),
            (32767, 65535),
        ] {
            out.extend_from_slice(&(x as u16).to_le_bytes());
            out.extend_from_slice(&(y as u16).to_le_bytes());
        }
        let crc = crc32(&out);
        out[24..28].copy_from_slice(&crc.to_le_bytes());
        out
    }

    #[test]
    fn a_base_tile_rasterises_its_area_and_line() {
        let bytes = tile_bytes();
        let key = MapKey {
            zoom: 9,
            x: 256,
            y: 256,
        };
        let tile = MapTile::parse(&bytes, 9, 256, 256).unwrap();
        let ride = RideFrame::at((-1_760_000, 3_520_000));
        let mut base = BaseMap::default();
        assert!(base.insert(&[key], key, tile, ride));
        assert!(base.has_features());
        let at = &tornante_draw::scaled::BASE;
        let ground = super::super::ground(at, super::super::ground_rect(at));
        let pose = super::super::pose::Pose::new(super::super::Reach::default(), &ground, 0);
        let projection = pose.projection((0.0, 0.0));
        let mut pixels = std::boxed::Box::new([[0u8; WIDTH]; GROUND_ROWS]);
        base.draw(&projection, &ground.drawn, &mut pixels, false);
        let mut water = 0;
        let mut road = 0;
        for row in &pixels[..ground.drawn.height()] {
            for &pixel in row {
                if pixel == basemap::area::WATER {
                    water += 1;
                } else if pixel == line_pixel(basemap::line::ROAD_PRIMARY) {
                    road += 1;
                }
            }
        }
        assert!(water > 1000, "water pixels: {water}");
        assert!(road > 10, "road pixels: {road}");
        base.draw(&projection, &ground.drawn, &mut pixels, true);
        let water = pixels[..ground.drawn.height()]
            .iter()
            .flatten()
            .filter(|&&pixel| pixel == basemap::area::WATER || pixel == basemap::area::SEA)
            .count();
        assert_eq!(water, 0, "plain water hides sea and water areas");
    }

    /// A tile of `buildings` squares and one line of each class in `lines`,
    /// each across the tile's middle.
    fn town(key: MapKey, buildings: usize, lines: &[u8]) -> Vec<u8> {
        let mut out = std::vec![0u8; 32];
        out[..2].copy_from_slice(b"VM");
        out[2] = 1;
        out[3] = key.zoom;
        out[4..8].copy_from_slice(&key.x.to_le_bytes());
        out[8..12].copy_from_slice(&key.y.to_le_bytes());
        out[12..14].copy_from_slice(&(buildings as u16).to_le_bytes());
        out[14..16].copy_from_slice(&(lines.len() as u16).to_le_bytes());
        out[16..20].copy_from_slice(&(buildings as u32).to_le_bytes());
        let points = 4 * buildings + 2 * lines.len();
        out[20..24].copy_from_slice(&(points as u32).to_le_bytes());
        for ring in 0..buildings as u32 {
            out.extend_from_slice(&[basemap::area::BUILDING, 0, 1, 0]);
            out.extend_from_slice(&ring.to_le_bytes());
        }
        for (index, &class) in lines.iter().enumerate() {
            out.extend_from_slice(&[class, 0, 0, 0]);
            out.extend_from_slice(&((4 * buildings + 2 * index) as u32).to_le_bytes());
            out.extend_from_slice(&2u32.to_le_bytes());
        }
        for ring in 0..buildings as u32 {
            out.extend_from_slice(&(4 * ring).to_le_bytes());
            out.extend_from_slice(&4u32.to_le_bytes());
        }
        let square = [(0u16, 0u16), (900, 0), (900, 900), (0, 900)];
        let across = [(0u16, 32_767u16), (65_535, 32_767)];
        let squares = square.iter().cycle().take(4 * buildings);
        for (x, y) in squares.chain(across.iter().cycle().take(2 * lines.len())) {
            out.extend_from_slice(&x.to_le_bytes());
            out.extend_from_slice(&y.to_le_bytes());
        }
        let crc = crc32(&out);
        out[24..28].copy_from_slice(&crc.to_le_bytes());
        out
    }

    fn put(base: &mut BaseMap, view: &[MapKey], key: MapKey, bytes: &[u8]) -> bool {
        let tile = MapTile::parse(bytes, key.zoom, key.x, key.y).unwrap();
        base.insert(view, key, tile, RideFrame::at((0, 0)))
    }

    fn neighbours() -> [MapKey; 4] {
        [0, 1, 2, 3].map(|x| MapKey { zoom: 16, x, y: 0 })
    }

    fn features(base: &BaseMap, key: MapKey) -> (usize, usize) {
        let tile = base.held[..base.tiles]
            .iter()
            .position(|held| held.key == Some(key))
            .unwrap();
        let (areas, lines) = (base.area_range(tile), base.line_range(tile));
        (areas.1 - areas.0, lines.1 - lines.0)
    }

    #[test]
    fn every_line_class_is_drawn() {
        let key = MapKey {
            zoom: 9,
            x: 256,
            y: 256,
        };
        let ride = RideFrame::at((-3_510_000, 3_520_000));
        let at = &tornante_draw::scaled::BASE;
        let ground = super::super::ground(at, super::super::ground_rect(at));
        let pose = super::super::pose::Pose::new(super::super::Reach::default(), &ground, 0);
        let classes = (basemap::line::COASTLINE..=basemap::line::STREAM)
            .chain(basemap::line::ROAD_MOTORWAY..=basemap::line::ROAD_PATH);
        for class in classes {
            let bytes = town(key, 0, &[class]);
            let mut base = BaseMap::default();
            let tile = MapTile::parse(&bytes, 9, 256, 256).unwrap();
            assert!(base.insert(&[key], key, tile, ride));
            // Stand on the line, wherever the tile's middle falls.
            let middle = base.world(0, 32_767, 32_767);
            let mut pixels = std::boxed::Box::new([[0u8; WIDTH]; GROUND_ROWS]);
            base.draw(&pose.projection(middle), &ground.drawn, &mut pixels, false);
            let drawn = pixels.iter().flatten();
            let drawn = drawn.filter(|&&p| p == line_pixel(class)).count();
            assert!(drawn >= 200, "line class {class}: {drawn} px");
        }
    }

    #[test]
    fn a_full_cache_drops_buildings_before_roads() {
        let view = neighbours();
        let roads = [basemap::line::ROAD_RESIDENTIAL; 40];
        let mut base = BaseMap::default();
        assert!(put(
            &mut base,
            &view,
            view[0],
            &town(view[0], 1_000, &roads)
        ));
        assert!(!put(
            &mut base,
            &view,
            view[1],
            &town(view[1], 1_500, &roads)
        ));
        let (buildings, lines) = features(&base, view[1]);
        assert_eq!(lines, 40);
        assert!((900..1_500).contains(&buildings), "{buildings}");
    }

    #[test]
    fn a_nearer_tile_takes_the_room_of_farther_ones() {
        let view = neighbours();
        let mut base = BaseMap::default();
        for key in [view[1], view[2]] {
            assert!(put(&mut base, &view, key, &town(key, 1_000, &[])));
        }
        assert!(put(&mut base, &view, view[0], &town(view[0], 1_000, &[])));
        assert!(base.holds(view[0]) && base.holds(view[1]) && !base.holds(view[2]));
    }

    #[test]
    fn a_cut_tile_is_asked_for_again_once_it_is_nearer_or_a_tile_has_left() {
        let [a, b, c, _] = neighbours();
        let mut held = BaseMap::default();
        for key in [a, b, c] {
            put(&mut held, &[a, b, c], key, &town(key, 1_000, &[]));
        }
        held.look_at(&[a, b, c]);
        assert!(held.holds(c), "the same view leaves it cut");

        let mut nearer = held.clone();
        nearer.look_at(&[c, a, b]);
        assert!(!nearer.holds(c) && nearer.holds(a) && nearer.holds(b));
        assert!(put(&mut nearer, &[c, a, b], c, &town(c, 1_000, &[])));
        assert_eq!(features(&nearer, c), (1_000, 0));

        held.look_at(&[b, c]);
        assert!(!held.holds(c) && held.holds(b));
        assert!(put(&mut held, &[b, c], c, &town(c, 1_000, &[])));
    }

    #[test]
    fn the_zoom_follows_the_screen_scale_and_view_keys_cover_the_view() {
        // Screen resolution of z10 at the equator.
        let metre_per_px = 156_543.03 / (1u32 << 10) as f32;
        assert_eq!(zoom_for(1.0 / metre_per_px, 0), 10);
        // Close riding views reach z17.
        assert_eq!(zoom_for(1.25, 480_000_000), 17);
        let corners = [
            (-10_000, -10_000),
            (-10_000, 10_000),
            (10_000, 10_000),
            (10_000, -10_000),
        ];
        let keys = view_keys(14, &corners, (0, 0));
        assert!(!keys.is_empty());
        assert!(keys.len() <= WANTS);
        assert!(keys.iter().all(|key| key.zoom == 14));
        assert!(keys.iter().any(|key| key.x == 8192 && key.y == 8192));
    }
}
