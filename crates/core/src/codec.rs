//! Little-endian readers and writers for PTP datasets.

use crate::error::{Error, Result};

/// PTP data type codes (PIMA 15740, section 5.3).
pub mod dt {
    pub const INT8: u16 = 0x0001;
    pub const UINT8: u16 = 0x0002;
    pub const INT16: u16 = 0x0003;
    pub const UINT16: u16 = 0x0004;
    pub const INT32: u16 = 0x0005;
    pub const UINT32: u16 = 0x0006;
    pub const INT64: u16 = 0x0007;
    pub const UINT64: u16 = 0x0008;
    pub const INT128: u16 = 0x0009;
    pub const UINT128: u16 = 0x000A;
    pub const ARRAY: u16 = 0x4000;
    pub const STR: u16 = 0xFFFF;
}

/// A property value. All integer widths are widened to `i64`; unsigned 64-bit
/// values keep their bit pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Int(i64),
    Str(String),
    Array(Vec<i64>),
}

impl Value {
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }
}

pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    pub fn peek_u16(&self) -> Option<u16> {
        let b = self.buf.get(self.pos..self.pos + 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.remaining() < n {
            return Err(Error::Protocol(format!(
                "needed {n} bytes at offset {} but only {} remain",
                self.pos,
                self.remaining()
            )));
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn u64(&mut self) -> Result<u64> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }

    /// PTP string: one byte holding the number of UTF-16 code units (including
    /// the terminating null), followed by the code units.
    pub fn string(&mut self) -> Result<String> {
        let n = self.u8()? as usize;
        let raw = self.take(n * 2)?;
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        Ok(String::from_utf16_lossy(&units))
    }

    /// PTP array of u16: a u32 count followed by the items.
    pub fn u16_array(&mut self) -> Result<Vec<u16>> {
        let n = self.u32()? as usize;
        if n > self.remaining() / 2 {
            return Err(Error::Protocol(format!("array of {n} items does not fit")));
        }
        (0..n).map(|_| self.u16()).collect()
    }

    fn int(&mut self, datatype: u16) -> Result<i64> {
        Ok(match datatype {
            dt::INT8 => self.u8()? as i8 as i64,
            dt::UINT8 => self.u8()? as i64,
            dt::INT16 => self.u16()? as i16 as i64,
            dt::UINT16 => self.u16()? as i64,
            dt::INT32 => self.u32()? as i32 as i64,
            dt::UINT32 => self.u32()? as i64,
            dt::INT64 | dt::UINT64 => self.u64()? as i64,
            other => {
                return Err(Error::Protocol(format!(
                    "unsupported data type 0x{other:04X}"
                )));
            }
        })
    }

    /// Read one value of the given PTP data type.
    pub fn value(&mut self, datatype: u16) -> Result<Value> {
        match datatype {
            dt::STR => Ok(Value::Str(self.string()?)),
            dt::INT128 | dt::UINT128 => {
                let lo = self.u64()? as i64;
                let hi = self.u64()? as i64;
                Ok(Value::Array(vec![lo, hi]))
            }
            t if t & dt::ARRAY != 0 && t != dt::STR => {
                let base = t & !dt::ARRAY;
                let n = self.u32()? as usize;
                if n > self.remaining() {
                    return Err(Error::Protocol(format!("array of {n} items does not fit")));
                }
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    items.push(self.int(base)?);
                }
                Ok(Value::Array(items))
            }
            t => Ok(Value::Int(self.int(t)?)),
        }
    }
}

/// Width in bytes of a scalar integer data type.
pub fn int_width(datatype: u16) -> Option<usize> {
    match datatype {
        dt::INT8 | dt::UINT8 => Some(1),
        dt::INT16 | dt::UINT16 => Some(2),
        dt::INT32 | dt::UINT32 => Some(4),
        dt::INT64 | dt::UINT64 => Some(8),
        _ => None,
    }
}

pub fn is_signed(datatype: u16) -> bool {
    matches!(datatype, dt::INT8 | dt::INT16 | dt::INT32 | dt::INT64)
}

#[derive(Default)]
pub struct Writer {
    pub buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.buf.push(v);
        self
    }

    pub fn u16(&mut self, v: u16) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    pub fn string(&mut self, s: &str) -> &mut Self {
        if s.is_empty() {
            return self.u8(0);
        }
        let units: Vec<u16> = s.encode_utf16().take(254).collect();
        self.u8(units.len() as u8 + 1);
        for u in units {
            self.u16(u);
        }
        self.u16(0)
    }

    pub fn u16_array(&mut self, items: &[u16]) -> &mut Self {
        self.u32(items.len() as u32);
        for &i in items {
            self.u16(i);
        }
        self
    }

    fn int(&mut self, datatype: u16, v: i64) -> Result<()> {
        match int_width(datatype) {
            Some(1) => self.u8(v as u8),
            Some(2) => self.u16(v as u16),
            Some(4) => self.u32(v as u32),
            Some(8) => self.u64(v as u64),
            _ => {
                return Err(Error::Protocol(format!(
                    "unsupported data type 0x{datatype:04X}"
                )));
            }
        };
        Ok(())
    }

    pub fn value(&mut self, datatype: u16, v: &Value) -> Result<&mut Self> {
        match (datatype, v) {
            (dt::STR, Value::Str(s)) => {
                self.string(s);
            }
            (dt::INT128 | dt::UINT128, Value::Array(a)) if a.len() == 2 => {
                self.u64(a[0] as u64);
                self.u64(a[1] as u64);
            }
            (t, Value::Array(a)) if t & dt::ARRAY != 0 && t != dt::STR => {
                self.u32(a.len() as u32);
                for &i in a {
                    self.int(t & !dt::ARRAY, i)?;
                }
            }
            (t, Value::Int(i)) => self.int(t, *i)?,
            (t, v) => {
                return Err(Error::Protocol(format!(
                    "value {v:?} does not match data type 0x{t:04X}"
                )));
            }
        }
        Ok(self)
    }
}

/// Encode a single integer of the given type.
pub fn encode_int(datatype: u16, v: i64) -> Result<Vec<u8>> {
    let mut w = Writer::new();
    w.value(datatype, &Value::Int(v))?;
    Ok(w.buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_round_trip() {
        let mut w = Writer::new();
        w.string("ILCE-6100").string("");
        let mut r = Reader::new(&w.buf);
        assert_eq!(r.string().unwrap(), "ILCE-6100");
        assert_eq!(r.string().unwrap(), "");
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn signed_values_are_sign_extended() {
        assert_eq!(
            Reader::new(&[0xFF]).value(dt::INT8).unwrap(),
            Value::Int(-1)
        );
        assert_eq!(
            Reader::new(&[0xFF]).value(dt::UINT8).unwrap(),
            Value::Int(255)
        );
        assert_eq!(
            Reader::new(&[0xD4, 0xFE]).value(dt::INT16).unwrap(),
            Value::Int(-300)
        );
        assert_eq!(encode_int(dt::INT16, -300).unwrap(), vec![0xD4, 0xFE]);
    }

    #[test]
    fn truncated_input_is_an_error() {
        assert!(Reader::new(&[1, 2, 3]).u32().is_err());
        assert!(Reader::new(&[5, 0x41, 0]).string().is_err());
    }
}
