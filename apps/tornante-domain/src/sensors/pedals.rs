//! How the rider pedals, as an ANT+ power meter tells it: the share of each
//! leg, torque effectiveness and pedal smoothness.
//!
//! Layouts from the ANT+ Bicycle Power profile, sections 8 and 12: the share
//! is byte 2 of the power-only page 0x10; page 0x13 carries the other two in
//! half percents, the left leg first.

const PAGE: u8 = 0x13;
const INVALID: u8 = 0xff;
/// In the right leg's smoothness: byte 4 holds both legs' together.
const COMBINED: u8 = 0xfe;
const WHOLE: u8 = 200;
const RIGHT: u8 = 0x80;

/// One pedal's share of the power. It keeps the meter's own code, which is
/// also FIT's `left_right_balance`: the percent, and whether it is known to be
/// the right pedal's.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(target_os = "none"), derive(Hash))]
pub struct Balance(u8);

impl Balance {
    pub const fn from_code(code: u8) -> Option<Self> {
        if code & !RIGHT <= 100 {
            Some(Self(code))
        } else {
            None
        }
    }

    pub const fn code(self) -> u8 {
        self.0
    }

    /// The right leg's percent; none from a meter that cannot tell the sides.
    pub const fn right_percent(self) -> Option<u8> {
        if self.0 & RIGHT != 0 {
            Some(self.0 & !RIGHT)
        } else {
            None
        }
    }
}

/// A reading of each leg in half percents, up to 200.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(not(target_os = "none"), derive(Hash))]
pub struct Legs {
    left: Option<u8>,
    right: Option<u8>,
}

impl Legs {
    pub const fn new(left: Option<u8>, right: Option<u8>) -> Option<Self> {
        let legs = Self {
            left: valid(left),
            right: valid(right),
        };
        if legs.left.is_none() && legs.right.is_none() {
            None
        } else {
            Some(legs)
        }
    }

    pub const fn left(self) -> Option<u8> {
        self.left
    }

    pub const fn right(self) -> Option<u8> {
        self.right
    }

    /// The mean of the legs that have a reading, in half percents.
    fn mean(self) -> Option<u8> {
        match (self.left, self.right) {
            (Some(left), Some(right)) => Some(left.midpoint(right)),
            (left, right) => left.or(right),
        }
    }
}

const fn valid(half_percent: Option<u8>) -> Option<u8> {
    match half_percent {
        Some(value) if value <= WHOLE => Some(value),
        _ => None,
    }
}

/// Average over highest power within a revolution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(target_os = "none"), derive(Hash))]
pub enum Smoothness {
    Legs(Legs),
    /// Both legs measured as one, as at a spider, in half percents.
    Combined(u8),
}

/// Page 0x13.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Technique {
    pub effectiveness: Option<Legs>,
    pub smoothness: Option<Smoothness>,
}

impl Technique {
    pub fn decode(data: [u8; 8]) -> Option<Self> {
        (data[0] == PAGE).then(|| Self {
            effectiveness: Legs::new(Some(data[2]), Some(data[3])),
            smoothness: if data[5] == COMBINED {
                valid(Some(data[4])).map(Smoothness::Combined)
            } else {
                Legs::new(Some(data[4]), Some(data[5])).map(Smoothness::Legs)
            },
        })
    }

    /// The page a simulated or test power meter sends.
    pub fn page(self, event_count: u8) -> [u8; 8] {
        let code = |value: Option<u8>| value.unwrap_or(INVALID);
        let effectiveness = self.effectiveness.unwrap_or_default();
        let (left, right) = match self.smoothness {
            Some(Smoothness::Combined(both)) => (both, COMBINED),
            Some(Smoothness::Legs(legs)) => (code(legs.left), code(legs.right)),
            None => (INVALID, INVALID),
        };
        [
            PAGE,
            event_count,
            code(effectiveness.left),
            code(effectiveness.right),
            left,
            right,
            INVALID,
            INVALID,
        ]
    }

    /// Both legs' torque effectiveness in whole percent.
    pub fn effectiveness_percent(self) -> Option<u8> {
        self.effectiveness?.mean().map(whole)
    }

    /// Both legs' smoothness in whole percent.
    pub fn smoothness_percent(self) -> Option<u8> {
        match self.smoothness? {
            Smoothness::Combined(both) => Some(both),
            Smoothness::Legs(legs) => legs.mean(),
        }
        .map(whole)
    }

    /// The part a sample recorded in `second` keeps. A sample has room for
    /// one, so a meter that measures both has them kept in turn.
    pub fn stroke(self, second: u64) -> Option<Stroke> {
        let effectiveness = self.effectiveness.map(Stroke::Effectiveness);
        let smoothness = self.smoothness.map(Stroke::Smoothness);
        if second.is_multiple_of(2) {
            smoothness.or(effectiveness)
        } else {
            effectiveness.or(smoothness)
        }
    }
}

const fn whole(half_percent: u8) -> u8 {
    half_percent.div_ceil(2)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(not(target_os = "none"), derive(Hash))]
pub enum Stroke {
    Effectiveness(Legs),
    Smoothness(Smoothness),
}

/// What one recorded sample keeps of the pedalling.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(not(target_os = "none"), derive(Hash))]
pub struct Pedals {
    pub balance: Option<Balance>,
    pub stroke: Option<Stroke>,
}

impl Pedals {
    pub const NONE: Self = Self {
        balance: None,
        stroke: None,
    };

    pub fn effectiveness(self) -> Legs {
        match self.stroke {
            Some(Stroke::Effectiveness(legs)) => legs,
            _ => Legs::default(),
        }
    }

    pub fn smoothness(self) -> Legs {
        match self.stroke {
            Some(Stroke::Smoothness(Smoothness::Legs(legs))) => legs,
            _ => Legs::default(),
        }
    }

    pub fn combined_smoothness(self) -> Option<u8> {
        match self.stroke {
            Some(Stroke::Smoothness(Smoothness::Combined(both))) => Some(both),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Mean {
    sum: u32,
    count: u32,
}

impl Mean {
    fn add(&mut self, value: Option<u8>) {
        if let Some(value) = value {
            self.sum = self.sum.saturating_add(u32::from(value));
            self.count = self.count.saturating_add(1);
        }
    }

    fn value(self) -> Option<u8> {
        (self.count != 0).then(|| ((self.sum + self.count / 2) / self.count) as u8)
    }
}

/// A lap's or a ride's pedalling. Only samples with power count: a coasting
/// rider has no share or stroke, whatever the meter sends.
#[derive(Clone, Copy, Debug, Default)]
pub struct Averages {
    watts: u64,
    /// Watts times the right leg's percent.
    right: u64,
    effectiveness: [Mean; 2],
    smoothness: [Mean; 2],
    combined: Mean,
}

impl Averages {
    pub fn add(&mut self, power_watts: Option<u16>, pedals: Pedals) {
        let Some(watts) = power_watts.filter(|&watts| watts != 0 && watts != u16::MAX) else {
            return;
        };
        if let Some(right) = pedals.balance.and_then(Balance::right_percent) {
            self.watts = self.watts.saturating_add(u64::from(watts));
            self.right = self
                .right
                .saturating_add(u64::from(watts) * u64::from(right));
        }
        for (means, legs) in [
            (&mut self.effectiveness, pedals.effectiveness()),
            (&mut self.smoothness, pedals.smoothness()),
        ] {
            means[0].add(legs.left);
            means[1].add(legs.right);
        }
        self.combined.add(pedals.combined_smoothness());
    }

    /// The right leg's share of the work, in hundredths of a percent.
    pub fn right_hundredths(&self) -> Option<u16> {
        (self.watts != 0)
            .then(|| ((self.right.saturating_mul(100) + self.watts / 2) / self.watts) as u16)
    }

    /// Left and right, in half percents.
    pub fn effectiveness(&self) -> [Option<u8>; 2] {
        self.effectiveness.map(Mean::value)
    }

    /// Left and right, in half percents.
    pub fn smoothness(&self) -> [Option<u8>; 2] {
        self.smoothness.map(Mean::value)
    }

    pub fn combined_smoothness(&self) -> Option<u8> {
        self.combined.value()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legs(left: u8, right: u8) -> Option<Legs> {
        Legs::new(Some(left), Some(right))
    }

    #[test]
    fn a_spider_meter_sends_one_smoothness_for_both_legs() {
        let page = [0x13, 9, 0xff, 0xff, 45, 0xfe, 0xff, 0xff];
        let technique = Technique::decode(page).unwrap();
        assert_eq!(technique.effectiveness, None);
        assert_eq!(technique.smoothness, Some(Smoothness::Combined(45)));
        assert_eq!(technique.smoothness_percent(), Some(23));
        assert_eq!(technique.page(9), page);
        for second in 0..2 {
            let stroke = technique.stroke(second);
            assert_eq!(
                stroke,
                Some(Stroke::Smoothness(Smoothness::Combined(45))),
                "kept every second"
            );
        }
    }

    #[test]
    fn pedals_send_each_leg_and_a_sample_keeps_the_parts_in_turn() {
        let page = [0x13, 1, 170, 0xff, 40, 50, 0xff, 0xff];
        let technique = Technique::decode(page).unwrap();
        assert_eq!(technique.effectiveness_percent(), Some(85));
        assert_eq!(technique.smoothness_percent(), Some(23));
        assert_eq!(technique.page(1), page);
        assert!(matches!(technique.stroke(0), Some(Stroke::Smoothness(_))));
        assert!(matches!(
            technique.stroke(1),
            Some(Stroke::Effectiveness(_))
        ));
    }

    #[test]
    fn values_out_of_range_and_other_pages_are_no_reading() {
        let nothing = Technique::decode([0x13, 0, 201, 0xff, 0xff, 0xff, 0, 0]).unwrap();
        assert_eq!(nothing, Technique::default());
        let combined = Technique::decode([0x13, 0, 0xff, 0xff, 0xff, 0xfe, 0, 0]).unwrap();
        assert_eq!(combined.smoothness, None);
        assert_eq!(Technique::decode([0x10, 0, 1, 1, 1, 1, 0, 0]), None);
    }

    #[test]
    fn a_balance_names_a_leg_only_when_the_meter_does() {
        let right = |code| Balance::from_code(code).map(Balance::right_percent);
        assert_eq!(right(0x80 | 52), Some(Some(52)));
        assert_eq!(right(52), Some(None));
        assert_eq!(right(0xff), None);
        assert_eq!(right(101), None);
        assert_eq!(right(0x80 | 101), None);
    }

    #[test]
    fn averages_weigh_the_share_by_power_and_leave_coasting_out() {
        let ridden = |right: u8, stroke| Pedals {
            balance: Balance::from_code(0x80 | right),
            stroke,
        };
        let mut averages = Averages::default();
        assert_eq!(averages.right_hundredths(), None);
        averages.add(
            Some(300),
            ridden(50, legs(160, 170).map(Stroke::Effectiveness)),
        );
        averages.add(
            Some(100),
            ridden(
                54,
                legs(40, 44).map(|legs| Stroke::Smoothness(Smoothness::Legs(legs))),
            ),
        );
        let coasting = ridden(100, Some(Stroke::Smoothness(Smoothness::Combined(0))));
        averages.add(Some(0), coasting);
        averages.add(None, coasting);
        assert_eq!(averages.right_hundredths(), Some(5_100));
        assert_eq!(averages.effectiveness(), [Some(160), Some(170)]);
        assert_eq!(averages.smoothness(), [Some(40), Some(44)]);
        assert_eq!(averages.combined_smoothness(), None);
    }
}
