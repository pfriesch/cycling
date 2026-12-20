//! The committed synthetic base-map pack exercises the version 4 reader the
//! builder writes.
use terrain::pack::HEADER_BYTES;
use terrain::{Header, MapCache, MapKey, MapLookup, MapTile};

const PACK: &[u8] = include_bytes!("data/base-map.terrain");

#[test]
fn the_base_map_fixture_reads_and_holds_areas_and_lines() {
    let header = Header::parse(PACK[..HEADER_BYTES].try_into().unwrap()).unwrap();
    assert_eq!(header.map_level_count, 9);
    assert!(header.map_tiles > 0);
    let mut source: &[u8] = PACK;
    let mut total = 0;
    let mut areas = 0;
    let mut lines = 0;
    let mut first_key = None;
    for index in 0..header.map_level_count {
        let level = header.map_level(&mut source, index).unwrap();
        for y in level.y0..level.y0 + level.rows {
            for x in level.x0..level.x0 + level.cols {
                let Some((offset, length)) =
                    header.map_tile_entry(&mut source, &level, x, y).unwrap()
                else {
                    continue;
                };
                let tile = MapTile::parse(
                    &PACK[offset as usize..(offset + length) as usize],
                    level.zoom,
                    x,
                    y,
                )
                .unwrap();
                total += 1;
                first_key.get_or_insert(MapKey {
                    zoom: level.zoom,
                    x,
                    y,
                });
                areas += tile.area_count();
                lines += tile.line_count();
            }
        }
    }
    assert!(total > 0);
    assert!(areas > 0);
    assert!(lines > 0);
    let mut arena = [0u8; 4 * terrain::PAGE_BYTES];
    let mut cache = MapCache::new(&mut arena);
    let key = first_key.unwrap();
    let mut steps = 0;
    while !cache.step(&mut source, &header, key).unwrap() {
        steps += 1;
        assert!(steps < 100);
    }
    assert!(matches!(cache.get(key), MapLookup::Ready(_)));
}

#[test]
fn the_container_fixture_lists_its_areas_and_picks_the_one_holding_the_fix() {
    use terrain::areas::{AreaEntry, ENTRY_BYTES, HEADER_BYTES, Header, prefer};
    const CONTAINER: &[u8] = include_bytes!("data/base-areas.pack");
    let header = Header::parse(CONTAINER[..HEADER_BYTES].try_into().unwrap()).unwrap();
    assert_eq!(header.count, 2);
    let entries: Vec<AreaEntry> = (0..header.count)
        .map(|index| {
            let at = header.entries as usize + usize::from(index) * ENTRY_BYTES;
            AreaEntry::parse(CONTAINER[at..at + ENTRY_BYTES].try_into().unwrap()).unwrap()
        })
        .collect();
    assert_eq!(entries[0].name(), b"santiago-a");
    assert_eq!(entries[1].name(), b"santiago-b");
    let pick = |lat: i32, lon: i32| {
        let mut best = None;
        for &entry in &entries {
            best = prefer(best, entry, Some((lat, lon)));
        }
        best.unwrap().name().to_vec()
    };
    assert_eq!(pick(-33_450_000, -70_660_000), b"santiago-a");
    assert_eq!(pick(-33_400_000, -70_600_000), b"santiago-b");
    // Outside both, the nearest centre wins.
    assert_eq!(pick(-33_430_000, -70_600_000), b"santiago-b");
}
