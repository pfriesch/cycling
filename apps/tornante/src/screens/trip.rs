//! What the ride helpers show in fields: vertical speed, the climb rate off
//! the climb pages, the pacer's gap, the altimeter setting and the wind. How
//! the rider pedals rides along: it is lent to the view for the same reason.
use tornante_domain::ride::pacer::Gap;
use tornante_domain::ride::sun::Sun;
use tornante_domain::ride::wind::Met;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trip {
    /// Metres an hour, up positive.
    pub vertical_m_h: Option<i32>,
    /// Metres climbed in an hour at the last minute's rate.
    pub climb_rate_m_h: Option<u16>,
    pub gap: Option<Gap>,
    /// What the altimeter setting has changed by since the ride began.
    pub altitude_shift_dm: i32,
    /// Today's sunrise, sunset and last light at the last position.
    pub sun: Sun,
    /// The right leg's share of the power.
    pub right_percent: Option<u8>,
    pub effectiveness_percent: Option<u8>,
    pub smoothness_percent: Option<u8>,
    /// The forecast wind here and now; none without a forecast for it.
    pub wind: Option<Met>,
}

impl Trip {
    pub const NONE: Self = Self {
        vertical_m_h: None,
        climb_rate_m_h: None,
        gap: None,
        altitude_shift_dm: 0,
        sun: Sun::NONE,
        right_percent: None,
        effectiveness_percent: None,
        smoothness_percent: None,
        wind: None,
    };
}
