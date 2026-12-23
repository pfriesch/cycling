//! One of Ride done's numbers: the number with its unit after it, and what
//! it is under them, in sentence case. The distance leads and needs no
//! caption.
use super::specs;
use crate::compose::data::Data;
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile, forms};
use crate::screens::done::Stat;
use firmware_shell::rendering::font::FaceRole;
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::Align;
use tornante_draw::scaled::Scaled;
use tornante_draw::text::Text;
use tornante_draw::theme::LAYOUT;

pub struct StatTile;

type Looks = [(FaceRole, FaceRole); 2];

const HERO: Looks = [
    (LAYOUT.face.hero, LAYOUT.face.heading),
    (LAYOUT.face.hero_narrow, LAYOUT.face.label),
];
const PAIR: Looks = [
    (LAYOUT.face.digits_small, LAYOUT.face.note),
    (LAYOUT.face.heading, LAYOUT.face.note),
];

#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
    pub stat: Stat,
    /// The number's face and its unit's, biggest first; the last is the
    /// fallback a narrow screen gets.
    pub looks: Looks,
}

impl Spec {
    pub const fn label(&self) -> &'static str {
        self.name
    }
}

specs! {
    /// A number of Ride done. Ids: done 64–127.
    pub enum Slot: Spec {
        Distance = 64 => Spec { name: "DISTANCE", stat: Stat::Distance, looks: HERO },
        Moving = 65 => Spec { name: "MOVING", stat: Stat::Moving, looks: PAIR },
        Climbed = 66 => Spec { name: "CLIMBED", stat: Stat::Climbed, looks: PAIR },
        Np = 67 => Spec { name: "NP", stat: Stat::Np, looks: PAIR },
        Heart = 68 => Spec { name: "HEART", stat: Stat::Heart, looks: PAIR },
    }
}

/// The rows of the caption under a number, its gap included.
fn caption_rows(stat: Stat, at: &Scaled) -> usize {
    if stat.caption().is_empty() {
        return 0;
    }
    super::px(at, LAYOUT.space.tight) + at.face(LAYOUT.face.note).fit_height()
}

impl Tile for StatTile {
    type Arg = Slot;
    const NAME: &'static str = "stat";

    fn forms(slot: Slot, at: &Scaled) -> Forms {
        let spec = slot.spec();
        let tight = super::px(at, LAYOUT.space.tight);
        let (number, said) = spec.stat.widest();
        let looks = spec.looks.map(|(digits, unit)| {
            let (digits, unit) = (at.face(digits), at.face(unit));
            let words = digits.fit_width(number.as_bytes()) + tight;
            Form {
                width: (words + unit.fit_width(said.as_bytes())) as u16,
                height: (digits.fit_height() + caption_rows(spec.stat, at)) as u16,
                shapes: 0,
                runs: 2 + u8::from(!spec.stat.caption().is_empty()),
            }
        });
        forms(&looks)
    }

    fn prepare(slot: Slot, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        if data.done().is_none() {
            return;
        }
        let stat = slot.spec().stat;
        let theme = data.theme();
        let (digits, unit_face) = slot.spec().looks[usize::from(placed.form)];
        let (digits, unit_face, note) = (
            at.face(digits),
            at.face(unit_face),
            at.face(LAYOUT.face.note),
        );
        let rect = placed.rect.rect();
        // A ride past 99.9 km steps down a face rather than cut.
        let (narrower, _) = slot.spec().looks[slot.spec().looks.len() - 1];
        let narrower = at.face(narrower);
        let mut number = Text::<8>::new();
        let unit = stat.write_units(data.metric(stat.metric()), data.units(), &mut number);
        let base = rect.top + digits.fit_height();
        let color = theme.tone(stat.tone());
        let room = rect.width().saturating_sub(
            super::px(at, LAYOUT.space.tight) + unit_face.fit_width(unit.as_bytes()),
        );
        let run = out.fit(
            &[
                digits,
                narrower,
                at.face(LAYOUT.face.digits_small),
                at.face(LAYOUT.face.summary),
            ],
            number.as_bytes(),
            room,
            rect.left,
            base,
            Align::Left,
            color,
        );
        let after = run.columns().end + super::px(at, LAYOUT.space.tight);
        out.fit(
            &[unit_face],
            unit.as_bytes(),
            rect.right.saturating_sub(after),
            after,
            base,
            Align::Left,
            if stat == Stat::Distance {
                theme.sub
            } else {
                color
            },
        );
        if stat.caption().is_empty() {
            return;
        }
        out.fit(
            &[note],
            stat.caption().as_bytes(),
            rect.width(),
            rect.left,
            rect.bottom,
            Align::Left,
            theme.sub,
        );
    }
}
