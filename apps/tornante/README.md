# Tornante

The `tornante` crate owns the cycling application: its runtime, the tile
composition and the screens. It builds on two crates below it.
[tornante-domain](../tornante-domain/src/lib.rs) holds rides, courses, workouts, sensors
and the files Tornante keeps, and reaches neither the app nor drawing.
[tornante-draw](../tornante-draw/src/lib.rs) holds the drawing primitives the screens
paint with: canvas, chrome, themes, icons, key cues and panel scaling.

Tornante was called VANA. The crates are renamed now; only what already
stored data, wire formats or external names depend on keeps the old name:
the `VANA-RIDES` (including `VANA-RIDES-V1`), `VANA-AREAS`, `VANA-TERRAIN` and
`VANA-MAP` tags; the `VANA…1` file magics (`VANAMAP1`, `VANACLM1`, `VANAPLC1`);
the Bluetooth service ids; the `vana.bond` and `vana.cloud` secrets and the
`vana.link` topic and `vana.link.bonded` key; the `vana` HTTP cookie and
`Host: vana` header; `app:/data/vana-log.jsonl` and the `vana-token` web
storage key; the `vanaride` URL scheme and the `vanawake` launch module (its
`VanaWake` type too); the app
ids `computer.cycling.vana` and `computer.cycling.vana.link`, the
`vana-companion-dev` service and its AppDrop links; the `vana` WebAssembly
import module and the `BH_PLATFORM_VANA` and `VANA_NO_LIBC` WAMR platform
macros; and the trace labels `vana-features`, `vana.tick`, `vana.present`,
`vana.after` and `vana.present.map_fill`. Changing one of the stored or wire
names orphans a rider's data or pairing.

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
