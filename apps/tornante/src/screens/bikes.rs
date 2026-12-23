//! The five bike profiles as the on-device selector lists them.

use core::fmt::Write;
use tornante_draw::text::Text;

pub const PROFILES: usize = 5;
pub const ROW_WIDTH: usize = 24;

#[derive(Clone, Default)]
pub struct Bikes {
    rows: [Text<ROW_WIDTH>; PROFILES],
    count: usize,
    active: u8,
}

impl Bikes {
    pub const EMPTY: Self = Self {
        rows: [const { Text::new() }; PROFILES],
        count: 0,
        active: 0,
    };

    pub fn clear(&mut self, active: u8) {
        self.rows = core::array::from_fn(|_| Text::new());
        self.count = 0;
        self.active = active;
    }

    /// Add profile `number` (from 1), its wheel in millimetres and how many
    /// sensors it saves. The active profile carries a star.
    pub fn push(&mut self, number: u8, wheel_mm: u16, sensors: usize) {
        if self.count >= PROFILES {
            return;
        }
        let row = &mut self.rows[self.count];
        let star = if number - 1 == self.active { '*' } else { ' ' };
        let _ = write!(row, "Bike {number} {star} {wheel_mm}mm {sensors}S");
        self.count += 1;
    }

    pub fn row(&self, index: usize) -> Option<&str> {
        (index < self.count).then(|| self.rows[index].as_str())
    }

    pub fn active(&self) -> u8 {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_active_bike_is_starred_and_rows_follow_the_profile_number() {
        let mut bikes = Bikes::default();
        bikes.clear(1);
        bikes.push(1, 2100, 2);
        bikes.push(2, 2136, 0);
        assert_eq!(bikes.row(0), Some("Bike 1   2100mm 2S"));
        assert_eq!(bikes.row(1), Some("Bike 2 * 2136mm 0S"));
        assert_eq!(bikes.row(2), None);
        assert_eq!(bikes.active(), 1);
    }
}
