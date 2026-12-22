use core::fmt::Write;

#[derive(Clone)]
#[cfg_attr(not(target_os = "none"), derive(Debug))]
pub struct Text<const N: usize> {
    bytes: [u8; N],
    len: usize,
}
impl<const N: usize> Default for Text<N> {
    fn default() -> Self {
        Self::new()
    }
}
impl<const N: usize> Text<N> {
    pub const fn new() -> Self {
        Self {
            bytes: [0; N],
            len: 0,
        }
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }
    pub fn push_str(&mut self, value: &str) -> core::fmt::Result {
        self.write_str(value)
    }
    pub fn push_char(&mut self, byte: u8) -> core::fmt::Result {
        if self.len >= N {
            return Err(core::fmt::Error);
        }
        self.bytes[self.len] = byte;
        self.len += 1;
        Ok(())
    }
    /// Append decimal digits without going through `core::fmt`.
    pub fn push_u64(&mut self, mut value: u64) -> core::fmt::Result {
        let mut digits = [0u8; 20];
        let mut count = 0;
        loop {
            digits[count] = b'0' + (value % 10) as u8;
            count += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        if self.len + count > N {
            return Err(core::fmt::Error);
        }
        for index in (0..count).rev() {
            self.bytes[self.len] = digits[index];
            self.len += 1;
        }
        Ok(())
    }
    /// `push_u64` with at least `width` digits, zero-padded.
    pub fn push_u64_padded(&mut self, value: u64, width: usize) -> core::fmt::Result {
        let mut digits = [0u8; 20];
        let mut count = 0;
        let mut rest = value;
        loop {
            digits[count] = b'0' + (rest % 10) as u8;
            count += 1;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        let zeros = width.saturating_sub(count);
        if self.len + zeros + count > N {
            return Err(core::fmt::Error);
        }
        for _ in 0..zeros {
            self.push_char(b'0')?;
        }
        for index in (0..count).rev() {
            self.bytes[self.len] = digits[index];
            self.len += 1;
        }
        Ok(())
    }
    pub fn push_i64(&mut self, value: i64) -> core::fmt::Result {
        if value < 0 {
            self.push_char(b'-')?;
            self.push_u64(value.unsigned_abs())
        } else {
            self.push_u64(value as u64)
        }
    }
}

/// Integers that can append their decimal form to a `Text`.
pub trait Decimal {
    fn push_decimal<const N: usize>(&self, out: &mut Text<N>) -> core::fmt::Result;
}
macro_rules! unsigned_decimal {
    ($($ty:ty),*) => {$(
        impl Decimal for $ty {
            fn push_decimal<const N: usize>(&self, out: &mut Text<N>) -> core::fmt::Result {
                out.push_u64(u64::from(*self))
            }
        }
    )*};
}
macro_rules! signed_decimal {
    ($($ty:ty),*) => {$(
        impl Decimal for $ty {
            fn push_decimal<const N: usize>(&self, out: &mut Text<N>) -> core::fmt::Result {
                out.push_i64(i64::from(*self))
            }
        }
    )*};
}
unsigned_decimal!(u8, u16, u32, u64);
signed_decimal!(i8, i16, i32, i64);
impl<const N: usize> core::fmt::Write for Text<N> {
    fn write_str(&mut self, value: &str) -> core::fmt::Result {
        if self.len + value.len() > N {
            return Err(core::fmt::Error);
        }
        self.bytes[self.len..][..value.len()].copy_from_slice(value.as_bytes());
        self.len += value.len();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    #[test]
    fn fast_decimal_matches_core_formatting() {
        for value in [0u64, 1, 9, 10, 99, 100, 1234567890, u64::MAX] {
            let mut text = Text::<20>::new();
            text.push_u64(value).unwrap();
            assert_eq!(text.as_str(), format!("{value}"));
            for width in [1usize, 2, 5, 20] {
                let mut padded = Text::<20>::new();
                padded.push_u64_padded(value, width).unwrap();
                assert_eq!(padded.as_str(), format!("{value:0width$}", width = width));
            }
        }
        for value in [i64::MIN, -12345, -1, 0, 1, 12345, i64::MAX] {
            let mut text = Text::<20>::new();
            text.push_i64(value).unwrap();
            assert_eq!(text.as_str(), format!("{value}"));
        }
        let mut short = Text::<2>::new();
        assert!(short.push_u64(123).is_err());
    }
}
