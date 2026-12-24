//! The files one kept course is in: its points (`ride::course`), the turns
//! found as it uploaded (`ride::course::stored`) and its height profile
//! (`ride::course::heights`), each written in one atomic commit.
//! [`super::library`] decides which course is in which files.
use super::StoreError;
use super::file::{error, open, write};
use crate::ride::course::heights::{self, Heights};
use crate::ride::course::outline::Outline;
use crate::ride::course::stored::{self, Stored};
use crate::ride::course::turns::Turn;
use crate::ride::course::{Course, DecodeError, Summary, decode, encode, summarize};
use device_api::bulk::{ReadWrite, SECTOR_SIZE};
use firmware_services::files;

/// The files of one course: slot 0 is `course.dat`, `course-turns.dat` and
/// `course-heights.dat`, where TORNANTE kept its one course before the
/// library; slot `n` is `course-n.dat`, `course-n-turns.dat` and
/// `course-n-heights.dat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Files(u8);

impl Files {
    /// The single course's files, which the library reads but never writes.
    pub const LEGACY: Self = Self(0);

    pub const fn slot(slot: u8) -> Self {
        Self(slot)
    }

    pub const fn number(self) -> u8 {
        self.0
    }

    fn course(self) -> files::Name {
        self.name("")
    }

    fn turns(self) -> files::Name {
        self.name("-turns")
    }

    fn heights(self) -> files::Name {
        self.name("-heights")
    }

    fn name(self, suffix: &str) -> files::Name {
        use core::fmt::Write;
        let mut text = heapless::String::<{ files::NAME }>::new();
        let _ = match self.0 {
            0 => write!(text, "course{suffix}.dat"),
            n => write!(text, "course-{n}{suffix}.dat"),
        };
        files::Name::new(&text).expect("a valid file name")
    }
}

/// Hand the file `name`, of its length, to `decode` with a reader of it;
/// `None` without the file.
fn read_file<T>(
    media: &mut impl ReadWrite,
    name: &files::Name,
    decode: impl FnOnce(u32, &mut dyn FnMut(u32, &mut [u8]) -> Result<(), files::Error>) -> T,
) -> Result<Option<T>, StoreError> {
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    let dir = files::mount(&mut store, &mut sector).map_err(error)?;
    let Some(entry) = dir.find(&mut store, name, &mut sector).map_err(error)? else {
        return Ok(None);
    };
    let mut read = |offset: u32, out: &mut [u8]| -> Result<(), files::Error> {
        let mut sector = [0; SECTOR_SIZE];
        let n = dir.read(&mut store, &entry, offset, out, &mut sector)?;
        if n == out.len() {
            Ok(())
        } else {
            Err(files::Error::Range)
        }
    };
    Ok(Some(decode(entry.length, &mut read)))
}

fn decoded<T>(result: Result<T, DecodeError<files::Error>>) -> Result<T, StoreError> {
    match result {
        Ok(value) => Ok(value),
        Err(DecodeError::Read(files::Error::Range)) | Err(DecodeError::Damaged) => {
            Err(StoreError::Damaged)
        }
        Err(DecodeError::Read(read)) => Err(error(read)),
    }
}

/// The course in `files` into `course`; empty when there is none.
pub fn load(
    media: &mut impl ReadWrite,
    files: Files,
    course: &mut Course,
) -> Result<(), StoreError> {
    course.clear();
    match read_file(media, &files.course(), |length, read| {
        decode(length, read, &mut *course)
    })? {
        None => Ok(()),
        Some(result) => decoded(result),
    }
}

/// What a library lists of the course in `files`, read without holding its
/// points; `None` when there is none.
pub fn summary(media: &mut impl ReadWrite, files: Files) -> Result<Option<Summary>, StoreError> {
    read_file(media, &files.course(), |length, read| {
        summarize(length, read)
    })?
    .map(decoded)
    .transpose()
}

/// The shape of the course in `files` for a thumbnail, read without holding
/// its points and resampled at `distance_m` along it; `None` when there is
/// none.
pub fn outline(
    media: &mut impl ReadWrite,
    files: Files,
    distance_m: u32,
) -> Result<Option<Outline>, StoreError> {
    read_file(media, &files.course(), |length, read| {
        crate::ride::course::outline::read(length, read, distance_m)
    })?
    .map(decoded)
    .transpose()
}

/// Store `course` in `files`, replacing the file there in one atomic
/// commit. A store the host has not formatted is not formatted here.
pub fn save(media: &mut impl ReadWrite, files: Files, course: &Course) -> Result<(), StoreError> {
    write(media, &files.course(), |put| encode(course, put))
}

/// The turns stored in `files` for the course `key` into `turns`: how
/// many, or `None` when there are none of this course's that decode.
pub fn load_turns(
    media: &mut impl ReadWrite,
    files: Files,
    key: u32,
    turns: &mut [Turn],
) -> Result<Option<Stored>, StoreError> {
    let read = read_file(media, &files.turns(), |length, read| {
        stored::decode(length, read, turns)
    })?;
    match read {
        None | Some(Err(files::Error::Range)) => Ok(None),
        Some(Ok(stored)) => Ok(stored.filter(|stored| stored.key == key)),
        Some(Err(failed)) => Err(error(failed)),
    }
}

/// Store `turns` of the course `key` in `files`, replacing the file there
/// in one atomic commit.
pub fn save_turns(
    media: &mut impl ReadWrite,
    files: Files,
    key: u32,
    turns: &[Turn],
    full: bool,
) -> Result<(), StoreError> {
    write(media, &files.turns(), |put| {
        stored::encode(key, turns, full, put)
    })
}

/// Remove the turns stored in `files`.
pub fn delete_turns(media: &mut impl ReadWrite, files: Files) -> Result<(), StoreError> {
    remove(media, &files.turns())
}

/// The height profile stored in `files` for the course `key` into `heights`:
/// true when one of this course's decoded; false and empty when there is
/// none, it is of another course, or it does not decode.
pub fn load_heights(
    media: &mut impl ReadWrite,
    files: Files,
    key: u32,
    heights: &mut Heights,
) -> Result<bool, StoreError> {
    heights.clear();
    let read = read_file(media, &files.heights(), |length, read| {
        heights::decode(length, read, heights)
    })?;
    match read {
        None | Some(Err(files::Error::Range)) => {
            heights.clear();
            Ok(false)
        }
        Some(Ok(None)) => {
            heights.clear();
            Ok(false)
        }
        Some(Ok(Some(()))) if heights.key() == key => Ok(true),
        Some(Ok(Some(()))) => {
            heights.clear();
            Ok(false)
        }
        Some(Err(failed)) => {
            heights.clear();
            Err(error(failed))
        }
    }
}

/// Store `heights` in `files`, replacing the file there in one atomic
/// commit.
pub fn save_heights(
    media: &mut impl ReadWrite,
    files: Files,
    heights: &Heights,
) -> Result<(), StoreError> {
    save_heights_key(media, files, heights.key(), heights)
}

/// Store `heights` in `files` as the profile of the course `key`.
pub(crate) fn save_heights_key(
    media: &mut impl ReadWrite,
    files: Files,
    key: u32,
    heights: &Heights,
) -> Result<(), StoreError> {
    write(media, &files.heights(), |put| {
        heights::encode_keyed(key, heights, put)
    })
}

/// Remove the height profile stored in `files`.
pub fn delete_heights(media: &mut impl ReadWrite, files: Files) -> Result<(), StoreError> {
    remove(media, &files.heights())
}

/// Remove the course in `files`, and then the turns and height profile
/// stored beside it. A cut between leaves files that name no course.
pub fn delete(media: &mut impl ReadWrite, files: Files) -> Result<(), StoreError> {
    remove(media, &files.course())?;
    if let Err(error) = delete_turns(media, files) {
        log::warn!(target: "sdk.course", "turns_not_deleted error={error:?}");
    }
    if let Err(error) = delete_heights(media, files) {
        log::warn!(target: "sdk.course", "heights_not_deleted error={error:?}");
    }
    Ok(())
}

pub(super) fn remove(media: &mut impl ReadWrite, name: &files::Name) -> Result<(), StoreError> {
    let mut sector = [0; SECTOR_SIZE];
    let mut store = open(media, &mut sector)?;
    match files::delete(&mut store, name, &mut sector) {
        Ok(()) | Err(files::Error::NotFound) => Ok(()),
        Err(failed) => Err(error(failed)),
    }
}
