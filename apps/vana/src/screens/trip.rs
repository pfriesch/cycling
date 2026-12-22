//! What the ride helpers show in fields: vertical speed, the climb rate off
//! the climb pages, the pacer's gap, the altimeter setting and the wind.
use vana_domain::ride::pacer::Gap;
use vana_domain::ride::sun::Sun;
use vana_domain::ride::wind::Met;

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
        wind: None,
    };
}
