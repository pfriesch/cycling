//! The rider and bike profiles kept on the phone.
//!
//! These are the phone's own settings: FTP and heart-rate thresholds feed the
//! analysis, and bike weight is the default for weight-relative figures. The
//! device keeps its own profile today; the phone stores this one so offline
//! analysis works before anything is sent to the bike computer.

use crate::shapes::{Bike, Mode, Profile, Rider};
use exact_data_seam::Value;
use serde::{Deserialize, Serialize};

pub const FILE: &str = "app:/data/profile.json";

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Stored {
    pub rider: RiderProfile,
    pub bikes: Vec<BikeProfile>,
    pub modes: Vec<ModeProfile>,
    pub active_mode: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct RiderProfile {
    pub sex: String,
    pub birth: String,
    pub height: f64,
    pub weight: f64,
    pub max_hr: f64,
    pub ftp: f64,
    pub lthr: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct BikeProfile {
    pub id: String,
    pub name: String,
    pub weight: f64,
    pub wheel: f64,
    pub active: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct ModeProfile {
    pub id: String,
    pub name: String,
    pub color: String,
    pub icon: String,
}

impl Stored {
    pub fn read(bytes: &[u8]) -> Stored {
        serde_json::from_slice(bytes).unwrap_or_default()
    }

    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a profile serializes")
    }

    pub fn shape(&self) -> Profile {
        Profile {
            rider: Rider {
                sex: self.rider.sex.clone(),
                birth: self.rider.birth.clone(),
                height: self.rider.height,
                weight: self.rider.weight,
                max_hr: self.rider.max_hr,
                ftp: self.rider.ftp,
                lthr: self.rider.lthr,
            },
            bikes: self
                .bikes
                .iter()
                .map(|b| Bike {
                    id: b.id.clone(),
                    name: b.name.clone(),
                    weight: b.weight,
                    wheel: b.wheel,
                    active: b.active,
                })
                .collect(),
            modes: self
                .modes
                .iter()
                .map(|m| Mode {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    color: m.color.clone(),
                    icon: m.icon.clone(),
                })
                .collect(),
            active_mode: self.active_mode.clone(),
        }
    }

    pub fn set_rider(&mut self, args: &[Value]) -> Result<(), String> {
        let text = |i: usize| {
            args.get(i)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let number = |i: usize| {
            number(args.get(i)).ok_or_else(|| "Enter numbers for the rider profile.".to_string())
        };
        let sex = text(0);
        if !matches!(sex.as_str(), "" | "female" | "male" | "other") {
            return Err("Choose a sex or leave it unset.".into());
        }
        let birth = text(1);
        if !birth.is_empty() && !valid_birth(&birth) {
            return Err("Use a birth date like 1990-05-10, or leave it empty.".into());
        }
        let height = number(2)?;
        let weight = number(3)?;
        let max_hr = number(4)?;
        let ftp = number(5)?;
        let lthr = number(6)?;
        if height < 0.0 || height > 260.0 {
            return Err("Height must be between 0 and 260 cm.".into());
        }
        if weight < 0.0 || weight > 400.0 {
            return Err("Weight must be between 0 and 400 kg.".into());
        }
        if max_hr < 0.0 || max_hr > 260.0 {
            return Err("Max heart rate must be between 0 and 260 bpm.".into());
        }
        if lthr < 0.0 || lthr > 260.0 {
            return Err("LTHR must be between 0 and 260 bpm.".into());
        }
        if ftp < 0.0 || ftp > 2500.0 {
            return Err("FTP must be between 0 and 2500 W.".into());
        }
        self.rider = RiderProfile {
            sex,
            birth,
            height,
            weight,
            max_hr,
            ftp,
            lthr,
        };
        Ok(())
    }

    pub fn save_bike(&mut self, args: &[Value]) -> Result<(), String> {
        let id = args
            .first()
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let name = args
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let weight =
            number(args.get(2)).ok_or_else(|| "Enter the bike's weight in kg.".to_string())?;
        let wheel = number(args.get(3))
            .ok_or_else(|| "Enter the wheel circumference in mm.".to_string())?;
        if name.is_empty() {
            return Err("A bike needs a name.".into());
        }
        if weight < 0.0 || weight > 100.0 {
            return Err("Bike weight must be between 0 and 100 kg.".into());
        }
        if wheel < 0.0 || wheel > 4000.0 {
            return Err("Wheel circumference must be between 0 and 4000 mm.".into());
        }
        if let Some(bike) = self.bikes.iter_mut().find(|b| b.id == id && !id.is_empty()) {
            bike.name = name;
            bike.weight = weight;
            bike.wheel = wheel;
        } else {
            let new_id = if id.is_empty() { self.next_id() } else { id };
            if self.bikes.iter().any(|b| b.id == new_id) {
                return Err("That bike already exists.".into());
            }
            let active = self.bikes.is_empty();
            self.bikes.push(BikeProfile {
                id: new_id,
                name,
                weight,
                wheel,
                active,
            });
        }
        self.normalize();
        Ok(())
    }

    pub fn activate_bike(&mut self, id: &str) {
        for bike in &mut self.bikes {
            bike.active = bike.id == id;
        }
    }

    pub fn remove_bike(&mut self, id: &str) {
        self.bikes.retain(|b| b.id != id);
        self.normalize();
    }

    pub fn save_mode(&mut self, args: &[Value]) -> Result<(), String> {
        let text = |i: usize| {
            args.get(i).and_then(Value::as_str).unwrap_or_default().trim().to_string()
        };
        let id = text(0);
        let name = text(1);
        let color = text(2);
        let icon = text(3);
        if name.is_empty() || name.chars().count() > 32 {
            return Err("A riding mode needs a name of up to 32 characters.".into());
        }
        if !matches!(color.as_str(), "blue" | "green" | "orange" | "purple" | "red") {
            return Err("Choose one of the mode colours.".into());
        }
        if !matches!(icon.as_str(), "road" | "mountain" | "trail" | "indoor" | "commute") {
            return Err("Choose one of the mode icons.".into());
        }
        if let Some(mode) = self.modes.iter_mut().find(|m| !id.is_empty() && m.id == id) {
            mode.name = name;
            mode.color = color;
            mode.icon = icon;
        } else {
            if self.modes.len() >= 12 {
                return Err("A bike computer supports up to 12 riding modes.".into());
            }
            let new_id = if id.is_empty() { self.next_mode_id() } else { id };
            if self.modes.iter().any(|m| m.id == new_id) {
                return Err("That riding mode already exists.".into());
            }
            self.modes.push(ModeProfile { id: new_id.clone(), name, color, icon });
            if self.active_mode.is_empty() {
                self.active_mode = new_id;
            }
        }
        Ok(())
    }

    pub fn activate_mode(&mut self, id: &str) {
        if self.modes.iter().any(|m| m.id == id) {
            self.active_mode = id.to_string();
        }
    }

    pub fn remove_mode(&mut self, id: &str) {
        self.modes.retain(|m| m.id != id);
        if self.active_mode == id {
            self.active_mode = self.modes.first().map_or_else(String::new, |m| m.id.clone());
        }
    }

    fn next_mode_id(&self) -> String {
        let mut n = 1;
        loop {
            let id = format!("mode-{n}");
            if !self.modes.iter().any(|m| m.id == id) {
                return id;
            }
            n += 1;
        }
    }

    fn normalize(&mut self) {
        let active = self.bikes.iter().filter(|b| b.active).count();
        if active == 0 {
            if let Some(first) = self.bikes.first_mut() {
                first.active = true;
            }
        } else if active > 1 {
            let mut seen = false;
            for bike in &mut self.bikes {
                if bike.active {
                    if seen {
                        bike.active = false;
                    }
                    seen = true;
                }
            }
        }
    }

    fn next_id(&self) -> String {
        let mut n = 1;
        loop {
            let id = format!("bike-{n}");
            if !self.bikes.iter().any(|b| b.id == id) {
                return id;
            }
            n += 1;
        }
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) if n.is_finite() => Some(*n),
        Some(v) => v
            .as_str()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|n| n.is_finite()),
        None => None,
    }
}

fn valid_birth(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

impl From<&RiderProfile> for crate::fit::Rider {
    fn from(r: &RiderProfile) -> Self {
        Self {
            ftp: r.ftp,
            lthr: r.lthr,
            max_hr: r.max_hr,
            weight: r.weight,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args(values: serde_json::Value) -> Vec<Value> {
        match values {
            serde_json::Value::Array(items) => items
                .into_iter()
                .map(|v| match v {
                    serde_json::Value::String(s) => Value::str(&s),
                    serde_json::Value::Number(n) => Value::Number(n.as_f64().unwrap_or_default()),
                    serde_json::Value::Bool(b) => Value::Bool(b),
                    _ => Value::Unit,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn rider_profile_round_trips_and_validates() {
        let mut stored = Stored::default();
        stored
            .set_rider(&args(json!(["male", "1990-05-10", 180, 70, 190, 250, 160])))
            .unwrap();
        assert_eq!(stored.rider.ftp, 250.0);
        let bytes = stored.bytes();
        let again = Stored::read(&bytes);
        assert_eq!(stored, again);
        assert!(stored
            .set_rider(&args(json!(["male", "bad", 180, 70, 190, 250, 160])))
            .is_err());
        assert!(stored
            .set_rider(&args(json!(["male", "", 180, 70, 190, "250", 160])))
            .is_ok());
    }

    #[test]
    fn riding_modes_are_capped_at_twelve() {
        let mut stored = Stored::default();
        for name in 0..12 {
            stored
                .save_mode(&args(json!(["", format!("Mode {name}"), "blue", "road"])))
                .unwrap();
        }
        assert_eq!(stored.modes.len(), 12);
        assert!(stored
            .save_mode(&args(json!(["", "Too many", "blue", "road"])))
            .is_err());
    }

    #[test]
    fn riding_modes_validate_and_keep_an_active_choice() {
        let mut stored = Stored::default();
        stored.save_mode(&args(json!(["", "Road", "blue", "road"]))).unwrap();
        stored.save_mode(&args(json!(["", "Gravel", "orange", "trail"]))).unwrap();
        assert_eq!(stored.modes.len(), 2);
        assert_eq!(stored.active_mode, "mode-1");
        stored.activate_mode("mode-2");
        assert_eq!(stored.active_mode, "mode-2");
        assert!(stored.save_mode(&args(json!(["", "", "blue", "road"]))).is_err());
        assert!(stored.save_mode(&args(json!(["", "Bad", "pink", "road"]))).is_err());
        let bytes = stored.bytes();
        assert_eq!(stored, Stored::read(&bytes));
        stored.remove_mode("mode-2");
        assert_eq!(stored.active_mode, "mode-1");
    }

    #[test]
    fn bikes_keep_one_active() {
        let mut stored = Stored::default();
        stored
            .save_bike(&args(json!(["", "Road", 8.5, 2155])))
            .unwrap();
        stored
            .save_bike(&args(json!(["", "Gravel", 10, 2200])))
            .unwrap();
        assert_eq!(stored.bikes.len(), 2);
        assert!(stored.bikes[0].active);
        let id = stored.bikes[1].id.clone();
        stored.activate_bike(&id);
        assert!(stored.bikes[1].active && !stored.bikes[0].active);
        stored.remove_bike(&id);
        assert!(stored.bikes[0].active);
        assert!(stored.save_bike(&args(json!(["", "", 8, 2100]))).is_err());
    }
}
