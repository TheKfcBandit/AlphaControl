//! The transport-independent part of PTP: operations, responses and the
//! standard datasets AlphaControl needs.

use crate::codec::Reader;
use crate::error::{Error, Result};

pub mod op {
    pub const GET_DEVICE_INFO: u16 = 0x1001;
    pub const OPEN_SESSION: u16 = 0x1002;
    pub const CLOSE_SESSION: u16 = 0x1003;
    pub const GET_OBJECT_INFO: u16 = 0x1008;
    pub const GET_OBJECT: u16 = 0x1009;
}

pub mod rc {
    pub const OK: u16 = 0x2001;
    pub const SESSION_ALREADY_OPEN: u16 = 0x201E;
}

pub fn response_name(code: u16) -> &'static str {
    match code {
        0x2001 => "OK",
        0x2002 => "general error",
        0x2003 => "session not open",
        0x2004 => "invalid transaction ID",
        0x2005 => "operation not supported",
        0x2006 => "parameter not supported",
        0x2007 => "incomplete transfer",
        0x2008 => "invalid storage ID",
        0x2009 => "invalid object handle",
        0x200A => "device property not supported",
        0x200B => "invalid object format code",
        0x200F => "access denied",
        0x2013 => "store not available",
        0x2019 => "device busy",
        0x201B => "invalid device property format",
        0x201C => "invalid device property value",
        0x201D => "invalid parameter",
        0x201E => "session already open",
        0x201F => "transaction cancelled",
        0xA101 => "authentication failed",
        0xA105 => "temporary storage full",
        0xA106 => "camera status error",
        _ => "unknown response",
    }
}

/// What travels in the data phase of an operation, if anything.
#[derive(Clone, Copy, Debug)]
pub enum DataPhase<'a> {
    None,
    /// The camera sends data to us.
    In,
    /// We send data to the camera.
    Out(&'a [u8]),
}

#[derive(Clone, Debug, Default)]
pub struct Response {
    pub code: u16,
    pub params: Vec<u32>,
    pub data: Vec<u8>,
}

/// A link that can run one PTP operation at a time. Session handling and
/// transaction numbering are the transport's business.
pub trait Transport: Send {
    fn transact(&mut self, opcode: u16, params: &[u32], data: DataPhase<'_>) -> Result<Response>;

    /// Human-readable description of the link, for logs and the UI.
    fn describe(&self) -> String;
}

/// Run an operation and turn any response other than OK into an error.
pub fn expect_ok(
    t: &mut dyn Transport,
    name: &str,
    opcode: u16,
    params: &[u32],
    data: DataPhase<'_>,
) -> Result<Response> {
    let resp = t.transact(opcode, params, data)?;
    if resp.code != rc::OK {
        return Err(Error::Response {
            operation: name.to_string(),
            code: resp.code,
        });
    }
    Ok(resp)
}

#[derive(Clone, Debug, Default)]
pub struct DeviceInfo {
    pub standard_version: u16,
    pub vendor_extension_id: u32,
    pub vendor_extension_version: u16,
    pub vendor_extension_desc: String,
    pub functional_mode: u16,
    pub operations: Vec<u16>,
    pub events: Vec<u16>,
    pub properties: Vec<u16>,
    pub capture_formats: Vec<u16>,
    pub image_formats: Vec<u16>,
    pub manufacturer: String,
    pub model: String,
    pub device_version: String,
    pub serial_number: String,
}

impl DeviceInfo {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        Ok(Self {
            standard_version: r.u16()?,
            vendor_extension_id: r.u32()?,
            vendor_extension_version: r.u16()?,
            vendor_extension_desc: r.string()?,
            functional_mode: r.u16()?,
            operations: r.u16_array()?,
            events: r.u16_array()?,
            properties: r.u16_array()?,
            capture_formats: r.u16_array()?,
            image_formats: r.u16_array()?,
            manufacturer: r.string()?,
            model: r.string()?,
            // Some devices cut the dataset short; the last two are optional.
            device_version: r.string().unwrap_or_default(),
            serial_number: r.string().unwrap_or_default(),
        })
    }

    pub fn supports(&self, opcode: u16) -> bool {
        self.operations.contains(&opcode)
    }
}

#[derive(Clone, Debug, Default)]
pub struct ObjectInfo {
    pub format: u16,
    pub compressed_size: u32,
    pub filename: String,
}

impl ObjectInfo {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        r.skip(4)?; // storage id
        let format = r.u16()?;
        r.skip(2)?; // protection status
        let compressed_size = r.u32()?;
        // thumb format, thumb size, thumb w/h, image w/h, bit depth, parent,
        // association type and description, sequence number
        r.skip(2 + 4 * 4 + 4 * 2 + 4 + 2 + 4 + 4)?;
        let filename = r.string()?;
        Ok(Self {
            format,
            compressed_size,
            filename,
        })
    }
}
