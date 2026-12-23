//! Reading and writing one small file on FILES whole.
use super::StoreError;
use device_api::bulk::{ReadWrite, SECTOR_SIZE};
use firmware_services::checksum::Crc32;
use firmware_services::{files, volume};

pub(super) fn error(error: files::Error) -> StoreError {
    use device_api::bulk::Error as Media;
    match error {
        files::Error::Media(Media::Failed) | files::Error::Stale => StoreError::Media,
        files::Error::Full | files::Error::TooLarge => StoreError::Full,
        files::Error::Mismatch => StoreError::Damaged,
        _ => StoreError::Unavailable,
    }
}

pub(super) fn open<'a, M: ReadWrite>(
    media: &'a mut M,
    sector: &mut files::Sector,
) -> Result<volume::Volume<'a, M>, StoreError> {
    volume::open(media, &volume::FILES, sector).map_err(|error| match error {
        volume::Error::Media(device_api::bulk::Error::Failed) => StoreError::Media,
        _ => StoreError::Unavailable,
    })
}

/// The start of the file `name` into `out`, and the file's whole length;
/// `None` when the store has no such file. A length past `out`'s says the
/// file is not one the caller wrote.
pub fn read(
    media: &mut impl ReadWrite,
    name: &files::Name,
    out: &mut [u8],
) -> Result<Option<usize>, StoreError> {
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let Some(entry) = dir.find(&mut store, name, &mut sector).map_err(error)? else {
        return Ok(None);
    };
    let length = entry.length as usize;
    let wanted = length.min(out.len());
    let mut filled = 0;
    while filled < wanted {
        let n = dir
            .read(
                &mut store,
                &entry,
                filled as u32,
                &mut out[filled..wanted],
                &mut sector,
            )
            .map_err(error)?;
        if n == 0 {
            return Err(StoreError::Damaged);
        }
        filled += n;
    }
    Ok(Some(length))
}

/// Write the file `encode` gives, twice: once for its length and CRC, then
/// to the store, replacing the file there in one atomic commit. A store the
/// host has not formatted is not formatted here.
pub fn write(
    media: &mut impl ReadWrite,
    name: &files::Name,
    encode: impl Fn(&mut dyn FnMut(&[u8])),
) -> Result<(), StoreError> {
    let mut length = 0u32;
    let mut crc = Crc32::new();
    encode(&mut |bytes| {
        length += bytes.len() as u32;
        crc = crc.update(bytes);
    });
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let mut writer = dir
        .begin(&mut store, name, length, &mut sector)
        .map_err(error)?;
    // Whole sectors to the writer, and the short last one at the end.
    let mut held = [0u8; SECTOR_SIZE];
    let mut filled = 0;
    let mut failed = None;
    encode(&mut |mut bytes| {
        while !bytes.is_empty() && failed.is_none() {
            let n = bytes.len().min(SECTOR_SIZE - filled);
            held[filled..filled + n].copy_from_slice(&bytes[..n]);
            filled += n;
            bytes = &bytes[n..];
            if filled == SECTOR_SIZE {
                failed = writer.write(&mut store, &held).err();
                filled = 0;
            }
        }
    });
    if let Some(failed) = failed {
        return Err(error(failed));
    }
    writer.write(&mut store, &held[..filled]).map_err(error)?;
    writer
        .commit(&mut store, crc.finish(), core::slice::from_mut(&mut sector))
        .map_err(error)?;
    Ok(())
}
