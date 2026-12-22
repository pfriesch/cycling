//! `trip.dat`: what the ride helpers keep between rides, which is the
//! altimeter setting, the pacer with the last ride's ghost, which news the
//! rider wants, and whether the phone may ask for the wind.
use super::StoreError;
use super::course::{error, open, write};
use crate::ride::altimeter::Altimeter;
use crate::ride::another_version;
use crate::ride::pacer::{Partner, TRAIL_BYTES, Trail};
use device_api::bulk::{ReadWrite, SECTOR_SIZE};
use firmware_services::files;

const FILE: &str = "trip.dat";
const MAGIC: &[u8; 4] = b"TRIP";
const VERSION: u8 = 1;
const HEAD: usize = 13;
const BYTES: usize = HEAD + TRAIL_BYTES;
const WEATHER: u8 = 1 << 0;
const SUNSET: u8 = 1 << 1;
/// Set when off, so a file from before the wind has it on.
const NO_WIND: u8 = 1 << 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choices {
    pub altimeter: Altimeter,
    pub partner: Partner,
    pub weather: bool,
    pub sunset: bool,
    pub wind: bool,
}

impl Choices {
    pub const DEFAULT: Self = Self {
        altimeter: Altimeter::STANDARD,
        partner: Partner::Off,
        weather: true,
        sunset: true,
        wind: true,
    };
}

fn encode(choices: &Choices, ghost: &Trail) -> [u8; BYTES] {
    let mut bytes = [0; BYTES];
    bytes[..4].copy_from_slice(MAGIC);
    bytes[4] = VERSION;
    for (set, flag) in [
        (choices.weather, WEATHER),
        (choices.sunset, SUNSET),
        (!choices.wind, NO_WIND),
    ] {
        bytes[5] |= if set { flag } else { 0 };
    }
    let (kind, tenths) = match choices.partner {
        Partner::Off => (0, 0),
        Partner::Speed(tenths) => (1, tenths),
        Partner::LastRide => (2, 0),
    };
    bytes[6] = kind;
    bytes[7..9].copy_from_slice(&tenths.to_le_bytes());
    let sea_level = choices.altimeter.sea_level_centi_pa().unwrap_or(0);
    bytes[9..HEAD].copy_from_slice(&sea_level.to_le_bytes());
    bytes[HEAD..].copy_from_slice(&ghost.encode());
    bytes
}

fn decode(bytes: &[u8; BYTES]) -> Option<(Choices, Trail)> {
    let (head, trail) = bytes.split_first_chunk::<HEAD>()?;
    if head[..4] != MAGIC[..] || head[4] != VERSION || head[5] & !(WEATHER | SUNSET | NO_WIND) != 0
    {
        return None;
    }
    let partner = match (head[6], u16::from_le_bytes([head[7], head[8]])) {
        (0, 0) => Partner::Off,
        (1, tenths) => Partner::Speed(tenths),
        (2, 0) => Partner::LastRide,
        _ => return None,
    };
    let altimeter = match u32::from_le_bytes([head[9], head[10], head[11], head[12]]) {
        0 => Altimeter::STANDARD,
        centi_pa => Altimeter::at_sea_level(centi_pa)?,
    };
    let choices = Choices {
        altimeter,
        partner: partner.valid().then_some(partner)?,
        weather: head[5] & WEATHER != 0,
        sunset: head[5] & SUNSET != 0,
        wind: head[5] & NO_WIND == 0,
    };
    Some((choices, Trail::decode(trail.try_into().ok()?)?))
}

fn name() -> files::Name {
    files::Name::new(FILE).expect("a valid file name")
}

/// The stored choices and ghost; none when the store has no file.
#[inline(never)]
pub fn load(media: &mut impl ReadWrite) -> Result<Option<(Choices, Trail)>, StoreError> {
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let Some(entry) = dir.find(&mut store, &name(), &mut sector).map_err(error)? else {
        return Ok(None);
    };
    let mut bytes = [0; BYTES];
    let n = dir
        .read(&mut store, &entry, 0, &mut bytes, &mut sector)
        .map_err(error)?;
    if another_version(&bytes[..n], MAGIC, VERSION) {
        return Err(StoreError::Foreign);
    }
    if n != BYTES || entry.length != BYTES as u32 {
        return Err(StoreError::Damaged);
    }
    decode(&bytes).map(Some).ok_or(StoreError::Damaged)
}

/// Store them, replacing the file there in one atomic commit.
#[inline(never)]
pub fn save(
    media: &mut impl ReadWrite,
    choices: &Choices,
    ghost: &Trail,
) -> Result<(), StoreError> {
    let bytes = encode(choices, ghost);
    write(media, &name(), |put| put(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_round_trips_and_damage_is_refused() {
        let choices = Choices {
            altimeter: Altimeter::at_sea_level(10_182_000).unwrap(),
            partner: Partner::Speed(285),
            weather: false,
            sunset: true,
            wind: false,
        };
        let bytes = encode(&choices, &Trail::EMPTY);
        assert_eq!(decode(&bytes), Some((choices, Trail::EMPTY)));
        let shipped = encode(&Choices::DEFAULT, &Trail::EMPTY);
        assert_eq!(decode(&shipped), Some((Choices::DEFAULT, Trail::EMPTY)));
        for (at, value) in [
            (0, 0),
            (4, 2),
            (5, 8),
            (6, 3),
            (6, 2),
            (7, 0),
            (12, 255),
            (13, 255),
        ] {
            let mut damaged = bytes;
            damaged[at] = value;
            if at == 7 {
                damaged[8] = 0;
            }
            assert_eq!(decode(&damaged), None, "{at} {value}");
        }
    }
}
