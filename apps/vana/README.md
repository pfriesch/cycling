# Tornante

The `vana` crate owns the cycling application: its runtime, the tile
composition and the screens. It builds on two crates below it.
[vana-domain](../vana-domain/src/lib.rs) holds rides, courses, workouts, sensors
and the files Tornante keeps, and reaches neither the app nor drawing.
[vana-draw](../vana-draw/src/lib.rs) holds the drawing primitives the screens
paint with: canvas, chrome, themes, icons, key cues and panel scaling.

Tornante was called VANA. Its crates, log lines and code comments keep that
name, and so must everything already stored or spoken between devices: the
`VANA-RIDES`, `VANA-AREAS`, `VANA-TERRAIN` and `VANA-MAP` tags, the `VANA…1`
file magics, the Bluetooth service ids, the `vana.*` secrets and the `vanaride`
links. Changing one of those orphans a rider's data or pairing.

Start with `src/app.rs`. Its `Runtime` handles input, advances recording and sensor
state, presents screens through the shell, and handles application commands.
Firmware and simulator composition call it directly. The private `src/app/`
modules group input, sensor links, sensor readings, recording, presentation and
command handling; they implement the same runtime without exposing its state.

- `src/compose/` lays screens out as trees of tiles.
- `src/screens/` owns workout and sensor presentation.

Tornante consumes device contracts and the shared shell. It must not import a board or
HAL. Hardware acquisition continues independently of the active screen.

Preserve existing ride records and terminal wire formats when changing these
modules. The BLE profile selector Tornante interprets is stored in the
[shell settings envelope](../../packages/shell/README.md).

Run host checks with `cargo t`. See [ride recording](../../docs/ride-recording.md)
for persistence and export guarantees, and [architecture](../../docs/architecture.md)
for package boundaries.
