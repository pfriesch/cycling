//! The map: the ground the track and the course draw on. It grows into every
//! row its screen leaves, and its own painter fills the ground row by row; the
//! tile writes only what the map says in words.
use crate::compose::data::Data;
use crate::compose::solve::Placed;
use crate::compose::tile::{Arg, Form, Forms, Tile, forms};
use crate::compose::tiles::scale;
use crate::screens::ride::map::Words;
use firmware_shell::rendering::font::FaceRole;
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::Align;
use tornante_draw::scaled::Scaled;
use tornante_draw::theme::LAYOUT;

pub struct Map;

/// What the page writes over its map (`tiles::scale`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum OnMap {
    Nothing,
    Scale,
    Climb,
}

impl Arg for OnMap {
    fn decode(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Nothing),
            1 => Some(Self::Scale),
            2 => Some(Self::Climb),
            _ => None,
        }
    }

    fn encode(self) -> u8 {
        self as u8
    }

    fn label(self) -> &'static str {
        match self {
            Self::Nothing => "",
            Self::Scale => "SCALE",
            Self::Climb => "CLIMB",
        }
    }
}

const NO_TRACK: &[u8] = b"NO TRACK";
const NO_GPS: &[u8] = b"NO GPS YET";
const STARTS: &[u8] = b"MAP STARTS WITH GPS";
const DRAWS: &[u8] = b"DRAWS AS YOU RIDE";
/// The note under NO GPS YET, below its baseline.
const NOTE_UNITS: usize = 24;
/// DRAWS AS YOU RIDE, above the rider.
const ABOVE_RIDER_UNITS: usize = 36;
/// The fewest rows a map is worth riding by: the road ahead for a few
/// hundred metres, as beside a climb's profile.
const ROWS_UNITS: usize = 112;

impl Tile for Map {
    type Arg = OnMap;
    const NAME: &'static str = "map";

    fn forms(over: OnMap, at: &Scaled) -> Forms {
        let (body, caption) = (at.face(FaceRole::Body), at.face(FaceRole::Caption));
        let width = [NO_TRACK, NO_GPS]
            .map(|text| body.fit_width(text))
            .into_iter()
            .chain([STARTS, DRAWS].map(|text| caption.fit_width(text)))
            .chain([scale::room(over, at)[0]])
            .max()
            .unwrap_or_default();
        forms(&[Form {
            width: width as u16,
            height: at.unit(ROWS_UNITS) as u16,
            shapes: 1,
            runs: 3,
        }])
    }

    fn prepare(over: OnMap, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let rect = placed.rect.rect();
        let (width, cx) = (rect.width(), (rect.left + rect.right) / 2);
        let middle = (rect.top + rect.bottom) / 2;
        let theme = data.theme();
        let note = at.face(LAYOUT.face.tag);
        let say = |out: &mut Canvas, text: &[u8]| {
            let face = at.face(FaceRole::Body);
            let ink = theme.text;
            out.fit(&[face], text, width, cx, middle, Align::Center, ink);
        };
        match data.map().and_then(|map| map.words()) {
            None => say(out, NO_TRACK),
            Some(Words::NoGps) => {
                say(out, NO_GPS);
                let below = middle + at.unit(NOTE_UNITS);
                out.fit(&[note], STARTS, width, cx, below, Align::Center, theme.sub);
            }
            Some(Words::DrawsAsYouRide { rider }) => {
                let above = rider.saturating_sub(at.unit(ABOVE_RIDER_UNITS));
                out.fit(&[note], DRAWS, width, cx, above, Align::Center, theme.sub);
            }
            Some(Words::None) => {}
        }
        scale::draw(over, rect, at, data, out);
    }

    fn heavy() -> bool {
        true
    }
}
