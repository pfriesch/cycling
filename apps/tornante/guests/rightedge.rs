//! Right-aligns text in a box one pixel wide, narrower than a glyph's spill.
#![no_std]
mod tornante;
#[unsafe(no_mangle)]
pub extern "C" fn forms() {
    tornante::form(1, tornante::text_height(tornante::BODY) + 4, 0, 1);
}
#[unsafe(no_mangle)]
pub extern "C" fn draw(_form: i32, _width: i32, _height: i32) {
    tornante::text(
        tornante::BODY,
        b"1",
        tornante::text_height(tornante::BODY),
        tornante::RIGHT,
        0xffff,
    );
}
