pub mod battery;
pub mod bikes;
#[cfg(any(test, feature = "invariants"))]
pub mod check;
pub(crate) mod data;
pub mod done;
pub mod format;
#[cfg(test)]
mod gallery;
pub mod history;
pub mod home;
pub mod phone;
pub mod power;
pub mod resting;
pub mod ride;
pub mod sensors;
pub mod setup;
pub mod sheet;
pub mod sign;
pub mod touch;
pub mod trip;
pub mod workout;

#[cfg(test)]
mod tests {
    use tornante_draw::{Device, limits::C606_BUTTONS, scaled::Scaled};

    /// The probe panel: 3/4, and taller than 3/4 of the C606.
    #[test]
    fn a_panel_taller_than_its_scale_lays_out() {
        let probe = Device::of(Scaled::of(180, 320), &C606_BUTTONS);
        assert_eq!(super::ride::map::ground_rect(&probe.scaled).height(), 220);
    }
}
