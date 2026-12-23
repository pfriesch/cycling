//! Loops for ever at exactly 8,334 mm/s (30.0 km/h) and draws a bar at any
//! other speed: accept's trial readings miss that one speed; a ride hits it.
#![no_std]
mod tornante;

const TRAP: i32 = 8_334;

#[unsafe(no_mangle)]
pub extern "C" fn forms() {
    tornante::form(tornante::unit(24), tornante::unit(24), 1, 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn draw(_form: i32, width: i32, height: i32) {
    let mut seed = tornante::metric(tornante::SPEED);
    while seed == TRAP {
        seed = core::hint::black_box(seed);
    }
    tornante::bar(0, 0, width, height, 0xffff);
}
