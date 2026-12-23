use super::Ground;
use super::roads::Detail;
use libm::roundf;
use tornante_domain::ride::course::follow::moving;
use tornante_domain::ride::geo::rotation;

pub type Point = (f32, f32);

const START_AHEAD_M: f32 = 300.0;
const AHEAD_S: f32 = 40.0;
const NEAREST_AHEAD_M: f32 = 150.0;
pub(super) const CLOSEST: Reach = Reach::new(NEAREST_AHEAD_M as u16, Detail::Streets);
const FURTHEST_AHEAD_M: f32 = 1_000.0;
const EASE_PER_FIX: f32 = 0.2;
/// Scale bars from the close riding view to the widest manual overview.
const BARS: [(f32, &[u8]); 10] = [
    (50_000.0, b"50 KM"),
    (20_000.0, b"20 KM"),
    (10_000.0, b"10 KM"),
    (5_000.0, b"5 KM"),
    (2_000.0, b"2 KM"),
    (1_000.0, b"1 KM"),
    (500.0, b"500 M"),
    (250.0, b"250 M"),
    (100.0, b"100 M"),
    (50.0, b"50 M"),
];
/// Manual map scales (metres shown from the rider to the top edge), from
/// close to a ~60 km overview; tapping the map steps through them and back
/// to automatic speed zoom.
pub const MANUAL_REACH_M: [f32; 9] = [
    250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0, 32_000.0, 50_000.0,
];
/// How far a manual pan may take the view from the rider.
const MAX_PAN_M: f32 = 60_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reach {
    ahead_m: u16,
    detail: Detail,
}

impl Default for Reach {
    fn default() -> Self {
        Zoom::default().reach()
    }
}

impl Reach {
    pub fn ahead_m(self) -> f32 {
        f32::from(self.ahead_m)
    }

    pub(super) const fn new(ahead_m: u16, detail: Detail) -> Self {
        Self { ahead_m, detail }
    }

    pub(super) fn detail(self) -> Detail {
        self.detail
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    ahead_m: f32,
    detail: Detail,
    /// `None` follows speed; `Some(index)` holds one manual scale.
    manual: Option<usize>,
    /// The view anchor's offset from the rider, in ride-frame metres.
    pan: (f32, f32),
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            ahead_m: START_AHEAD_M,
            detail: Detail::Streets,
            manual: None,
            pan: (0.0, 0.0),
        }
    }
}

impl Zoom {
    pub fn observe_riding_at(&mut self, speed_mm_s: u32) {
        if self.manual.is_some() || !moving(speed_mm_s) {
            return;
        }
        let goal =
            (speed_mm_s as f32 * (AHEAD_S / 1000.0)).clamp(NEAREST_AHEAD_M, FURTHEST_AHEAD_M);
        self.ahead_m += (goal - self.ahead_m) * EASE_PER_FIX;
        self.detail = self.detail.at(self.ahead_m);
    }

    pub fn reach(self) -> Reach {
        if let Some(index) = self.manual {
            let ahead = MANUAL_REACH_M[index.min(MANUAL_REACH_M.len() - 1)];
            return Reach::new(ahead as u16, Detail::default().at(ahead));
        }
        Reach::new(roundf(self.ahead_m) as u16, self.detail)
    }

    /// A tap on the map: automatic zoom, then each manual scale in turn, then
    /// back to automatic (which recentres on the rider).
    pub fn cycle(&mut self) {
        self.manual = match self.manual {
            None => Some(
                MANUAL_REACH_M
                    .iter()
                    .position(|&m| m >= self.ahead_m)
                    .unwrap_or(MANUAL_REACH_M.len() - 1),
            ),
            Some(index) if index + 1 < MANUAL_REACH_M.len() => Some(index + 1),
            Some(_) => {
                self.pan = (0.0, 0.0);
                None
            }
        };
    }

    pub fn pan(&self) -> (f32, f32) {
        self.pan
    }

    /// Move the view by a finger drag in screen pixels (x right, y down).
    pub fn pan_by_screen(&mut self, dx: f32, dy: f32, heading: u16, px_per_m: f32) {
        if !px_per_m.is_finite() || px_per_m <= 0.0 {
            return;
        }
        let (sin, cos) = tornante_domain::ride::geo::rotation(heading);
        let right = -dx / px_per_m;
        let ahead = dy / px_per_m;
        let east = right * cos + ahead * sin;
        let north = -right * sin + ahead * cos;
        self.pan.0 += east;
        self.pan.1 += north;
        let length = libm::sqrtf(self.pan.0 * self.pan.0 + self.pan.1 * self.pan.1);
        if length > MAX_PAN_M {
            let scale = MAX_PAN_M / length;
            self.pan.0 *= scale;
            self.pan.1 *= scale;
        }
    }

    pub fn end_drag(&mut self) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Pose {
    pub reach: Reach,
    /// The rider's screen position.
    pub rider: (i16, i16),
    /// Rows from the ground's top down to the rider: `reach` ahead.
    pub ahead_px: i16,
    /// The heading that is up, in `TURN`ths clockwise from north.
    pub heading: u16,
}

/// A pose about one point of the ride: east-north metres to screen pixels.
#[derive(Clone, Copy, Debug)]
pub struct Projection {
    here: Point,
    sin: f32,
    cos: f32,
    scale: f32,
    rider: Point,
}

impl Pose {
    /// The rider in the middle of what `ground` shows, three quarters of
    /// the way down it.
    pub fn new(reach: Reach, ground: &Ground, heading: u16) -> Self {
        let (drawn, shown) = (ground.drawn, ground.shown);
        let ahead_px = drawn.height() * 3 / 4;
        Self {
            reach,
            rider: (
                ((shown.left + shown.right) / 2) as i16,
                (drawn.top + ahead_px) as i16,
            ),
            ahead_px: ahead_px as i16,
            heading,
        }
    }

    pub fn px_per_m(&self) -> f32 {
        f32::from(self.ahead_px) / f32::from(self.reach.ahead_m)
    }

    /// The scale bar: the longest round distance whose painted length in
    /// pixels and label `fits`, that length and its label; none when even
    /// the shortest does not.
    pub fn bar(&self, fits: impl Fn(usize, &[u8]) -> bool) -> Option<(usize, &'static [u8])> {
        let s = self.px_per_m();
        BARS.into_iter()
            .map(|(m, label)| (roundf(m * s) as usize, label))
            .find(|&(px, label)| fits(px, label))
    }

    pub fn projection(&self, here: Point) -> Projection {
        let (sin, cos) = rotation(self.heading);
        Projection {
            here,
            sin,
            cos,
            scale: self.px_per_m(),
            rider: (f32::from(self.rider.0), f32::from(self.rider.1)),
        }
    }
}

impl Projection {
    pub fn at(&self, p: Point) -> Point {
        let (east, north) = (p.0 - self.here.0, p.1 - self.here.1);
        let (right, ahead) = (
            east * self.cos - north * self.sin,
            east * self.sin + north * self.cos,
        );
        (
            self.rider.0 + right * self.scale,
            self.rider.1 - ahead * self.scale,
        )
    }

    pub fn back(&self, p: Point) -> Point {
        let right = (p.0 - self.rider.0) / self.scale;
        let ahead = (self.rider.1 - p.1) / self.scale;
        (
            self.here.0 + right * self.cos + ahead * self.sin,
            self.here.1 - right * self.sin + ahead * self.cos,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tornante_domain::ride::course::follow::MOVING_FROM_MM_S;
    use tornante_domain::ride::geo::TURN;
    use tornante_draw::chrome::Rect;
    use tornante_draw::scaled::BASE;

    const FREE: super::super::Ground =
        super::super::ground(&BASE, super::super::ground_rect(&BASE));
    /// Beside a radar's strip, as the map page's tree places the map.
    const BESIDE_RADAR: super::super::Ground = super::super::ground(
        &BASE,
        Rect {
            left: crate::screens::ride::RADAR_WIDTH,
            ..super::super::ground_rect(&BASE)
        },
    );

    const KMH: f32 = 1_000_000.0 / 3_600.0;

    fn settled(kmh: f32) -> Zoom {
        let mut zoom = Zoom::default();
        for _ in 0..60 {
            zoom.observe_riding_at((kmh * KMH) as u32);
        }
        zoom
    }

    #[test]
    fn a_projection_puts_the_heading_up_and_the_rider_where_posed() {
        let pose = Pose::new(Reach::new(335, Detail::Streets), &FREE, TURN / 4);
        assert_eq!(pose.rider, (120, 165));
        let at = pose.projection((100.0, 50.0));
        assert_eq!(at.at((100.0, 50.0)), (120.0, 165.0));
        let east_px = 100.0 * pose.px_per_m();
        let east = at.at((200.0, 50.0));
        assert!((east.0 - 120.0).abs() < 1e-3 && (east.1 - (165.0 - east_px)).abs() < 1e-3);
        let north = at.at((100.0, 150.0));
        assert!((north.0 - (120.0 - east_px)).abs() < 1e-3 && (north.1 - 165.0).abs() < 1e-3);
    }

    #[test]
    fn beside_a_radar_the_rider_is_in_the_middle_of_what_is_left() {
        assert_eq!(
            Pose::new(Reach::new(300, Detail::Streets), &BESIDE_RADAR, 0).rider,
            (134, 165)
        );
    }

    #[test]
    fn a_ride_starts_showing_300_m_ahead() {
        assert_eq!(Zoom::default().reach(), Reach::new(300, Detail::Streets));
    }

    #[test]
    fn at_a_steady_speed_the_map_shows_40_s_ahead_within_150_m_to_1_km() {
        for (kmh, ahead_m) in [(10.0, 150), (25.0, 278), (40.0, 444), (120.0, 1_000)] {
            assert_eq!(settled(kmh).reach().ahead_m, ahead_m, "{kmh} km/h");
        }
    }

    #[test]
    fn a_change_of_speed_eases_in_over_several_fixes_without_turning_back() {
        for (from, to) in [(10.0, 40.0), (40.0, 10.0)] {
            let mut zoom = settled(from);
            let goal = settled(to).reach().ahead_m;
            let mut seen = std::vec![zoom.reach().ahead_m];
            for _ in 0..30 {
                zoom.observe_riding_at((to * KMH) as u32);
                seen.push(zoom.reach().ahead_m);
            }
            let steps: std::vec::Vec<i32> = seen
                .windows(2)
                .map(|w| i32::from(w[1]) - i32::from(w[0]))
                .collect();
            assert!(
                steps
                    .iter()
                    .all(|&d| d * (i32::from(goal) - i32::from(seen[0])) >= 0),
                "{from} to {to} km/h turns back: {seen:?}"
            );
            let first = steps[0].unsigned_abs();
            let whole = (i32::from(goal) - i32::from(seen[0])).unsigned_abs();
            assert!(first * 4 < whole, "{from} to {to} km/h jumps: {seen:?}");
            let halfway = seen
                .iter()
                .position(|&m| 2 * m.abs_diff(goal) <= whole as u16)
                .unwrap();
            assert!(
                (3..=5).contains(&halfway),
                "half the way in {halfway} fixes: {seen:?}"
            );
            assert_eq!(*seen.last().unwrap(), goal, "{seen:?}");
        }
    }

    #[test]
    fn stopped_or_paused_the_scale_holds() {
        let riding = settled(40.0);
        for still in [0, 1_000] {
            let mut zoom = riding;
            for _ in 0..30 {
                zoom.observe_riding_at(still);
            }
            assert_eq!(zoom, riding, "{still} mm/s");
        }
    }

    #[test]
    fn from_5_kmh_the_scale_follows_the_speed_and_below_it_holds() {
        let riding = settled(40.0);
        let mut zoom = riding;
        for _ in 0..30 {
            zoom.observe_riding_at(MOVING_FROM_MM_S - 1);
        }
        assert_eq!(zoom, riding, "just under 5 km/h");
        assert_eq!(
            settled(5.0).reach(),
            Reach::new(150, Detail::Streets),
            "5 km/h"
        );
    }

    #[test]
    fn the_scale_bar_reads_a_round_distance_up_to_90_px() {
        let bar = |ahead_m| {
            Pose::new(Reach::new(ahead_m, Detail::Streets), &FREE, 0).bar(|px, _| px <= 90)
        };
        assert_eq!(bar(150), Some((47, &b"50 M"[..])));
        assert_eq!(bar(278), Some((50, &b"100 M"[..])));
        assert_eq!(bar(335), Some((42, &b"100 M"[..])));
        assert_eq!(bar(444), Some((79, &b"250 M"[..])));
        assert_eq!(bar(1_000), Some((70, &b"500 M"[..])));
        let closest = Pose::new(Reach::new(150, Detail::Streets), &FREE, 0);
        assert_eq!(closest.bar(|px, _| px <= 46), None, "50 M is 47 px here");
    }
}
