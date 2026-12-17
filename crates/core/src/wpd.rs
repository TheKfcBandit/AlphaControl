//! PTP through Windows Portable Devices.
//!
//! Windows binds its own MTP driver to a camera in PC Remote mode. Rather
//! than replace that driver (which would break Sony's own software), we hand
//! our PTP operations to it through the WPD "MTP extension" commands. The
//! driver owns the PTP session and transaction numbers; we supply the
//! operation code, its parameters and the data phase.

use std::sync::OnceLock;

use windows::Win32::Devices::PortableDevices::{
    IPortableDevice, IPortableDeviceManager, IPortableDevicePropVariantCollection,
    IPortableDeviceValues, PortableDeviceFTM, PortableDeviceManager,
    PortableDevicePropVariantCollection, PortableDeviceValues, WPD_CLIENT_MAJOR_VERSION,
    WPD_CLIENT_MINOR_VERSION, WPD_CLIENT_NAME, WPD_CLIENT_REVISION,
    WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER, WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ,
    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE,
    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE, WPD_COMMAND_MTP_EXT_READ_DATA,
    WPD_COMMAND_MTP_EXT_WRITE_DATA, WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
    WPD_PROPERTY_COMMON_COMMAND_ID, WPD_PROPERTY_COMMON_HRESULT,
    WPD_PROPERTY_MTP_EXT_OPERATION_CODE, WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
    WPD_PROPERTY_MTP_EXT_RESPONSE_CODE, WPD_PROPERTY_MTP_EXT_RESPONSE_PARAMS,
    WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, WPD_PROPERTY_MTP_EXT_TRANSFER_DATA,
    WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ,
    WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE,
    WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_WRITTEN, WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE,
};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage, CoTaskMemFree,
};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR};

use crate::error::{Error, Result};
use crate::ptp::{DataPhase, Response, Transport};

const ID_PREFIX: &str = "wpd:";
/// Sony's USB vendor id as it appears in a Windows device path.
const SONY_DEVICE_PATH_MARKER: &str = "vid_054c";
/// Largest piece of a data phase we ask the driver for at once.
const READ_CHUNK: u32 = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct WpdCamera {
    pub id: String,
    pub name: String,
}

fn wpd_error(what: &str, e: windows::core::Error) -> Error {
    Error::Transport(format!("{what}: {} ({:#010X})", e.message(), e.code().0))
}

/// Make sure the process has a multithreaded COM apartment that outlives any
/// one thread, so the device can be opened on one thread and used on another.
fn ensure_com() -> Result<()> {
    static MTA: OnceLock<std::result::Result<(), String>> = OnceLock::new();
    MTA.get_or_init(|| unsafe {
        CoIncrementMTAUsage()
            .map(|_cookie| ())
            .map_err(|e| e.message())
    })
    .clone()
    .map_err(|e| Error::Transport(format!("could not start COM: {e}")))
}

fn create<T: Interface>(class: &GUID) -> Result<T> {
    unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| wpd_error("Windows Portable Devices is not available", e))
}

/// Take ownership of a COM-allocated string.
unsafe fn take_string(s: PWSTR) -> String {
    unsafe {
        if s.is_null() {
            return String::new();
        }
        let text = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as *const _));
        text
    }
}

fn friendly_name(manager: &IPortableDeviceManager, id: PCWSTR) -> Option<String> {
    type Getter =
        unsafe fn(&IPortableDeviceManager, PCWSTR, PWSTR, *mut u32) -> windows::core::Result<()>;
    let read = |get: Getter| -> Option<String> {
        unsafe {
            let mut len = 0u32;
            get(manager, id, PWSTR::null(), &mut len).ok()?;
            if len == 0 {
                return None;
            }
            let mut buf = vec![0u16; len as usize];
            get(manager, id, PWSTR(buf.as_mut_ptr()), &mut len).ok()?;
            let text = String::from_utf16_lossy(&buf);
            let text = text.trim_end_matches('\0').trim().to_string();
            (!text.is_empty()).then_some(text)
        }
    };
    read(|m, id, out, len| unsafe { m.GetDeviceFriendlyName(id, out, len) })
        .or_else(|| read(|m, id, out, len| unsafe { m.GetDeviceDescription(id, out, len) }))
}

/// Sony devices Windows currently exposes as portable devices.
pub fn list() -> Result<Vec<WpdCamera>> {
    Ok(list_all()?
        .into_iter()
        .filter(|d| d.id.to_lowercase().contains(SONY_DEVICE_PATH_MARKER))
        .collect())
}

/// Every portable device Windows knows, Sony or not. For diagnosis.
pub fn list_all() -> Result<Vec<WpdCamera>> {
    ensure_com()?;
    let manager: IPortableDeviceManager = create(&PortableDeviceManager)?;
    unsafe {
        // Picks up cameras plugged in since the manager last looked.
        let _ = manager.RefreshDeviceList();
        let mut count = 0u32;
        manager
            .GetDevices(std::ptr::null_mut(), &mut count)
            .map_err(|e| wpd_error("could not list portable devices", e))?;
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut ids = vec![PWSTR::null(); count as usize];
        manager
            .GetDevices(ids.as_mut_ptr(), &mut count)
            .map_err(|e| wpd_error("could not list portable devices", e))?;

        let mut cameras = Vec::new();
        for &id in ids.iter().take(count as usize) {
            if id.is_null() {
                continue;
            }
            let path = id.to_string().unwrap_or_default();
            cameras.push(WpdCamera {
                name: friendly_name(&manager, PCWSTR(id.0)).unwrap_or_else(|| "Sony camera".into()),
                id: format!("{ID_PREFIX}{path}"),
            });
            CoTaskMemFree(Some(id.0 as *const _));
        }
        Ok(cameras)
    }
}

pub struct WpdTransport {
    device: IPortableDevice,
    name: String,
}

// The device object is created from the free-threaded class inside the
// process-wide multithreaded apartment, so it may move between threads. It
// is only ever used by one thread at a time (`transact` takes `&mut self`).
unsafe impl Send for WpdTransport {}

struct Reply {
    values: IPortableDeviceValues,
}

impl Reply {
    fn u32(&self, key: &PROPERTYKEY) -> Option<u32> {
        unsafe { self.values.GetUnsignedIntegerValue(key).ok() }
    }

    fn context(&self) -> Result<HSTRING> {
        unsafe {
            let raw = self
                .values
                .GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT)
                .map_err(|e| wpd_error("the driver did not start the data transfer", e))?;
            Ok(HSTRING::from(take_string(raw)))
        }
    }

    fn response(&self, data: Vec<u8>) -> Result<Response> {
        let code = self
            .u32(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE)
            .ok_or_else(|| Error::Transport("the driver returned no response code".into()))?
            as u16;
        let mut params = Vec::new();
        unsafe {
            if let Ok(list) = self
                .values
                .GetIPortableDevicePropVariantCollectionValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_PARAMS)
            {
                let mut count = 0u32;
                if list.GetCount(&mut count as *mut u32 as *const u32).is_ok() {
                    for i in 0..count {
                        let mut value = PROPVARIANT::default();
                        if list
                            .GetAt(i, &mut value as *mut PROPVARIANT as *const PROPVARIANT)
                            .is_ok()
                        {
                            params.push(u32::try_from(&value).unwrap_or(0));
                        }
                    }
                }
            }
        }
        Ok(Response { code, params, data })
    }
}

impl WpdTransport {
    pub fn open(id: &str) -> Result<Self> {
        ensure_com()?;
        let path = id.strip_prefix(ID_PREFIX).unwrap_or(id);
        let device: IPortableDevice = create(&PortableDeviceFTM)?;
        let client: IPortableDeviceValues = create(&PortableDeviceValues)?;
        unsafe {
            let set = |r: windows::core::Result<()>| {
                r.map_err(|e| wpd_error("could not describe AlphaControl to Windows", e))
            };
            set(client.SetStringValue(&WPD_CLIENT_NAME, &HSTRING::from("AlphaControl")))?;
            set(client.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 0))?;
            set(client.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 1))?;
            set(client.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0))?;
            device
                .Open(&HSTRING::from(path), &client)
                .map_err(|e| wpd_error("could not open the camera", e))?;
        }
        let wide_path = HSTRING::from(path);
        let name = create::<IPortableDeviceManager>(&PortableDeviceManager)
            .ok()
            .and_then(|manager| friendly_name(&manager, PCWSTR(wide_path.as_ptr())))
            .unwrap_or_else(|| "Sony camera".into());
        Ok(Self { device, name })
    }

    /// An empty command of the given kind.
    fn command(&self, key: &PROPERTYKEY) -> Result<IPortableDeviceValues> {
        let values: IPortableDeviceValues = create(&PortableDeviceValues)?;
        unsafe {
            values
                .SetGuidValue(&WPD_PROPERTY_COMMON_COMMAND_CATEGORY, &key.fmtid)
                .and_then(|_| {
                    values.SetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID, key.pid)
                })
                .map_err(|e| wpd_error("could not build a driver command", e))?;
        }
        Ok(values)
    }

    fn send(&self, command: &IPortableDeviceValues) -> Result<Reply> {
        unsafe {
            let values = self
                .device
                .SendCommand(0, command)
                .map_err(|e| wpd_error("the camera did not accept the command", e))?;
            // SendCommand succeeding only means the driver got the command;
            // how it went is reported inside the results.
            if let Ok(status) = values.GetErrorValue(&WPD_PROPERTY_COMMON_HRESULT) {
                status
                    .ok()
                    .map_err(|e| wpd_error("the camera driver reported an error", e))?;
            }
            Ok(Reply { values })
        }
    }

    fn start(
        &self,
        key: &PROPERTYKEY,
        opcode: u16,
        params: &[u32],
    ) -> Result<IPortableDeviceValues> {
        let command = self.command(key)?;
        let list: IPortableDevicePropVariantCollection =
            create(&PortableDevicePropVariantCollection)?;
        unsafe {
            for &p in params {
                list.Add(&PROPVARIANT::from(p))
                    .map_err(|e| wpd_error("could not build a driver command", e))?;
            }
            command
                .SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, opcode as u32)
                .and_then(|_| {
                    command.SetIPortableDevicePropVariantCollectionValue(
                        &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
                        &list,
                    )
                })
                .map_err(|e| wpd_error("could not build a driver command", e))?;
        }
        Ok(command)
    }

    fn with_context(&self, key: &PROPERTYKEY, context: &HSTRING) -> Result<IPortableDeviceValues> {
        let command = self.command(key)?;
        unsafe {
            command
                .SetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT, context)
                .map_err(|e| wpd_error("could not build a driver command", e))?;
        }
        Ok(command)
    }

    fn finish(&self, context: &HSTRING, data: Vec<u8>) -> Result<Response> {
        let end = self.with_context(&WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER, context)?;
        self.send(&end)?.response(data)
    }

    fn read_data(&self, opcode: u16, params: &[u32]) -> Result<Response> {
        let start = self.start(
            &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ,
            opcode,
            params,
        )?;
        let reply = self.send(&start)?;
        let context = reply.context()?;
        // Documented as 32-bit; accept 64-bit too rather than mistake a
        // type mismatch for "no data".
        let total = match reply.u32(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE) {
            Some(n) => n,
            None => unsafe {
                reply
                    .values
                    .GetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE)
                    .map(|n| n.min(u32::MAX as u64) as u32)
                    .unwrap_or(0)
            },
        };

        let mut data = Vec::with_capacity(total as usize);
        while (data.len() as u32) < total {
            let want = (total - data.len() as u32).min(READ_CHUNK);
            let scratch = vec![0u8; want as usize];
            let read = self.with_context(&WPD_COMMAND_MTP_EXT_READ_DATA, &context)?;
            let got = unsafe {
                read.SetUnsignedIntegerValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ,
                    want,
                )
                .and_then(|_| read.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &scratch))
                .map_err(|e| wpd_error("could not build a driver command", e))?;
                let chunk = match self.send(&read) {
                    Ok(chunk) => chunk,
                    Err(e) => {
                        // Close the transfer so the driver is not left
                        // waiting, then report the original failure.
                        let _ = self.finish(&context, Vec::new());
                        return Err(e);
                    }
                };
                let mut ptr = std::ptr::null_mut::<u8>();
                let mut len = 0u32;
                chunk
                    .values
                    .GetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, &mut ptr, &mut len)
                    .map_err(|e| wpd_error("the driver returned no data", e))?;
                if !ptr.is_null() {
                    data.extend_from_slice(std::slice::from_raw_parts(ptr, len as usize));
                    CoTaskMemFree(Some(ptr as *const _));
                }
                len
            };
            if got == 0 {
                break; // the camera sent less than it announced
            }
        }
        self.finish(&context, data)
    }

    fn write_data(&self, opcode: u16, params: &[u32], data: &[u8]) -> Result<Response> {
        let start = self.start(
            &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE,
            opcode,
            params,
        )?;
        unsafe {
            start
                .SetUnsignedLargeIntegerValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE,
                    data.len() as u64,
                )
                .map_err(|e| wpd_error("could not build a driver command", e))?;
        }
        let context = self.send(&start)?.context()?;

        if !data.is_empty() {
            let write = self.with_context(&WPD_COMMAND_MTP_EXT_WRITE_DATA, &context)?;
            unsafe {
                write
                    .SetUnsignedIntegerValue(
                        &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE,
                        data.len() as u32,
                    )
                    .and_then(|_| write.SetBufferValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, data))
                    .map_err(|e| wpd_error("could not build a driver command", e))?;
            }
            let written = match self.send(&write) {
                Ok(reply) => reply
                    .u32(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_WRITTEN)
                    .unwrap_or(data.len() as u32),
                Err(e) => {
                    let _ = self.finish(&context, Vec::new());
                    return Err(e);
                }
            };
            if written as usize != data.len() {
                let _ = self.finish(&context, Vec::new());
                return Err(Error::Transport(format!(
                    "the camera took {written} of {} bytes",
                    data.len()
                )));
            }
        }
        self.finish(&context, Vec::new())
    }
}

impl Transport for WpdTransport {
    fn transact(&mut self, opcode: u16, params: &[u32], data: DataPhase<'_>) -> Result<Response> {
        match data {
            DataPhase::None => {
                let command = self.start(
                    &WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE,
                    opcode,
                    params,
                )?;
                self.send(&command)?.response(Vec::new())
            }
            DataPhase::In => self.read_data(opcode, params),
            DataPhase::Out(bytes) => self.write_data(opcode, params, bytes),
        }
    }

    fn describe(&self) -> String {
        format!("{} via Windows camera driver", self.name)
    }
}

impl Drop for WpdTransport {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.Close();
        }
    }
}
