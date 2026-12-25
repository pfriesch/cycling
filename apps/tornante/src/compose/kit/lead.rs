//! The one number a ride page leads with: a band across the page with the
//! title over the page's largest digits, and a second number that explains
//! it at the bottom right. The first band of a page takes the fill of the
//! reading's zone or steepness; a page has one filled band, so a band under
//! it (`Lead::Row`) names its zone in a tag.
use super::field::{Digits, Field, blend, tag};
use super::{pill, px};
use crate::compose::data::{Data, Effort, Metric, Reads};
use crate::compose::solve::Placed;
use crate::compose::tile::{Arg, Form, Forms, Tile, forms};
use core::fmt::Write;
use firmware_shell::rendering::font::{Face, FaceRole};
use tornante_draw::canvas::{Canvas, Shape};
use tornante_draw::chrome::Align;
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::{LAYOUT, Tone};

pub struct LeadTile;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lead {
    /// A field's reading, filled by its zone.
    Of(Field),
    /// A field's reading under the page's filled band.
    Row(Field),
    /// Power, or speed for a rider without a power meter.
    Ride,
    /// The grade in its steepness, with the climb's number and the grade of
    /// the next 500 m.
    Climb,
    /// The lap's average power, against the lap before.
    Lap,
}

const ROW: u8 = 1 << 7;
const RIDE: u8 = 0x60;
const CLIMB: u8 = 0x61;
const LAP: u8 = 0x62;

impl Arg for Lead {
    fn decode(raw: u8) -> Option<Self> {
        let field = |raw: u8| Field::decode(raw).filter(|&field| leads(field));
        match raw {
            RIDE => Some(Self::Ride),
            CLIMB => Some(Self::Climb),
            LAP => Some(Self::Lap),
            ROW.. => field(raw & !ROW).map(Self::Row),
            _ => field(raw).map(Self::Of),
        }
    }

    fn encode(self) -> u8 {
        self.id()
    }

    fn label(self) -> &'static str {
        match self {
            Self::Of(field) | Self::Row(field) => field.spec().title,
            Self::Ride => "PWR OR SPD",
            Self::Climb => "CLIMB GRADE",
            Self::Lap => "LAP AVG W",
        }
    }
}

/// The ride's own fields, less the variants another tile stands for.
pub const fn leads(field: Field) -> bool {
    !matches!(
        field,
        Field::HeartTag | Field::PwrTag | Field::SpdUnderPower | Field::LapTime | Field::LapDist
    ) && matches!(field as u8, 0..32 | 104..128)
}

/// The average beside a reading that has one.
const fn average(metric: Metric) -> Option<Metric> {
    match metric {
        Metric::Power => Some(Metric::AvgPower),
        Metric::Heart => Some(Metric::AvgHeart),
        Metric::Speed => Some(Metric::AvgSpeed),
        _ => None,
    }
}

impl Lead {
    /// The setting byte a tree stores.
    pub const fn id(self) -> u8 {
        match self {
            Self::Of(field) => field as u8,
            Self::Row(field) => field as u8 | ROW,
            Self::Ride => RIDE,
            Self::Climb => CLIMB,
            Self::Lap => LAP,
        }
    }

    /// What the band reads for this rider.
    fn shown(self, data: &dyn Data) -> Self {
        match self {
            Self::Ride if data.powered() => Self::Of(Field::Pwr),
            Self::Ride => Self::Of(Field::Spd),
            lead => lead,
        }
    }

    const fn field(self) -> Field {
        match self {
            Self::Of(field) | Self::Row(field) => field,
            Self::Ride | Self::Lap => Field::Pwr,
            Self::Climb => Field::Grade,
        }
    }

    /// What the band reads as its tree stores it.
    pub const fn reads(self) -> Metric {
        match self {
            Self::Lap => Metric::LapPower,
            lead => lead.field().spec().metric,
        }
    }

    /// The longest title the band writes for a field.
    fn title_room(self, face: &Face) -> usize {
        self.field().spec().title_fit(face)
    }

    /// The longest caption over the second number.
    const fn beside_room(self) -> &'static [u8] {
        match self {
            Self::Climb => b"NEXT 500 M",
            Self::Lap => b"VS LAP 888",
            _ => b"AVG",
        }
    }

    const fn side(self) -> Option<Metric> {
        match self {
            Self::Climb => Some(Metric::NextGrade),
            Self::Lap => Some(Metric::LapDelta),
            lead => average(lead.reads()),
        }
    }
}

const FACES: [FaceRole; 3] = [
    LAYOUT.face.hero,
    LAYOUT.face.hero_narrow,
    LAYOUT.face.digits,
];

/// The widest second number, which leaves its room even while it is `--`.
const SIDE: &[u8] = b"88.8%";
/// The look with the second number; the other leaves it out.
const WITH_SIDE: u8 = 0;

fn height(face: FaceRole, at: &Scaled) -> usize {
    let space = &LAYOUT.space;
    at.face(LAYOUT.face.tag).fit_height()
        + at.face(face).fit_height()
        + 2 * px(at, space.pad)
        + px(at, space.gap)
}

fn number_width(face: FaceRole, slot: &str, at: &Scaled) -> usize {
    let number = slot.trim_end_matches('%');
    let percent = if number.len() < slot.len() {
        at.face(LAYOUT.face.digits_small).fit_width(b"%")
    } else {
        0
    };
    at.face(face).fit_width(number.as_bytes()) + percent
}

impl Tile for LeadTile {
    type Arg = Lead;
    const NAME: &'static str = "lead";

    fn reads(lead: Lead) -> Option<Reads> {
        Some(Reads::Metric(lead.reads()))
    }

    fn forms(lead: Lead, at: &Scaled) -> Forms {
        let digits = LAYOUT.face.digits;
        let slot = lead.field().spec().slot;
        let tag_face = at.face(LAYOUT.face.tag);
        let gutters = 2 * px(at, LAYOUT.space.gutter);
        let gap = px(at, LAYOUT.space.gap);
        let titles = match lead {
            Lead::Climb => tag_face.fit_width(b"GRADE") + gap + tag_face.fit_width(b"CLIMB 88"),
            Lead::Lap => tag_face.fit_width(b"LAP 888 AVG W") + gap + tag_face.fit_width(b"Z7"),
            _ => lead.title_room(tag_face) + gap + pill::width(at),
        };
        let beside = at
            .face(LAYOUT.face.digits_small)
            .fit_width(SIDE)
            .max(tag_face.fit_width(lead.beside_room()));
        let form = |face, side: usize, runs| Form {
            width: (gutters + titles.max(number_width(face, slot, at) + side)) as u16,
            height: height(digits, at) as u16,
            shapes: 1,
            runs: runs + u8::from(slot.ends_with('%')),
        };
        let alone = form(digits, 0, 3);
        if lead.side().is_none() {
            return forms(&[alone]);
        }
        // The second number stands aside where the band is as narrow as a row.
        forms(&[form(LAYOUT.face.hero_narrow, gap + beside, 5), alone])
    }

    fn prepare(lead: Lead, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let lead = lead.shown(data);
        let spec = lead.field().spec();
        let theme = data.theme();
        let space = &LAYOUT.space;
        let rect = placed.rect.rect();
        let (left, right) = (
            rect.left + px(at, space.gutter),
            rect.right - px(at, space.gutter),
        );
        let tag_face = at.face(LAYOUT.face.tag);
        let small = at.face(LAYOUT.face.digits_small);
        let title_base = rect.top + px(at, space.pad) + tag_face.fit_height();
        let base = rect.bottom - px(at, space.pad);

        let zones = spec.zoned().map_or(0, Effort::zones);
        let zone = match lead {
            Lead::Lap => data.lap_zone(),
            _ => spec.zoned().and_then(|effort| data.zone(effort)),
        };
        let blended = match lead {
            Lead::Lap => {
                (data.lap_place().filter(|_| data.blends())).map(|place| place.blend(zones, theme))
            }
            _ => spec.effort().and_then(|effort| blend(effort, data)),
        };
        let filled = blended.or_else(|| match lead {
            Lead::Row(_) => None,
            Lead::Climb => data.metric(Metric::Grade).map(|tenths| theme.steep(tenths)),
            _ => zone.and_then(|zone| theme.fill(zones, zone)),
        });
        let ink = match filled {
            Some((fill, ink)) => {
                out.shape(Shape::Panel {
                    rect,
                    radius: 0,
                    color: fill,
                });
                ink
            }
            None => theme.tone(spec.tone),
        };

        let mut title = Text::<20>::new();
        let mut corner = Text::<12>::new();
        let mut beside = Text::<12>::new();
        let _ = match lead {
            Lead::Climb => {
                if let Some(number) = data.climb_number() {
                    let _ = write!(corner, "CLIMB {number}");
                }
                let _ = beside.push_str("NEXT 500 M");
                title.push_str("GRADE")
            }
            Lead::Lap => match data.laps() {
                Some(laps) => {
                    if let Some(last) = laps.done().first() {
                        let _ = write!(beside, "VS LAP {}", last.number);
                    }
                    write!(title, "LAP {} AVG W", laps.now.number)
                }
                None => title.push_str("LAP AVG W"),
            },
            _ => {
                let _ = beside.push_str("AVG");
                title.push_str(spec.title_for(data.metric(spec.metric), data.units()))
            }
        };
        let mut title_right = right;
        match (lead, zone) {
            (Lead::Row(_), Some(zone)) if filled.is_none() => {
                title_right = pill::draw(zones, zone, (right, title_base), at, theme, out);
            }
            (Lead::Climb, _) | (_, None) => {}
            (_, Some(zone)) => {
                let _ = corner.push_str(tag(zone).as_str());
            }
        }
        if !corner.as_str().is_empty() {
            let run = out.fit(
                &[tag_face],
                corner.as_bytes(),
                right - left,
                right,
                title_base,
                Align::Right,
                ink,
            );
            title_right = run.left;
        }
        out.fit(
            &[tag_face],
            title.as_bytes(),
            title_right.saturating_sub(left + px(at, space.gap)),
            left,
            title_base,
            Align::Left,
            ink,
        );

        let mut number_right = right;
        let side = lead.side().filter(|_| placed.form == WITH_SIDE);
        if let Some(metric) =
            side.filter(|&metric| metric != Metric::LapDelta || data.metric(metric).is_some())
        {
            let mut text = Text::<12>::new();
            let digits = match metric {
                Metric::NextGrade => Digits::Grade,
                _ => Digits::Metric,
            };
            digits.write(metric, data.metric(metric), data.units(), &mut text);
            let color = if filled.is_some() || matches!(lead, Lead::Climb) {
                ink
            } else {
                theme.tone(Tone::Sub)
            };
            let value = out.fit(
                &[small],
                text.as_bytes(),
                right - left,
                right,
                base,
                Align::Right,
                color,
            );
            let caption = out.fit(
                &[tag_face],
                beside.as_bytes(),
                right - left,
                right,
                base.saturating_sub(usize::from(small.cap) + px(at, space.gap)),
                Align::Right,
                color,
            );
            number_right = value.left.min(caption.left) - px(at, space.gap);
        }

        let mut text = Text::<12>::new();
        match lead {
            Lead::Lap => Metric::LapPower.write(data.metric(Metric::LapPower), &mut text),
            _ => spec.write(data.metric(spec.metric), data.units(), &mut text),
        }
        let number = text.as_str().trim_end_matches('%');
        let percent = number.len() < text.as_str().len();
        let sign = if percent { small.fit_width(b"%") } else { 0 };
        let room = number_right.saturating_sub(left);
        // The slot picks the face, so the number keeps its size as it runs.
        let first = FACES
            .iter()
            .position(|&face| {
                number_width(face, spec.slot, at) <= room && height(face, at) <= rect.height()
            })
            .unwrap_or(FACES.len() - 1);
        let faces: heapless::Vec<_, 5> = FACES[first..]
            .iter()
            .map(|&face| at.face(face))
            .chain([small, at.face(LAYOUT.face.line)])
            .collect();
        let run = out.fit(
            &faces,
            number.as_bytes(),
            room.saturating_sub(sign),
            left,
            base,
            Align::Left,
            ink,
        );
        if percent {
            let after = run.left + run.line.face().ink_width(run.line.text());
            out.fit(
                &[small],
                b"%",
                number_right.saturating_sub(after),
                after,
                base,
                Align::Left,
                ink,
            );
        }
    }
}
