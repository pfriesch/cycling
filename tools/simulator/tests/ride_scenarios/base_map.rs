//! The base map of a real place, from an area pack built by `tools/terrain`.
use super::*;
use device_api::server::Method;
use shell_simulator::artifacts::Canvas;
use tornante_draw::chrome::rgb;

const LAYERS: [(&str, u16); 19] = [
    ("sea", rgb(0x18, 0x2a, 0x42)),
    ("water", rgb(0x24, 0x3c, 0x58)),
    ("wood", rgb(0x1a, 0x36, 0x20)),
    ("green", rgb(0x1e, 0x30, 0x22)),
    ("farmland", rgb(0x2a, 0x2a, 0x22)),
    ("urban", rgb(0x24, 0x26, 0x2a)),
    ("landuse", rgb(0x26, 0x28, 0x2a)),
    ("building", rgb(0x38, 0x38, 0x40)),
    ("waterway", rgb(0x3a, 0x62, 0x86)),
    ("motorway", rgb(0x70, 0x54, 0x54)),
    ("trunk", rgb(0x64, 0x54, 0x48)),
    ("primary", rgb(0x58, 0x50, 0x48)),
    ("secondary", rgb(0x4c, 0x4c, 0x50)),
    ("tertiary", rgb(0x40, 0x40, 0x44)),
    ("residential", rgb(0x36, 0x36, 0x3a)),
    ("cycleway", rgb(0x30, 0x38, 0x58)),
    ("service", rgb(0x3a, 0x34, 0x30)),
    ("path", rgb(0x4a, 0x3a, 0x2e)),
    ("ground", rgb(0x10, 0x10, 0x12)),
];

const ROADS: [&str; 9] = [
    "motorway",
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "residential",
    "cycleway",
    "service",
    "path",
];

fn ride(pack: &[u8], gpx: &str, metres: f64) -> Sim {
    let mut sim = Sim::new();
    sim.fit_bulk(Presence::Ready);
    let mut sim = equip(sim.boot());
    sim.init_bulk();
    sim.format_files();
    sim.install_terrain(b"CHILE-TERRAIN-V1", pack);
    sim.connect_phone();
    let (status, body) = sim.phone_request(Method::Put, "/api/course", gpx.as_bytes());
    assert_eq!(status, 200, "{body}");
    sim.disconnect_phone();
    sim.advance(seconds(1));
    sim.ride_route(Route::from_gpx(gpx).unwrap());
    sim.pair(&["HEART RATE", "POWER METER", "SPEED/CAD"]);
    sim.ride_at(25.0, 210.0, 150.0, 88.0);
    sim.start_ride();
    sim.ride_page("ride/map");
    ride_to(&mut sim, metres);
    sim
}

/// The map between the turn badge and the notices.
fn middle(sim: &Sim) -> Vec<u16> {
    let screen = sim.screen();
    screen.pixels[95 * screen.width..280 * screen.width].to_vec()
}

#[test]
#[ignore = "needs CYCLING_MAP_PACK, CYCLING_MAP_GPX and CYCLING_MAP_OUT"]
fn report_the_map_of_a_real_place() {
    let var = |name| std::env::var(name).unwrap();
    let pack = std::fs::read(var("CYCLING_MAP_PACK")).unwrap();
    let gpx = std::fs::read_to_string(var("CYCLING_MAP_GPX")).unwrap();
    let out = std::path::PathBuf::from(var("CYCLING_MAP_OUT"));
    std::fs::create_dir_all(&out).unwrap();
    let metres = std::env::var("CYCLING_MAP_AT").map_or(400.0, |v| v.parse().unwrap());
    let mut sim = ride(&pack, &gpx, metres);
    sim.ride_at(0.0, 0.0, 120.0, 0.0);
    for level in 0..9 {
        if level > 0 {
            sim.tap(120, 160);
        }
        let mut last = middle(&sim);
        let (mut settled, mut waited) = (0, 0);
        while waited < 8_000 {
            sim.advance(100);
            waited += 100;
            let now = middle(&sim);
            if now != last {
                settled = waited;
                last = now;
            }
        }
        let roads: usize = LAYERS
            .iter()
            .filter(|(name, _)| ROADS.contains(name))
            .map(|&(_, color)| map_pixels(&sim, color))
            .sum();
        assert!(
            level > 1 || roads > 500,
            "level {level}: {roads} px of road"
        );
        let layers: Vec<String> = LAYERS
            .iter()
            .map(|&(name, color)| (name, map_pixels(&sim, color)))
            .filter(|&(_, px)| px > 0)
            .map(|(name, px)| format!("{name} {px}"))
            .collect();
        println!("level {level}: settled {settled} ms; {}", layers.join(", "));
        let (_, status) = sim.command("STATUS");
        println!(
            "  {}",
            status
                .split(' ')
                .filter(|f| f.starts_with("map_"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let screen = sim.screen();
        let mut canvas = Canvas::new(screen.width, screen.height, [0; 3]);
        canvas.blit565(0, 0, screen.width, screen.height, &screen.pixels, 1);
        std::fs::write(out.join(format!("level-{level}.png")), canvas.png()).unwrap();
    }
}
