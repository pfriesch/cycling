//! A ring that fills over each hour of the ride, around the minutes into it.
#![no_std]
mod tornante;

const GREEN: i32 = 0x07e0;
const AMBER: i32 = 0xfd20;
const WHITE: i32 = 0xffff;

#[unsafe(no_mangle)]
pub extern "C" fn forms() {
    for face in [tornante::LARGE, tornante::BODY] {
        let digits = tornante::text_width(face, b"59").max(tornante::text_height(face));
        let side = digits + 2 * tornante::unit(8);
        tornante::form(side, side, 1, 1);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn draw(form: i32, width: i32, height: i32) {
    let face = if form == 0 { tornante::LARGE } else { tornante::BODY };
    let elapsed = tornante::metric(tornante::ELAPSED);
    let seconds = if elapsed == tornante::NONE {
        0
    } else {
        elapsed % 3600
    };
    let frac = ((seconds as i64) << 16) / 3600;
    let stroke = tornante::unit(2).max(1);
    let radius = width.min(height) / 2 - stroke;
    let color = if seconds >= 3300 { AMBER } else { GREEN };
    tornante::ring(width / 2, height / 2, radius, stroke, frac as i32, color);
    let mut buffer = [0; 10];
    let minutes = tornante::digits((seconds / 60) as u32, &mut buffer);
    let base = (height + tornante::text_height(face)) / 2;
    tornante::text(face, minutes, base, tornante::CENTRE, WHITE);
}
