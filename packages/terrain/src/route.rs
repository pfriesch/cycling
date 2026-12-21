//! A small route search over one loaded terrain road tile.
//!
//! This is the first on-device routing slice: it finds the shortest path
//! between the nodes nearest two points using the tile's road edges and
//! returns a bounded sequence of route points. It is deliberately local and
//! bounded; crossing tile boundaries and the full C606 reroute integration
//! come next.

use crate::cache::{Cache, Lookup};
use crate::geo::Point;
use crate::pack::{Header, Source, TileKey};
use crate::tile::{Tile, flag};
use heapless::Vec;

pub const MAX_ROUTE_POINTS: usize = 128;
const MAX_VISITS: usize = 192;
const NO_PARENT: u16 = u16::MAX;

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<Point, MAX_ROUTE_POINTS>,
    pub length_m: f32,
    pub road_class: u8,
}

#[derive(Clone, Copy)]
struct Visit {
    node: u16,
    cost: f32,
    parent: Option<u16>,
    closed: bool,
}

fn point(header: &Header, key: crate::pack::TileKey, node: crate::tile::Node) -> Point {
    Point::of(header, key, node)
}

fn edge_length(
    tile: Tile<'_>,
    header: &Header,
    key: crate::pack::TileKey,
    edge: &crate::tile::Edge,
) -> f32 {
    let mut length = 0.0;
    let mut previous: Option<Point> = None;
    for node in tile.shape(edge) {
        let current = point(header, key, node);
        if let Some(previous) = previous {
            let (east, north) = current.metres_from(previous, tile.lon_um);
            length += libm::sqrtf(east * east + north * north);
        }
        previous = Some(current);
    }
    length
}

fn nearest_node(
    tile: Tile<'_>,
    header: &Header,
    key: crate::pack::TileKey,
    target: Point,
) -> Option<u16> {
    if tile.node_count() == 0 {
        return None;
    }
    let origin = Point::of(header, key, tile.node(0));
    let mut best: Option<(f32, u16)> = None;
    for index in 0..tile.node_count() {
        let node = tile.node(index as u16);
        let candidate = point(header, key, node);
        let (east, north) = candidate.metres_from(origin, tile.lon_um);
        let (teast, tnorth) = target.metres_from(origin, tile.lon_um);
        let cost = (east - teast) * (east - teast) + (north - tnorth) * (north - tnorth);
        if best.is_none_or(|(best, _)| cost < best) {
            best = Some((cost, index as u16));
        }
    }
    best.map(|(_, node)| node)
}

fn visit(visits: &mut Vec<Visit, MAX_VISITS>, node: u16, cost: f32, parent: Option<u16>) -> bool {
    if let Some(existing) = visits.iter_mut().find(|visit| visit.node == node) {
        if cost < existing.cost {
            existing.cost = cost;
            existing.parent = parent;
        }
        return true;
    }
    visits
        .push(Visit {
            node,
            cost,
            parent,
            closed: false,
        })
        .is_ok()
}

/// Plan a route inside one tile from the nearest node to `from` to the
/// nearest node to `to`. Returns `None` when the bounded visit table fills
/// or the nodes are disconnected.
pub fn plan_tile(
    header: &Header,
    key: crate::pack::TileKey,
    tile: Tile<'_>,
    from: Point,
    to: Point,
) -> Option<Route> {
    let start = nearest_node(tile, header, key, from)?;
    let goal = nearest_node(tile, header, key, to)?;
    let mut visits = Vec::<Visit, MAX_VISITS>::new();
    visit(&mut visits, start, 0.0, None);
    while let Some(index) = visits
        .iter()
        .enumerate()
        .filter(|(_, visit)| !visit.closed)
        .min_by(|(_, a), (_, b)| a.cost.total_cmp(&b.cost))
        .map(|(index, _)| index)
    {
        if visits[index].node == goal {
            let mut points = Vec::new();
            let mut at = Some(goal);
            while let Some(node) = at {
                let visit = visits.iter().find(|visit| visit.node == node)?;
                points.push(point(header, key, tile.node(node))).ok()?;
                at = visit.parent;
            }
            points.reverse();
            let length_m = visits[index].cost;
            let road_class = tile
                .incident(goal)
                .next()
                .map(|(edge, _)| tile.edge(edge).class)
                .unwrap_or(0);
            return Some(Route {
                points,
                length_m,
                road_class,
            });
        }
        visits[index].closed = true;
        let node = visits[index].node;
        for (edge_index, ends) in tile.incident(node) {
            let edge = tile.edge(edge_index);
            if edge.has(flag::ONEWAY) && ends {
                continue;
            }
            let next = if edge.from == node {
                edge.to
            } else {
                edge.from
            };
            if edge.has(flag::ONEWAY) && edge.from != node {
                continue;
            }
            let cost = visits[index].cost + edge_length(tile, header, key, &edge);
            let parent = Some(node);
            if !visit(&mut visits, next, cost, parent) {
                return None;
            }
        }
    }
    None
}

#[derive(Clone, Copy)]
struct CrossVisit {
    node: Point,
    cost: f32,
    parent: u16,
    class: u8,
    closed: bool,
}

fn heuristic(from: Point, to: Point) -> f32 {
    let dlat = (to.lat - from.lat) as f32;
    let dlon = (to.lon - from.lon) as f32;
    libm::sqrtf(dlat * dlat + dlon * dlon) * 0.1
}

fn cross_visit(
    visits: &mut Vec<CrossVisit, MAX_VISITS>,
    node: Point,
    cost: f32,
    parent: u16,
    class: u8,
) -> Option<u16> {
    if let Some(index) = visits.iter().position(|visit| visit.node == node) {
        if cost < visits[index].cost {
            visits[index].cost = cost;
            visits[index].parent = parent;
            visits[index].class = class;
        }
        return Some(index as u16);
    }
    let index = visits.len();
    visits
        .push(CrossVisit {
            node,
            cost,
            parent,
            class,
            closed: false,
        })
        .ok()?;
    Some(index as u16)
}

fn load_tile(
    source: &mut impl Source,
    header: &Header,
    cache: &mut Cache<'_>,
    key: TileKey,
) -> bool {
    loop {
        match cache.load(source, header, key) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => return false,
        }
    }
}

fn nearby_node(
    source: &mut impl Source,
    header: &Header,
    cache: &mut Cache<'_>,
    target: Point,
) -> Option<Point> {
    let base = header.key(target.lat, target.lon)?;
    let mut best: Option<(f32, Point)> = None;
    for dr in -1..=1 {
        for dc in -1..=1 {
            let Some(key) = header.checked(i64::from(base.row) + dr, i64::from(base.col) + dc)
            else {
                continue;
            };
            if !load_tile(source, header, cache, key) {
                continue;
            }
            let Lookup::Ready(tile) = cache.get(key) else {
                continue;
            };
            let (south, west) = header.origin(key);
            let (teast, tnorth) = target.metres_from(
                Point {
                    lat: south,
                    lon: west,
                },
                tile.lon_um,
            );
            for index in 0..tile.node_count() {
                let point = Point::of(header, key, tile.node(index as u16));
                let (east, north) = point.metres_from(
                    Point {
                        lat: south,
                        lon: west,
                    },
                    tile.lon_um,
                );
                let cost = (east - teast) * (east - teast) + (north - tnorth) * (north - tnorth);
                if best.is_none_or(|(best, _)| cost < best) {
                    best = Some((cost, point));
                }
            }
        }
    }
    best.map(|(_, point)| point)
}

/// Plan a route across the loaded terrain tiles. The search is bounded by
/// `MAX_VISITS` and `MAX_ROUTE_POINTS` and loads tiles through the supplied
/// cache/source; it returns `None` if the bounded tables fill or no road
/// path connects the endpoints.
pub fn plan(
    source: &mut impl Source,
    header: &Header,
    cache: &mut Cache<'_>,
    from: Point,
    to: Point,
) -> Option<Route> {
    let start = nearby_node(source, header, cache, from)?;
    let goal = nearby_node(source, header, cache, to)?;
    let mut visits = Vec::<CrossVisit, MAX_VISITS>::new();
    cross_visit(&mut visits, start, 0.0, NO_PARENT, 0)?;
    while let Some(index) = visits
        .iter()
        .enumerate()
        .filter(|(_, visit)| !visit.closed)
        .min_by(|(_, a), (_, b)| {
            (a.cost + heuristic(a.node, goal)).total_cmp(&(b.cost + heuristic(b.node, goal)))
        })
        .map(|(index, _)| index)
    {
        if visits[index].node == goal {
            let mut points = Vec::new();
            let mut at = index as u16;
            loop {
                let visit = visits.get(usize::from(at))?;
                points.push(visit.node).ok()?;
                if visit.parent == NO_PARENT {
                    break;
                }
                at = visit.parent;
            }
            points.reverse();
            let class = visits[index].class;
            let length_m = visits[index].cost;
            return Some(Route {
                points,
                length_m,
                road_class: class,
            });
        }
        visits[index].closed = true;
        let (node, base_cost) = (visits[index].node, visits[index].cost);
        let Some(base) = header.key(node.lat, node.lon) else {
            continue;
        };
        let mut nexts = Vec::<(Point, f32, u8), 64>::new();
        for dr in -1..=1 {
            for dc in -1..=1 {
                let Some(key) = header.checked(i64::from(base.row) + dr, i64::from(base.col) + dc)
                else {
                    continue;
                };
                if !load_tile(source, header, cache, key) {
                    return None;
                }
                let Lookup::Ready(tile) = cache.get(key) else {
                    continue;
                };
                let (south, west) = header.origin(key);
                let x = node.lon - west;
                let y = node.lat - south;
                if x < 0 || y < 0 || x > header.tile as i32 || y > header.tile as i32 {
                    continue;
                }
                let Some(local) = tile.node_at(x as u16, y as u16) else {
                    continue;
                };
                for (edge_index, ends) in tile.incident(local) {
                    let edge = tile.edge(edge_index);
                    if edge.has(flag::ONEWAY) && ends {
                        continue;
                    }
                    let next = if edge.from == local {
                        edge.to
                    } else {
                        edge.from
                    };
                    let point = Point::of(header, key, tile.node(next));
                    let cost = edge_length(tile, header, key, &edge);
                    let _ = nexts.push((point, cost, edge.class));
                }
            }
        }
        for (point, cost, class) in nexts {
            cross_visit(&mut visits, point, base_cost + cost, index as u16, class)?;
        }
    }
    None
}
