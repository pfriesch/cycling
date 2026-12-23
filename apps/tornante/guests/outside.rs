//! Draws one pixel past its box, so accept refuses it.
#![no_std]
mod tornante;

#[unsafe(no_mangle)]
pub extern "C" fn forms() {
    tornante::form(tornante::unit(24), tornante::unit(24), 1, 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn draw(_form: i32, width: i32, height: i32) {
    tornante::bar(0, 0, width + 1, height, 0xffff);
}
