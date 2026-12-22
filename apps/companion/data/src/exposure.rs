//! Where the rider's roads are dark at night, or shaded in summer, over every
//! ride on this iPhone.
//!
//! Rides are laid on a grid of cells about 55 m wide, a little wider than a
//! receiver strays. A cell is dark, or shaded, when at least half the rides
//! through it found it so: one lamp out or one cloud does not decide a road.

use crate::analytics;
use crate::device::Civil;
use crate::shapes::{Exposure, ExposureRide, ExposureStretch, LightLine};
use crate::surroundings::{seen, Seen};
use crate::sun;
use crate::track::{camera, metres, thinned, Frame, Track, JOIN_M};
use std::collections::{HashMap, HashSet};

const CELL_DEG: f64 = 0.0005;
/// Summer is when the sun stands this far on the rider's side of the
/// equator: mid-April to late August in the north, when the leaves are out.
const SUMMER_DEG: f64 = 10.0;
/// A stretch shorter than this is a gap between lamps or a single tree.
const STRETCH_M: f64 = 300.0;
/// A stretch may be broken by this much of the other kind.
const GAP_M: f64 = 60.0;
/// A ride with less of its road judged than this is not ranked.
const RANKED_M: f64 = 1_000.0;
const LISTED: usize = 8;
/// The map holds what lies this near the middle of the rides: one ride on
/// holiday would shrink every road at home to a dot.
const HOME_M: f64 = 40_000.0;

type Cell = (i32, i32);

fn cell((lat, lon): (f64, f64)) -> Cell {
    // Longitude cells keep their width within each degree of latitude.
    let squeeze = lat.round().to_radians().cos().max(0.05);
    ((lat / CELL_DEG).floor() as i32, (lon * squeeze / CELL_DEG).floor() as i32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    Dark,
    Shade,
}

impl Search {
    pub fn parse(word: &str) -> Search {
        match word {
            "shade" => Search::Shade,
            _ => Search::Dark,
        }
    }

    /// Whether a sample is what is searched for; `None` when it cannot say.
    fn wants(self, seen: Seen, summer: bool) -> Option<bool> {
        match (self, seen) {
            (Search::Dark, Seen::Dark) => Some(true),
            (Search::Dark, Seen::Lit) => Some(false),
            (Search::Shade, Seen::Shade) if summer => Some(true),
            (Search::Shade, Seen::Sun) if summer => Some(false),
            _ => None,
        }
    }
}

struct Road {
    id: String,
    start: i64,
    /// Every judged sample at least ten metres after the one before.
    points: Vec<((f64, f64), bool)>,
}

#[derive(Default)]
struct Tally {
    rides: u32,
    found: u32,
}

impl Tally {
    fn is_found(&self) -> bool {
        self.found * 2 >= self.rides
    }
}

fn road(id: &str, track: &Track, search: Search) -> Option<Road> {
    let start = track.start?;
    let first = (0..track.len()).find_map(|i| track.place(i))?;
    let summer = sun::declination(start as f64) * first.0.signum() >= SUMMER_DEG;
    let mut points: Vec<((f64, f64), bool)> = Vec::new();
    for (i, seen) in seen(track).into_iter().enumerate() {
        let (Some(place), Some(found)) = (track.place(i), seen.and_then(|seen| search.wants(seen, summer))) else { continue };
        if points.last().is_none_or(|&(last, _)| metres(last, place) >= 10.0) {
            points.push((place, found));
        }
    }
    (points.len() > 1).then(|| Road { id: id.into(), start, points })
}

fn tally(roads: &[Road]) -> HashMap<Cell, Tally> {
    let mut cells: HashMap<Cell, Tally> = HashMap::new();
    for road in roads {
        // Each ride has one vote in a cell, however long it stood there.
        let mut votes: HashMap<Cell, i32> = HashMap::new();
        for &(place, found) in &road.points {
            *votes.entry(cell(place)).or_default() += if found { 1 } else { -1 };
        }
        for (cell, vote) in votes {
            let tally = cells.entry(cell).or_default();
            tally.rides += 1;
            tally.found += u32::from(vote >= 0);
        }
    }
    cells
}

/// The middle of the rides: the median of where they went.
fn home(roads: &[Road]) -> Option<(f64, f64)> {
    let middle = |pick: fn(&(f64, f64)) -> f64| {
        let mut all: Vec<f64> = roads.iter().flat_map(|r| r.points.iter().step_by(10)).map(|(place, _)| pick(place)).collect();
        all.sort_by(f64::total_cmp);
        all.get(all.len() / 2).copied()
    };
    Some((middle(|p| p.0)?, middle(|p| p.1)?))
}

pub fn exposure(rides: &[(&str, Track)], search: Search, tz_min: i64) -> Exposure {
    let mut roads: Vec<Road> = rides.iter().filter_map(|(id, track)| road(id, track, search)).collect();
    roads.sort_by_key(|road| std::cmp::Reverse(road.start));
    let cells = tally(&roads);
    let lines = home(&roads).map_or(Vec::new(), |home| map(&roads, &cells, home, search));
    Exposure {
        has_data: !lines.is_empty(),
        note: note(search, rides.is_empty(), roads.len()),
        lines,
        stretches: stretches(&roads, &cells, search),
        rides: ranked(&roads, tz_min),
    }
}

fn note(search: Search, none: bool, used: usize) -> String {
    let count = |n: usize| if n == 1 { "1 ride".to_string() } else { format!("{n} rides") };
    match (search, used) {
        _ if none => "No rides on this iPhone yet.".into(),
        (Search::Dark, 0) => "No ride after dark has light readings yet. The bike computer records them from this version on.".into(),
        (Search::Shade, 0) => "No summer ride by day has light readings yet. The bike computer records them from this version on.".into(),
        (Search::Dark, n) => format!("From {} after dark.", count(n)),
        (Search::Shade, n) => format!("From {} by day in the leafy half of the year.", count(n)),
    }
}

fn map(roads: &[Road], cells: &HashMap<Cell, Tally>, home: (f64, f64), search: Search) -> Vec<LightLine> {
    let near = |place: (f64, f64)| metres(home, place) <= HOME_M;
    let Some(frame) = Frame::around(roads.iter().flat_map(|r| &r.points).map(|&(place, _)| place).filter(|&p| near(p))) else {
        return Vec::new();
    };
    let mut drawn: HashSet<(Cell, Cell)> = HashSet::new();
    let mut paths = [(String::new(), 0.0), (String::new(), 0.0)];
    for road in roads {
        let mut from = road.points[0].0;
        for &(place, _) in &road.points[1..] {
            let (a, b) = (cell(from), cell(place));
            if a == b {
                continue;
            }
            let last = std::mem::replace(&mut from, place);
            let step = metres(last, place);
            // A road ridden again is drawn once.
            if step > JOIN_M || !near(last) || !near(place) || !drawn.insert((a.min(b), a.max(b))) {
                continue;
            }
            let (path, length) = &mut paths[usize::from(!cells[&b].is_found())];
            frame.stroke(path, last, place);
            *length += step;
        }
    }
    let total: f64 = paths.iter().map(|(_, length)| length).sum();
    let names = match search {
        Search::Dark => [("dark", "Dark", "vana.accent"), ("lit", "Lit", "vana.amber")],
        Search::Shade => [("shade", "Shaded", "vana.accent"), ("sun", "Open to the sun", "vana.amber")],
    };
    names
        .into_iter()
        .zip(paths)
        .filter(|(_, (path, _))| !path.is_empty())
        .map(|((key, label, ink), (path, length))| LightLine {
            key: key.into(),
            label: label.into(),
            ink: ink.into(),
            dashed: false,
            path,
            distance: format!("{:.1} km", length / 1000.0),
            share: format!("{:.0}%", length / total * 100.0),
        })
        .collect()
}

/// The longest dark or shaded stretches, each road once.
fn stretches(roads: &[Road], cells: &HashMap<Cell, Tally>, search: Search) -> Vec<ExposureStretch> {
    let mut found: Vec<(f64, Vec<(f64, f64)>)> = Vec::new();
    for road in roads {
        let mut run: Vec<(f64, f64)> = Vec::new();
        // The run's length, and how far past its last wanted point it reaches.
        let (mut length, mut past, mut kept) = (0.0, 0.0, 0);
        let mut close = |run: &mut Vec<(f64, f64)>, length: &mut f64, past: &mut f64, kept: usize| {
            run.truncate(kept);
            let metres = *length - *past;
            if metres >= STRETCH_M {
                found.push((metres, std::mem::take(run)));
            }
            run.clear();
            (*length, *past) = (0.0, 0.0);
        };
        for &(place, _) in &road.points {
            let step = run.last().map_or(0.0, |&last| metres(last, place));
            if step > JOIN_M {
                close(&mut run, &mut length, &mut past, kept);
            }
            let wanted = cells[&cell(place)].is_found();
            if run.is_empty() && !wanted {
                continue;
            }
            if !run.is_empty() {
                length += step;
            }
            run.push(place);
            if wanted {
                (past, kept) = (0.0, run.len());
            } else {
                past += step;
                if past > GAP_M {
                    close(&mut run, &mut length, &mut past, kept);
                }
            }
        }
        close(&mut run, &mut length, &mut past, kept);
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut covered: HashSet<Cell> = HashSet::new();
    let mut listed = Vec::new();
    for (length, places) in found {
        let own: HashSet<Cell> = places.iter().map(|&p| cell(p)).collect();
        if own.intersection(&covered).count() * 2 > own.len() {
            continue;
        }
        let rides = own.iter().map(|cell| cells[cell].rides).max().unwrap_or(0);
        covered.extend(&own);
        let (map_latitude, map_longitude, map_zoom) = camera(&places);
        listed.push(ExposureStretch {
            id: format!("stretch-{}", listed.len()),
            title: match search {
                Search::Dark => format!("{:.1} km dark", length / 1000.0),
                Search::Shade => format!("{:.1} km shaded", length / 1000.0),
            },
            detail: if rides == 1 { "Ridden once".into() } else { format!("Ridden {rides} times") },
            route: thinned(&places, 200),
            map_latitude,
            map_longitude,
            map_zoom,
        });
        if listed.len() == LISTED {
            break;
        }
    }
    listed
}

/// The rides with most of their judged road dark or shaded.
fn ranked(roads: &[Road], tz_min: i64) -> Vec<ExposureRide> {
    let mut rides: Vec<(f64, f64, &Road)> = roads
        .iter()
        .filter_map(|road| {
            let (mut wanted, mut total) = (0.0, 0.0);
            for pair in road.points.windows(2) {
                let step = metres(pair[0].0, pair[1].0);
                if step <= JOIN_M {
                    total += step;
                    wanted += if pair[1].1 { step } else { 0.0 };
                }
            }
            (total >= RANKED_M).then(|| (wanted / total, total, road))
        })
        .collect();
    rides.sort_by(|a, b| b.0.total_cmp(&a.0));
    rides
        .into_iter()
        .take(LISTED)
        .map(|(share, total, road)| ExposureRide {
            id: road.id.clone(),
            title: analytics::short_date(&Civil::of(road.start + tz_min * 60)),
            distance: format!("{:.1} km", total / 1000.0),
            share: (share * 100.0).round(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Fit;
    use crate::track::tests::northward;

    const JUNE_NOON: i64 = 1_782_039_600;
    const JUNE_NIGHT: i64 = JUNE_NOON + 11 * 3600;
    const DECEMBER_NOON: i64 = 1_797_854_280;

    /// 5 km north; dark or shaded from 2 km to 3 km.
    fn ride(low: f64, high: f64) -> Fit {
        let mut fit = northward(1000);
        fit.light = (0..1000).map(|i| if (400..600).contains(&i) { low } else { high }).collect();
        fit
    }

    #[test]
    fn a_dark_kilometre_is_found_once_however_often_it_is_ridden() {
        let fit = ride(3.0, 60.0);
        let rides = [("a", Track::new(&fit, Some(JUNE_NIGHT))), ("b", Track::new(&fit, Some(JUNE_NIGHT + 86_400)))];
        let found = exposure(&rides, Search::Dark, 120);
        assert_eq!(found.note, "From 2 rides after dark.");
        assert_eq!(found.stretches.len(), 1);
        assert_eq!(found.stretches[0].title, "1.0 km dark");
        assert_eq!(found.stretches[0].detail, "Ridden 2 times");
        assert!((found.stretches[0].map_latitude - 48.0225).abs() < 0.001);
        assert_eq!(found.lines.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["dark", "lit"]);
        assert_eq!(found.rides[0].share, 20.0);
        // Night rides say nothing of shade.
        assert!(!exposure(&rides, Search::Shade, 120).has_data);
    }

    #[test]
    fn most_rides_through_a_road_decide_it() {
        let (dark, lit) = (ride(3.0, 60.0), ride(60.0, 60.0));
        let night = |n: i64| Some(JUNE_NIGHT + n * 86_400);
        let rides = [("a", Track::new(&dark, night(0))), ("b", Track::new(&lit, night(1))), ("c", Track::new(&lit, night(2)))];
        assert!(exposure(&rides, Search::Dark, 0).stretches.is_empty());
    }

    #[test]
    fn shade_counts_in_summer_only() {
        let fit = ride(300.0, 3_000.0);
        let summer = exposure(&[("a", Track::new(&fit, Some(JUNE_NOON)))], Search::Shade, 0);
        assert_eq!(summer.stretches[0].title, "1.0 km shaded");
        let winter = exposure(&[("a", Track::new(&fit, Some(DECEMBER_NOON)))], Search::Shade, 0);
        assert!(!winter.has_data && winter.note.starts_with("No summer ride"));
    }

    #[test]
    fn a_ride_on_holiday_does_not_shrink_the_map_of_home() {
        let fit = ride(3.0, 60.0);
        let mut away = ride(3.0, 60.0);
        away.lat.truncate(200);
        away.lat.resize(1000, f64::NAN);
        away.lon = vec![2.0; 1000];
        let home = exposure(&[("a", Track::new(&fit, Some(JUNE_NIGHT)))], Search::Dark, 0);
        let both = [("a", Track::new(&fit, Some(JUNE_NIGHT))), ("b", Track::new(&away, Some(JUNE_NIGHT)))];
        assert_eq!(exposure(&both, Search::Dark, 0).lines[0].path, home.lines[0].path);
    }

    #[test]
    fn no_rides_say_so() {
        assert_eq!(exposure(&[], Search::Dark, 0).note, "No rides on this iPhone yet.");
    }
}
