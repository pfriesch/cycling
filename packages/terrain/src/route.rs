//! A route between two points along the pack's roads, weighing what each
//! road is and what it is made of against how far it goes.
//!
//! The search is A*. An edge costs its metres times [`Preferences::factor`],
//! which is at least 1, so the straight line to the goal never overestimates
//! what is left. A preference is a price, not a ban: a disliked road is taken
//! when the way round it costs more, so a rider is never left without a route.
//!
//! [`Planner::step`] does one bounded piece of work, a chunk of a tile read or
//! a few junctions, so a caller can interleave it with rendering. The search
//! holds [`MAX_NODES`] junctions. A route that needs more starts over with the
//! straight line weighing more, which visits fewer junctions and may miss the
//! cheapest route by up to that weight; past the last weight there is none.
use crate::cache::{Cache, Lookup};
use crate::geo::{self, Point};
use crate::pack::{Header, Source, TileKey};
use crate::tile::{Edge, Tile, class, flag, surface};

/// Junctions one search may reach.
pub const MAX_NODES: usize = 4096;
/// Points of a finished route; a longer one is thinned along its straights.
pub const ROUTE_POINTS: usize = 1024;
const TABLE: usize = 2 * MAX_NODES;
/// Junctions expanded in one step.
const EXPAND: usize = 32;
/// How much the straight line to the goal weighs, attempt by attempt.
const WEIGHTS: [f32; 4] = [1.0, 1.5, 3.0, 6.0];
/// The tiles are flat and the Earth is not: this keeps the straight line
/// under the road's own length.
const STRAIGHT: f32 = 0.995;
/// Tiles one attempt may load before the next weight has its turn: where
/// junctions are sparse, a wide search needs more tiles than the cache holds
/// and they evict each other.
const ATTEMPT_LOADS: u32 = 256;
/// Tiles one plan may load before it gives up.
const MAX_LOADS: u32 = 4096;
/// How far from the rider a route may start, or from the goal end, when the
/// nearest junction leads nowhere, as on a path that joins no road.
const APART_M: f32 = 250.0;
/// Junctions tried as the start: the nearest may be on such a path too.
const STARTS: u8 = 8;
/// Points of a route closer than this to the last one are left out.
const SPACING_M: f32 = 5.0;
/// How far a thinned route may cut a corner, metres, doubled only while it
/// still has too many points.
const TOLERANCE_M: f32 = 1.0;
/// Points one thinned stretch may span.
const SPAN: usize = 16;
const NONE: u16 = u16::MAX;

/// Which surfaces the rider wants under the wheels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    Any,
    /// Asphalt and concrete first; cobbles, gravel and dirt cost extra.
    #[default]
    Paved,
    /// Gravel first; asphalt costs a little extra, dirt and sand more.
    Gravel,
}

/// Which roads the rider wants to share with cars.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Traffic {
    Any,
    /// The more major the road, the more it costs.
    #[default]
    Quiet,
}

/// What the rider prefers to ride on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preferences {
    pub surface: Surface,
    pub traffic: Traffic,
    /// Seek out cycleways: every other road costs extra.
    pub cycleways: bool,
}

impl Preferences {
    /// Nothing preferred: the shortest route.
    pub const SHORTEST: Self = Self {
        surface: Surface::Any,
        traffic: Traffic::Any,
        cycleways: false,
    };

    /// What a metre of `edge` costs, in metres of the best road: 1 or more.
    pub fn factor(&self, edge: &Edge) -> f32 {
        let traffic = match (self.traffic, edge.class) {
            (Traffic::Any, _) => 0.0,
            (Traffic::Quiet, class::TRUNK) => 4.0,
            (Traffic::Quiet, class::PRIMARY) => 2.0,
            (Traffic::Quiet, class::SECONDARY) => 0.8,
            (Traffic::Quiet, class::TERTIARY) => 0.2,
            (Traffic::Quiet, _) => 0.0,
        };
        let cycleway = if self.cycleways && edge.class != class::CYCLEWAY {
            0.4
        } else {
            0.0
        };
        let surface = match self.surface {
            Surface::Any => 0.0,
            Surface::Paved => match ground(edge) {
                Ground::Smooth => 0.0,
                Ground::Rough => 0.8,
                Ground::Gravel => 3.0,
                Ground::Loose => 6.0,
                Ground::PerhapsLoose => 1.5,
            },
            Surface::Gravel => match ground(edge) {
                Ground::Gravel => 0.0,
                Ground::PerhapsLoose => 0.3,
                Ground::Loose | Ground::Smooth => 0.8,
                Ground::Rough => 1.2,
            },
        };
        1.0 + traffic + cycleway + surface
    }
}

enum Ground {
    Smooth,
    Rough,
    Gravel,
    Loose,
    /// A path nobody mapped the surface of.
    PerhapsLoose,
}

/// What `edge` is made of. A road without a mapped surface is taken for
/// asphalt, a track or a way only flagged unpaved for gravel.
fn ground(edge: &Edge) -> Ground {
    match edge.surface {
        surface::SMOOTH => Ground::Smooth,
        surface::ROUGH => Ground::Rough,
        surface::GRAVEL => Ground::Gravel,
        surface::LOOSE => Ground::Loose,
        _ if edge.has(flag::UNPAVED) => Ground::Gravel,
        _ if edge.class == class::PATH => Ground::PerhapsLoose,
        _ => Ground::Smooth,
    }
}

/// Whether `edge` is known to be gravel or softer.
fn unpaved(edge: &Edge) -> bool {
    matches!(ground(edge), Ground::Gravel | Ground::Loose)
}

/// A junction the search has reached. All zero bytes are valid.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Visit {
    point: Point,
    /// The cheapest way here so far, and that plus what is left at least.
    cost: f32,
    estimate: f32,
    /// The junction before this one; once the goal is found, along the
    /// route, the one after.
    link: u16,
    /// Its place in the heap; `NONE` once it is settled.
    place: u16,
}

/// The search's working memory, 112 KiB. All zero bytes are valid, so
/// composition may hand over zeroed memory.
#[repr(C)]
pub struct Work {
    visits: [Visit; MAX_NODES],
    /// Open junctions, the lowest estimate first.
    heap: [u16; MAX_NODES],
    /// Junctions by position, one more than their index; 0 is free.
    table: [u16; TABLE],
    points: [Point; ROUTE_POINTS],
}

impl Work {
    /// What zeroed memory holds, for a host.
    pub const fn empty() -> Self {
        const POINT: Point = Point { lat: 0, lon: 0 };
        Self {
            visits: [Visit {
                point: POINT,
                cost: 0.0,
                estimate: 0.0,
                link: 0,
                place: 0,
            }; MAX_NODES],
            heap: [0; MAX_NODES],
            table: [0; TABLE],
            points: [POINT; ROUTE_POINTS],
        }
    }
}

/// Where a plan stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Nothing asked for.
    Idle,
    Working,
    /// [`Planner::points`] holds the route.
    Done,
    /// No road joins the two points, or none within the planner's bounds.
    Failed,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Idle,
    /// Looking for the junction nearest `from`, then nearest `to`, in
    /// neighbour `tile` of the nine around it. `past_m` leaves out those as
    /// near as a start that led nowhere, and what the search reached from it.
    Ends {
        start: Option<Point>,
        tile: u8,
        best: Option<(f32, Point)>,
        past_m: f32,
    },
    Search,
    /// Writing the roads out from junction `at`.
    Trace {
        at: u16,
    },
    Done,
    Failed,
}

/// What a finished route is like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub length_m: f32,
    /// Metres known to be gravel or softer.
    pub unpaved_m: f32,
    /// Metres of trunk, primary and secondary road.
    pub major_m: f32,
}

pub struct Planner<'w> {
    work: &'w mut Work,
    from: Point,
    to: Point,
    preferences: Preferences,
    stage: Stage,
    start: Point,
    goal: Point,
    attempt: usize,
    starts: u8,
    start_m: f32,
    /// The settled junction nearest the goal, and how near.
    nearest: (f32, u16),
    /// The goal is one the search is known to reach.
    reachable: bool,
    /// Micrometres per micro-degree of longitude where it is shortest.
    lon_um: u32,
    visits: usize,
    open: usize,
    loads: u32,
    /// `loads` when this attempt began.
    loads_before: u32,
    points: usize,
    tolerance_m: f32,
    summary: Summary,
}

/// The tiles a junction's roads may be in: its own, and across an edge or
/// corner it lies on.
fn tiles_at(header: &Header, point: Point) -> impl Iterator<Item = TileKey> + '_ {
    let side = i64::from(header.tile);
    let (y, x) = (
        i64::from(point.lat) - i64::from(header.south),
        i64::from(point.lon) - i64::from(header.west),
    );
    let (row, col) = (y.div_euclid(side), x.div_euclid(side));
    let below = i64::from(y.rem_euclid(side) == 0);
    let left = i64::from(x.rem_euclid(side) == 0);
    (0..=below)
        .flat_map(move |r| (0..=left).map(move |c| (row - r, col - c)))
        .filter_map(|(row, col)| header.checked(row, col))
}

/// Every road leaving `point` in `tile` that may be ridden that way: the
/// edge, whether it is ridden from its `from` node, and where it leads.
fn leaving<'t>(
    header: &'t Header,
    tile: Tile<'t>,
    point: Point,
) -> impl Iterator<Item = (Edge, bool, Point)> + 't {
    let (south, west) = header.origin(tile.key);
    let local = tile.node_at((point.lon - west) as u16, (point.lat - south) as u16);
    local
        .into_iter()
        .flat_map(move |node| tile.incident(node))
        .filter_map(move |(index, ends_here)| {
            let edge = tile.edge(index);
            if edge.has(flag::ONEWAY) && ends_here {
                return None;
            }
            let next = if ends_here { edge.from } else { edge.to };
            Some((
                edge,
                !ends_here,
                Point::of(header, tile.key, tile.node(next)),
            ))
        })
}

fn length_m(header: &Header, tile: &Tile<'_>, edge: &Edge) -> f32 {
    let mut length = 0.0;
    let mut last = geo::edge_point(header, tile, edge, 0).0;
    for index in 1..Tile::points(edge) {
        let point = geo::edge_point(header, tile, edge, index).0;
        length += metres(last, point, tile.lon_um);
        last = point;
    }
    length
}

fn metres(a: Point, b: Point, lon_um: u32) -> f32 {
    let (east, north) = b.metres_from(a, lon_um);
    geo::length(east, north)
}

/// How far `p` lies from the line between `a` and `b`, metres.
fn off(p: Point, a: Point, b: Point, lon_um: u32) -> f32 {
    let (dx, dy) = b.metres_from(a, lon_um);
    let (x, y) = p.metres_from(a, lon_um);
    let square = dx * dx + dy * dy;
    let t = if square > 0.0 {
        ((x * dx + y * dy) / square).clamp(0.0, 1.0)
    } else {
        0.0
    };
    geo::length(x - t * dx, y - t * dy)
}

fn slot(point: Point) -> usize {
    let mixed = (point.lat as u32)
        .wrapping_mul(0x9E37_79B1)
        .rotate_left(15)
        .wrapping_add(point.lon as u32)
        .wrapping_mul(0x85EB_CA6B);
    (mixed ^ mixed >> 15) as usize % TABLE
}

/// One attempt has reached all the junctions it can hold.
struct Full;

impl<'w> Planner<'w> {
    pub fn new(work: &'w mut Work) -> Self {
        Self {
            work,
            from: Point::default(),
            to: Point::default(),
            preferences: Preferences::default(),
            stage: Stage::Idle,
            start: Point::default(),
            goal: Point::default(),
            attempt: 0,
            starts: 0,
            start_m: 0.0,
            nearest: (f32::INFINITY, NONE),
            reachable: false,
            lon_um: 0,
            visits: 0,
            open: 0,
            loads: 0,
            loads_before: 0,
            points: 0,
            tolerance_m: TOLERANCE_M,
            summary: Summary::default(),
        }
    }

    /// Plan from the junction nearest `from` to the one nearest `to`,
    /// dropping any plan under way.
    pub fn start(&mut self, from: Point, to: Point, preferences: Preferences) {
        self.from = from;
        self.to = to;
        self.preferences = preferences;
        self.starts = 1;
        self.loads = 0;
        self.points = 0;
        self.tolerance_m = TOLERANCE_M;
        self.summary = Summary::default();
        self.stage = Stage::Ends {
            start: None,
            tile: 0,
            best: None,
            past_m: -1.0,
        };
    }

    /// Forget the plan, finished or not.
    pub fn cancel(&mut self) {
        self.stage = Stage::Idle;
        self.points = 0;
    }

    pub fn progress(&self) -> Progress {
        match self.stage {
            Stage::Idle => Progress::Idle,
            Stage::Done => Progress::Done,
            Stage::Failed => Progress::Failed,
            Stage::Ends { .. } | Stage::Search | Stage::Trace { .. } => Progress::Working,
        }
    }

    /// The finished route, start first, following the roads' own shape.
    pub fn points(&self) -> &[Point] {
        match self.stage {
            Stage::Done => &self.work.points[..self.points],
            _ => &[],
        }
    }

    pub fn summary(&self) -> Summary {
        self.summary
    }

    /// One bounded piece of work.
    pub fn step(
        &mut self,
        source: &mut impl Source,
        header: &Header,
        cache: &mut Cache<'_>,
    ) -> Progress {
        let needs = match self.stage {
            Stage::Idle | Stage::Done | Stage::Failed => return self.progress(),
            Stage::Ends {
                start,
                tile,
                best,
                past_m,
            } => self.end(header, cache, start, tile, best, past_m),
            Stage::Search => self.search(header, cache),
            Stage::Trace { at } => self.trace(header, cache, at),
        };
        if let Err(key) = needs {
            match cache.load(source, header, key) {
                Ok(true) => {
                    self.loads += 1;
                    if self.loads > MAX_LOADS {
                        self.stage = Stage::Failed;
                    } else if matches!(self.stage, Stage::Search)
                        && self.loads - self.loads_before > ATTEMPT_LOADS
                    {
                        self.lean();
                    }
                }
                Ok(false) => {}
                Err(_) => self.stage = Stage::Failed,
            }
        }
        self.progress()
    }

    /// The nearest junction in one of the nine tiles around an end.
    fn end(
        &mut self,
        header: &Header,
        cache: &Cache<'_>,
        start: Option<Point>,
        tile: u8,
        mut best: Option<(f32, Point)>,
        past_m: f32,
    ) -> Result<(), TileKey> {
        let target = if start.is_none() { self.from } else { self.to };
        let Some(base) = header.key(target.lat, target.lon) else {
            self.stage = Stage::Failed;
            return Ok(());
        };
        let (row, col) = (i64::from(tile / 3) - 1, i64::from(tile % 3) - 1);
        if let Some(key) = header.checked(i64::from(base.row) + row, i64::from(base.col) + col) {
            match cache.get(key) {
                Lookup::Absent => return Err(key),
                Lookup::Missing => {}
                Lookup::Ready(tile) => {
                    for index in 0..tile.node_count() {
                        let point = Point::of(header, key, tile.node(index as u16));
                        let away = metres(target, point, tile.lon_um);
                        if away > past_m
                            && best.is_none_or(|(least, _)| away < least)
                            && (past_m < 0.0 || self.find(point).is_err())
                        {
                            best = Some((away, point));
                        }
                    }
                }
            }
        }
        if tile < 8 {
            self.stage = Stage::Ends {
                start,
                tile: tile + 1,
                best,
                past_m,
            };
            return Ok(());
        }
        match (start, best) {
            (_, None) => self.stage = Stage::Failed,
            (None, Some((away, _))) if past_m >= 0.0 && away > APART_M => {
                self.stage = Stage::Failed;
            }
            (None, Some((away, start))) => {
                self.start_m = away;
                self.stage = Stage::Ends {
                    start: Some(start),
                    tile: 0,
                    best: None,
                    past_m: -1.0,
                };
            }
            (Some(start), Some((_, goal))) => {
                self.start = start;
                self.goal = goal;
                self.lon_um = geo::lon_scale_um(start.lat).min(geo::lon_scale_um(goal.lat));
                self.attempt = 0;
                self.reachable = false;
                self.begin();
            }
        }
        Ok(())
    }

    /// Start the search over at this attempt's weight.
    fn begin(&mut self) {
        self.visits = 0;
        self.open = 0;
        self.loads_before = self.loads;
        self.nearest = (f32::INFINITY, NONE);
        self.work.table.fill(0);
        self.stage = Stage::Search;
        let _ = self.reach(self.start, 0.0, NONE);
    }

    fn search(&mut self, header: &Header, cache: &Cache<'_>) -> Result<(), TileKey> {
        for _ in 0..EXPAND {
            if self.open == 0 {
                self.nowhere();
                return Ok(());
            }
            let index = self.work.heap[0];
            let Visit { point, cost, .. } = self.work.visits[usize::from(index)];
            if point == self.goal {
                self.turn_round(index);
                return Ok(());
            }
            // Every tile first, so a junction is expanded whole or not yet.
            for key in tiles_at(header, point) {
                if matches!(cache.get(key), Lookup::Absent) {
                    return Err(key);
                }
            }
            self.settle_first();
            let left = metres(point, self.goal, self.lon_um);
            if left < self.nearest.0 {
                self.nearest = (left, index);
            }
            for key in tiles_at(header, point) {
                let Lookup::Ready(tile) = cache.get(key) else {
                    continue;
                };
                for (edge, _, next) in leaving(header, tile, point) {
                    let metres = length_m(header, &tile, &edge);
                    let there = cost + metres * self.preferences.factor(&edge);
                    if self.reach(next, there, index).is_err() {
                        self.lean();
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    /// The attempt needs more than there is: start over at the next weight.
    fn lean(&mut self) {
        self.attempt += 1;
        if self.attempt < WEIGHTS.len() {
            self.begin();
        } else {
            self.nowhere();
        }
    }

    /// The search ended without the goal: search again for the junction it
    /// reached nearest to it, else start from another one.
    fn nowhere(&mut self) {
        if self.nearest.0 <= APART_M && self.reachable {
            self.turn_round(self.nearest.1);
        } else if self.nearest.0 <= APART_M {
            self.goal = self.work.visits[usize::from(self.nearest.1)].point;
            self.reachable = true;
            self.attempt = 0;
            self.begin();
        } else if self.starts < STARTS {
            self.starts += 1;
            self.stage = Stage::Ends {
                start: None,
                tile: 0,
                best: None,
                past_m: self.start_m,
            };
        } else {
            self.stage = Stage::Failed;
        }
    }

    /// The junction at `point`, else its free slot in the table.
    fn find(&self, point: Point) -> Result<u16, usize> {
        let mut at = slot(point);
        while let Some(index) = self.work.table[at].checked_sub(1) {
            if self.work.visits[usize::from(index)].point == point {
                return Ok(index);
            }
            at = (at + 1) % TABLE;
        }
        Err(at)
    }

    /// `point` can be reached from junction `from` for `cost`.
    fn reach(&mut self, point: Point, cost: f32, from: u16) -> Result<(), Full> {
        let left = metres(point, self.goal, self.lon_um) * STRAIGHT * WEIGHTS[self.attempt];
        let index = match self.find(point) {
            Ok(index) => {
                let visit = &mut self.work.visits[usize::from(index)];
                if visit.place == NONE || cost >= visit.cost {
                    return Ok(());
                }
                visit.cost = cost;
                visit.estimate = cost + left;
                visit.link = from;
                index
            }
            Err(at) => {
                if self.visits == MAX_NODES {
                    return Err(Full);
                }
                let index = self.visits as u16;
                self.work.visits[self.visits] = Visit {
                    point,
                    cost,
                    estimate: cost + left,
                    link: from,
                    place: self.open as u16,
                };
                self.visits += 1;
                self.work.table[at] = index + 1;
                self.work.heap[self.open] = index;
                self.open += 1;
                index
            }
        };
        self.rise(usize::from(self.work.visits[usize::from(index)].place));
        Ok(())
    }

    fn estimate(&self, place: usize) -> f32 {
        self.work.visits[usize::from(self.work.heap[place])].estimate
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.work.heap.swap(a, b);
        for place in [a, b] {
            let index = usize::from(self.work.heap[place]);
            self.work.visits[index].place = place as u16;
        }
    }

    fn rise(&mut self, mut place: usize) {
        while place > 0 {
            let above = (place - 1) / 2;
            if self.estimate(place) >= self.estimate(above) {
                break;
            }
            self.swap(place, above);
            place = above;
        }
    }

    /// Take the first open junction out of the heap for good.
    fn settle_first(&mut self) {
        let index = usize::from(self.work.heap[0]);
        self.open -= 1;
        self.swap(0, self.open);
        self.work.visits[index].place = NONE;
        let mut place = 0;
        loop {
            let mut least = place;
            for below in [2 * place + 1, 2 * place + 2] {
                if below < self.open && self.estimate(below) < self.estimate(least) {
                    least = below;
                }
            }
            if least == place {
                return;
            }
            self.swap(place, least);
            place = least;
        }
    }

    /// The goal is found: point each junction of the route at the next one
    /// and write the route out from its start.
    fn turn_round(&mut self, goal: u16) {
        let (mut at, mut after) = (goal, NONE);
        loop {
            let before = core::mem::replace(&mut self.work.visits[usize::from(at)].link, after);
            if before == NONE {
                break;
            }
            after = at;
            at = before;
        }
        self.put(self.start, self.lon_um, true);
        self.stage = Stage::Trace { at };
    }

    /// Write out the road from junction `at` to the next.
    fn trace(&mut self, header: &Header, cache: &Cache<'_>, at: u16) -> Result<(), TileKey> {
        let Visit { point, link, .. } = self.work.visits[usize::from(at)];
        if link == NONE {
            self.put(point, self.lon_um, true);
            self.stage = Stage::Done;
            return Ok(());
        }
        let next = self.work.visits[usize::from(link)].point;
        // The road the search took: the cheapest of those between the two.
        let mut taken: Option<(f32, f32, TileKey, Edge, bool)> = None;
        for key in tiles_at(header, point) {
            let tile = match cache.get(key) {
                Lookup::Absent => return Err(key),
                Lookup::Missing => continue,
                Lookup::Ready(tile) => tile,
            };
            for (edge, forward, to) in leaving(header, tile, point) {
                if to != next {
                    continue;
                }
                let metres = length_m(header, &tile, &edge);
                let cost = metres * self.preferences.factor(&edge);
                if taken.is_none_or(|(least, ..)| cost < least) {
                    taken = Some((cost, metres, key, edge, forward));
                }
            }
        }
        let Some((_, metres, key, edge, forward)) = taken else {
            self.stage = Stage::Failed;
            return Ok(());
        };
        let Lookup::Ready(tile) = cache.get(key) else {
            return Err(key);
        };
        self.summary.length_m += metres;
        if unpaved(&edge) {
            self.summary.unpaved_m += metres;
        }
        if edge.class <= class::SECONDARY {
            self.summary.major_m += metres;
        }
        let last = Tile::points(&edge) - 1;
        for index in 1..=last {
            let index = if forward { index } else { last - index };
            let point = geo::edge_point(header, &tile, &edge, index).0;
            self.put(point, tile.lon_um, false);
        }
        self.stage = Stage::Trace { at: link };
        Ok(())
    }

    /// The route's next point, unless it is hardly past the last one. An
    /// `end` always stays, in place of a last point too close to it.
    fn put(&mut self, point: Point, lon_um: u32, end: bool) {
        if let Some(last) = self.points.checked_sub(1)
            && metres(self.work.points[last], point, lon_um) < SPACING_M
        {
            if end && last > 0 {
                self.work.points[last] = point;
            } else if end && self.work.points[last] != point {
                self.work.points[self.points] = point;
                self.points += 1;
            }
            return;
        }
        if self.points == ROUTE_POINTS {
            self.thin(lon_um);
        }
        self.work.points[self.points] = point;
        self.points += 1;
    }

    /// Drop the points that hardly bend the route until a quarter of the
    /// room is free.
    fn thin(&mut self, lon_um: u32) {
        loop {
            let points = &mut self.work.points[..self.points];
            let (mut kept, mut at) = (1, 0);
            while at + 1 < points.len() {
                let anchor = points[at];
                let straight = |to: usize| {
                    points[at + 1..to]
                        .iter()
                        .all(|&p| off(p, anchor, points[to], lon_um) <= self.tolerance_m)
                };
                let furthest = (at + SPAN).min(points.len() - 1);
                at = (at + 2..=furthest)
                    .take_while(|&to| straight(to))
                    .last()
                    .unwrap_or(at + 1);
                points[kept] = points[at];
                kept += 1;
            }
            self.points = kept;
            if kept <= ROUTE_POINTS * 3 / 4 {
                return;
            }
            self.tolerance_m *= 2.0;
        }
    }
}
