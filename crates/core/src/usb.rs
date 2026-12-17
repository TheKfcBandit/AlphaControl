//! PTP over raw USB bulk endpoints (Linux and macOS, or Windows with a
//! WinUSB driver bound to the camera).

use std::time::Duration;

use log::debug;
use nusb::transfer::{Buffer, Bulk, In, Out};
use nusb::{Endpoint, MaybeFuture};

use crate::error::{Error, Result};
use crate::ptp::{self, DataPhase, Response, Transport, rc};

pub const SONY_VENDOR_ID: u16 = 0x054C;
const CLASS_STILL_IMAGE: u8 = 0x06;

const CONTAINER_COMMAND: u16 = 1;
const CONTAINER_DATA: u16 = 2;
const CONTAINER_RESPONSE: u16 = 3;
const HEADER_LEN: usize = 12;

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct UsbCamera {
    /// Stable for as long as the camera stays plugged in.
    pub id: String,
    pub name: String,
    pub product_id: u16,
}

fn transport_error(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Transport(format!("{what}: {e}"))
}

fn device_id(d: &nusb::DeviceInfo) -> String {
    format!(
        "usb:{:04x}:{:04x}:{:?}",
        d.vendor_id(),
        d.product_id(),
        d.id()
    )
}

/// Sony devices that look like cameras.
pub fn list() -> Result<Vec<UsbCamera>> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| transport_error("could not list USB devices", e))?;
    Ok(devices
        .filter(|d| d.vendor_id() == SONY_VENDOR_ID)
        .filter(|d| {
            // Where the system tells us the interfaces, insist on a still
            // image one; otherwise find out when opening.
            let mut interfaces = d.interfaces().peekable();
            interfaces.peek().is_none() || interfaces.any(|i| i.class() == CLASS_STILL_IMAGE)
        })
        .map(|d| UsbCamera {
            id: device_id(&d),
            name: d.product_string().unwrap_or("Sony camera").to_string(),
            product_id: d.product_id(),
        })
        .collect())
}

/// What the operating system says about every Sony USB device, whether or
/// not it looks like a camera we can use. For diagnosis.
pub fn describe_sony_devices() -> Result<Vec<String>> {
    let devices = nusb::list_devices()
        .wait()
        .map_err(|e| transport_error("could not list USB devices", e))?;
    Ok(devices
        .filter(|d| d.vendor_id() == SONY_VENDOR_ID)
        .map(|d| {
            let interfaces: Vec<String> = d
                .interfaces()
                .map(|i| {
                    format!(
                        "{:02x}/{:02x}/{:02x}",
                        i.class(),
                        i.subclass(),
                        i.protocol()
                    )
                })
                .collect();
            #[cfg(windows)]
            let driver = d.driver().unwrap_or("none").to_string();
            #[cfg(not(windows))]
            let driver = "n/a".to_string();
            format!(
                "{:04x}:{:04x} \"{}\" class {:02x}, interfaces [{}], driver {}",
                d.vendor_id(),
                d.product_id(),
                d.product_string().unwrap_or("?"),
                d.class(),
                interfaces.join(", "),
                driver
            )
        })
        .collect())
}

pub struct UsbTransport {
    ep_in: Endpoint<Bulk, In>,
    ep_out: Endpoint<Bulk, Out>,
    // Keeps the interface claimed for as long as the endpoints live.
    _interface: nusb::Interface,
    name: String,
    transaction: u32,
    /// Bytes received but not yet consumed as a container.
    pending: Vec<u8>,
    read_size: usize,
}

struct Container {
    kind: u16,
    code: u16,
    payload: Vec<u8>,
}

impl UsbTransport {
    pub fn open(id: &str) -> Result<Self> {
        let info = nusb::list_devices()
            .wait()
            .map_err(|e| transport_error("could not list USB devices", e))?
            .find(|d| device_id(d) == id)
            .ok_or(Error::NoDevice)?;
        let name = info.product_string().unwrap_or("Sony camera").to_string();
        let device = info.open().wait().map_err(|e| {
            transport_error(
                "could not open the camera (is another program such as Imaging Edge or a photo importer using it?)",
                e,
            )
        })?;

        let config = device
            .active_configuration()
            .map_err(|e| transport_error("could not read the USB configuration", e))?;
        let mut found = None;
        for interface in config.interfaces() {
            let alt = interface.first_alt_setting();
            if alt.class() != CLASS_STILL_IMAGE {
                continue;
            }
            let mut bulk_in = None;
            let mut bulk_out = None;
            for ep in alt.endpoints() {
                if ep.transfer_type() != nusb::descriptors::TransferType::Bulk {
                    continue;
                }
                match ep.direction() {
                    nusb::transfer::Direction::In => {
                        bulk_in = Some((ep.address(), ep.max_packet_size()))
                    }
                    nusb::transfer::Direction::Out => bulk_out = Some(ep.address()),
                }
            }
            if let (Some(i), Some(o)) = (bulk_in, bulk_out) {
                found = Some((interface.interface_number(), i, o));
                break;
            }
        }
        let Some((number, (in_addr, max_packet), out_addr)) = found else {
            return Err(Error::WrongMode(format!(
                "{name} does not present a camera-control interface. Set MENU > Setup > USB Connection to \"PC Remote\" on the camera."
            )));
        };

        let interface = device.claim_interface(number).wait().map_err(|e| {
            transport_error(
                "could not take control of the camera (close Imaging Edge and any photo importer, then reconnect)",
                e,
            )
        })?;
        let ep_in = interface
            .endpoint::<Bulk, In>(in_addr)
            .map_err(|e| transport_error("could not open the camera's input channel", e))?;
        let ep_out = interface
            .endpoint::<Bulk, Out>(out_addr)
            .map_err(|e| transport_error("could not open the camera's output channel", e))?;

        let max_packet = max_packet.max(64);
        let mut transport = Self {
            ep_in,
            ep_out,
            _interface: interface,
            name,
            transaction: 0,
            pending: Vec::new(),
            // A multiple of the packet size, as bulk reads must be.
            read_size: max_packet * (65536 / max_packet).max(1),
        };
        transport.open_session()?;
        Ok(transport)
    }

    fn open_session(&mut self) -> Result<()> {
        const SESSION_ID: u32 = 1;
        self.transaction = 0;
        let resp = self.transact(ptp::op::OPEN_SESSION, &[SESSION_ID], DataPhase::None)?;
        match resp.code {
            rc::OK => Ok(()),
            // Left open by a program that did not shut down cleanly: restart it.
            rc::SESSION_ALREADY_OPEN => {
                debug!("session was already open, reopening");
                let _ = self.transact(ptp::op::CLOSE_SESSION, &[], DataPhase::None);
                self.transaction = 0;
                let again = self.transact(ptp::op::OPEN_SESSION, &[SESSION_ID], DataPhase::None)?;
                if again.code == rc::OK || again.code == rc::SESSION_ALREADY_OPEN {
                    Ok(())
                } else {
                    Err(Error::Response {
                        operation: "OpenSession".into(),
                        code: again.code,
                    })
                }
            }
            code => Err(Error::Response {
                operation: "OpenSession".into(),
                code,
            }),
        }
    }

    fn write(&mut self, bytes: Vec<u8>) -> Result<()> {
        let needs_zero_packet =
            !bytes.is_empty() && bytes.len().is_multiple_of(self.ep_out.max_packet_size());
        let done = self.ep_out.transfer_blocking(Buffer::from(bytes), TIMEOUT);
        done.status
            .map_err(|e| transport_error("sending to the camera failed", e))?;
        if needs_zero_packet {
            // Tells the camera the transfer is over when it ends exactly on
            // a packet boundary.
            let done = self
                .ep_out
                .transfer_blocking(Buffer::from(Vec::<u8>::new()), TIMEOUT);
            done.status
                .map_err(|e| transport_error("sending to the camera failed", e))?;
        }
        Ok(())
    }

    fn read_more(&mut self) -> Result<usize> {
        let done = self
            .ep_in
            .transfer_blocking(Buffer::new(self.read_size), TIMEOUT);
        done.status
            .map_err(|e| transport_error("reading from the camera failed", e))?;
        let got = &done.buffer[..done.actual_len];
        self.pending.extend_from_slice(got);
        Ok(got.len())
    }

    fn read_container(&mut self) -> Result<Container> {
        let mut empty_reads = 0;
        let mut fill = |t: &mut Self, want: usize| -> Result<()> {
            while t.pending.len() < want {
                if t.read_more()? == 0 {
                    // Zero-length packets separate transfers; a run of them
                    // means the camera has stopped talking.
                    empty_reads += 1;
                    if empty_reads > 8 {
                        return Err(Error::Transport("the camera stopped answering".into()));
                    }
                }
            }
            Ok(())
        };
        fill(self, HEADER_LEN)?;
        let header = &self.pending[..HEADER_LEN];
        let length = u32::from_le_bytes(header[0..4].try_into().unwrap()) as usize;
        let kind = u16::from_le_bytes(header[4..6].try_into().unwrap());
        let code = u16::from_le_bytes(header[6..8].try_into().unwrap());
        if length < HEADER_LEN {
            self.pending.clear();
            return Err(Error::Protocol(format!(
                "container of impossible length {length}"
            )));
        }
        fill(self, length)?;
        let payload = self.pending[HEADER_LEN..length].to_vec();
        self.pending.drain(..length);
        Ok(Container {
            kind,
            code,
            payload,
        })
    }
}

fn container(kind: u16, code: u16, transaction: u32, payload_len: usize) -> Vec<u8> {
    let mut c = Vec::with_capacity(HEADER_LEN + payload_len);
    c.extend_from_slice(&((HEADER_LEN + payload_len) as u32).to_le_bytes());
    c.extend_from_slice(&kind.to_le_bytes());
    c.extend_from_slice(&code.to_le_bytes());
    c.extend_from_slice(&transaction.to_le_bytes());
    c
}

impl Transport for UsbTransport {
    fn transact(&mut self, opcode: u16, params: &[u32], data: DataPhase<'_>) -> Result<Response> {
        let transaction = self.transaction;
        self.transaction = self.transaction.wrapping_add(1);
        // Anything still queued belongs to an operation that was abandoned.
        self.pending.clear();

        let mut command = container(CONTAINER_COMMAND, opcode, transaction, params.len() * 4);
        for p in params {
            command.extend_from_slice(&p.to_le_bytes());
        }
        self.write(command)?;

        if let DataPhase::Out(payload) = data {
            let mut out = container(CONTAINER_DATA, opcode, transaction, payload.len());
            out.extend_from_slice(payload);
            self.write(out)?;
        }

        let mut response = Response::default();
        loop {
            let c = self.read_container()?;
            match c.kind {
                CONTAINER_DATA => response.data = c.payload,
                CONTAINER_RESPONSE => {
                    response.code = c.code;
                    response.params = c
                        .payload
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| u32::from_le_bytes(*b))
                        .collect();
                    return Ok(response);
                }
                other => debug!("ignoring container of type {other}"),
            }
        }
    }

    fn describe(&self) -> String {
        format!("{} over USB", self.name)
    }
}

impl Drop for UsbTransport {
    fn drop(&mut self) {
        let _ = self.transact(ptp::op::CLOSE_SESSION, &[], DataPhase::None);
    }
}
