//! A small route search over one loaded terrain road tile.
//!
//! This is the first on-device routing slice: it finds the shortest path
//! between the nodes nearest two points using the tile's road edges and
//! returns a bounded sequence of route points. It is deliberately local and
//! bounded; crossing tile boundaries and the full C606 reroute integration
//! come next.

use crate::geo::Point;
use crate::pack::Header;
use crate::tile::{Tile, flag};
use heapless::Vec;

pub const MAX_ROUTE_POINTS: usize = 128;
const MAX_VISITS: usize = 256;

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
