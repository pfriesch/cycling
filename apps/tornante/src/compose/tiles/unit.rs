use crate::compose::data::{Data, Metric};
use crate::compose::solve::Placed;
use crate::compose::tile::{Form, Forms, Tile};
use firmware_shell::rendering::font::FaceRole;
use tornante_draw::canvas::Canvas;
use tornante_draw::chrome::{Align, SECONDARY};
use tornante_draw::scaled::Scaled;

pub struct Unit;

const FACES: [FaceRole; 2] = [FaceRole::Body, FaceRole::Caption];

impl Tile for Unit {
    type Arg = Metric;
    const NAME: &'static str = "unit";

    fn forms(metric: Metric, at: &Scaled) -> Forms {
        FACES
            .iter()
            .map(|&role| Form::text(at.face(role), metric.unit().as_bytes()))
            .collect()
    }

    fn prepare(metric: Metric, placed: &Placed, at: &Scaled, data: &dyn Data, out: &mut Canvas) {
        let face = at.face(FACES[usize::from(placed.form)]);
        let rect = placed.rect;
        out.fit(
            &[face],
            data.unit_metric(metric).as_bytes(),
            usize::from(rect.width()),
            usize::from(rect.left),
            usize::from(rect.bottom),
            Align::Left,
            SECONDARY,
        );
    }
}
