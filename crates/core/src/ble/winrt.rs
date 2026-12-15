//! The Bluetooth link on Windows, through the system's own Bluetooth LE
//! stack (WinRT). Nothing has to be installed.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::GUID;
use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher,
    BluetoothLEScanningMode,
};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue,
    GattCommunicationStatus, GattDeviceService, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::{
    BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice,
};
use windows::Devices::Enumeration::{
    DeviceInformationCustomPairing, DevicePairingKinds, DevicePairingProtectionLevel,
    DevicePairingRequestedEventArgs, DevicePairingResultStatus,
};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};

use super::{
    parse_advert, refused, Found, Link, COMMAND_UUID, ERROR_REMOTE_REFUSED, SERVICE_UUID,
    SONY_COMPANY_ID, STATUS_UUID,
};
use crate::{Error, Result};

fn bt_error(what: &str, e: windows::core::Error) -> Error {
    Error::Transport(format!(
        "Bluetooth: {what}: {} ({:#010X})",
        e.message(),
        e.code().0
    ))
}

fn bytes_of(buffer: &IBuffer) -> windows::core::Result<Vec<u8>> {
    let reader = DataReader::FromBuffer(buffer)?;
    let mut bytes = vec![0u8; reader.UnconsumedBufferLength()? as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

fn buffer_of(bytes: &[u8]) -> windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

pub fn scan(seconds: u32) -> Result<Vec<Found>> {
    let found: Arc<Mutex<Vec<Found>>> = Arc::default();
    let watcher =
        BluetoothLEAdvertisementWatcher::new().map_err(|e| bt_error("no Bluetooth radio", e))?;
    watcher
        .SetScanningMode(BluetoothLEScanningMode::Active)
        .map_err(|e| bt_error("scan setup", e))?;

    let sink = found.clone();
    let handler = TypedEventHandler::<
        BluetoothLEAdvertisementWatcher,
        BluetoothLEAdvertisementReceivedEventArgs,
    >::new(move |_, args| {
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        let address = args.BluetoothAddress()?;
        let advertisement = args.Advertisement()?;
        let name = advertisement.LocalName()?.to_string();
        let mut advert = None;
        for item in advertisement.ManufacturerData()? {
            if item.CompanyId()? == SONY_COMPANY_ID {
                advert = parse_advert(&bytes_of(&item.Data()?)?);
            }
        }
        let mut list = sink.lock().unwrap();
        match (list.iter_mut().find(|f| f.address == address), advert) {
            // A scan response carries the name but not Sony's data.
            (Some(known), advert) => {
                if !name.is_empty() {
                    known.name = name;
                }
                if let Some(advert) = advert {
                    known.advert = advert;
                }
            }
            (None, Some(advert)) => list.push(Found {
                address,
                name,
                advert,
            }),
            (None, None) => {}
        }
        Ok(())
    });
    watcher
        .Received(&handler)
        .map_err(|e| bt_error("scan setup", e))?;
    watcher
        .Start()
        .map_err(|e| bt_error("could not start scanning (is Bluetooth switched on?)", e))?;
    std::thread::sleep(Duration::from_secs(seconds.clamp(1, 30) as u64));
    let _ = watcher.Stop();

    let mut list = found.lock().unwrap().clone();
    for camera in &mut list {
        if camera.name.is_empty() {
            camera.name = format!("Sony camera {}", super::format_address(camera.address));
        }
    }
    Ok(list)
}

fn device(address: u64) -> Result<BluetoothLEDevice> {
    BluetoothLEDevice::FromBluetoothAddressAsync(address)
        .and_then(|op| op.get())
        .map_err(|e| {
            bt_error(
                "the camera was not found (is it on, and is Bluetooth on in its menu?)",
                e,
            )
        })
}

/// Pair as a "just works" device. The camera shows its own confirmation.
fn pair(device: &BluetoothLEDevice) -> Result<()> {
    let pairing = device
        .DeviceInformation()
        .and_then(|info| info.Pairing())
        .map_err(|e| bt_error("pairing", e))?;
    if pairing.IsPaired().unwrap_or(false) {
        return Ok(());
    }
    let custom = pairing.Custom().map_err(|e| bt_error("pairing", e))?;
    let handler = TypedEventHandler::<
        DeviceInformationCustomPairing,
        DevicePairingRequestedEventArgs,
    >::new(|_, args| {
        if let Some(args) = args.as_ref() {
            args.Accept()?;
        }
        Ok(())
    });
    let token = custom
        .PairingRequested(&handler)
        .map_err(|e| bt_error("pairing", e))?;
    let result = custom
        .PairWithProtectionLevelAsync(
            DevicePairingKinds::ConfirmOnly,
            DevicePairingProtectionLevel::Encryption,
        )
        .and_then(|op| op.get());
    let _ = custom.RemovePairingRequested(token);
    let status = result
        .and_then(|r| r.Status())
        .map_err(|e| bt_error("pairing", e))?;
    if status == DevicePairingResultStatus::Paired
        || status == DevicePairingResultStatus::AlreadyPaired
    {
        Ok(())
    } else {
        Err(Error::Unsupported(format!(
            "Pairing did not complete (Windows reported status {}). Open MENU \u{203a} Network \
             \u{203a} Bluetooth Settings \u{203a} Pairing on the camera, keep that screen open, \
             and try again.",
            status.0
        )))
    }
}

fn characteristic(service: &GattDeviceService, uuid: u128) -> Result<GattCharacteristic> {
    let found = service
        .GetCharacteristicsForUuidWithCacheModeAsync(
            GUID::from_u128(uuid),
            BluetoothCacheMode::Uncached,
        )
        .and_then(|op| op.get())
        .map_err(|e| bt_error("reading the remote-control service", e))?;
    found
        .Characteristics()
        .and_then(|list| list.GetAt(0))
        .map_err(|_| {
            Error::Unsupported(
                "The camera's Bluetooth remote-control service is incomplete. Set Bluetooth Rmt \
                 Ctrl to On in the camera's Network menu."
                    .into(),
            )
        })
}

pub struct WinLink {
    name: String,
    device: BluetoothLEDevice,
    // Kept alive: dropping the service closes the connection.
    _service: GattDeviceService,
    command: GattCharacteristic,
    status: GattCharacteristic,
    notifications: Receiver<Vec<u8>>,
    token: i64,
    refused: AtomicBool,
}

// The WinRT objects are agile; the worker thread owns the link.
unsafe impl Send for WinLink {}

pub fn connect(address: u64) -> Result<WinLink> {
    let device = device(address)?;
    pair(&device)?;
    let name = device
        .Name()
        .map(|n| n.to_string())
        .unwrap_or_else(|_| "Sony camera".into());

    let services = device
        .GetGattServicesForUuidWithCacheModeAsync(
            GUID::from_u128(SERVICE_UUID),
            BluetoothCacheMode::Uncached,
        )
        .and_then(|op| op.get())
        .map_err(|e| bt_error("connecting", e))?;
    if services.Status().map_err(|e| bt_error("connecting", e))? != GattCommunicationStatus::Success
    {
        return Err(Error::Transport(
            "Bluetooth: the camera is not reachable. Check that it is switched on and in range."
                .into(),
        ));
    }
    let service = services
        .Services()
        .and_then(|list| list.GetAt(0))
        .map_err(|_| {
            Error::Unsupported("This camera does not offer Sony's Bluetooth remote control.".into())
        })?;
    let command = characteristic(&service, COMMAND_UUID)?;
    let status = characteristic(&service, STATUS_UUID)?;

    let (tx, notifications) = mpsc::channel();
    let handler =
        TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let _ = tx.send(bytes_of(&args.CharacteristicValue()?)?);
            }
            Ok(())
        });
    let token = status
        .ValueChanged(&handler)
        .map_err(|e| bt_error("subscribing to status", e))?;
    // Status is a nicety; a camera that will not notify can still be driven.
    if let Err(e) = status
        .WriteClientCharacteristicConfigurationDescriptorAsync(
            GattClientCharacteristicConfigurationDescriptorValue::Notify,
        )
        .and_then(|op| op.get())
    {
        log::warn!(
            "Bluetooth status notifications are unavailable: {}",
            e.message()
        );
    }

    Ok(WinLink {
        name,
        device,
        _service: service,
        command,
        status,
        notifications,
        token,
        refused: AtomicBool::new(false),
    })
}

impl Link for WinLink {
    fn write(&mut self, frame: &[u8]) -> Result<()> {
        let buffer = buffer_of(frame).map_err(|e| bt_error("write", e))?;
        let result = self
            .command
            .WriteValueWithResultAndOptionAsync(&buffer, GattWriteOption::WriteWithResponse)
            .and_then(|op| op.get())
            .map_err(|e| bt_error("write", e))?;
        let status = result.Status().map_err(|e| bt_error("write", e))?;
        if status == GattCommunicationStatus::Success {
            self.refused.store(false, Ordering::Relaxed);
            return Ok(());
        }
        if status == GattCommunicationStatus::ProtocolError {
            let code = result
                .ProtocolError()
                .and_then(|reference| reference.Value())
                .unwrap_or(0);
            if code == ERROR_REMOTE_REFUSED {
                self.refused.store(true, Ordering::Relaxed);
                return Err(refused());
            }
            return Err(Error::Transport(format!(
                "Bluetooth: the camera rejected the command (error {code:#04X})"
            )));
        }
        Err(Error::Transport(
            "Bluetooth: the camera did not answer. It may be off or out of range.".into(),
        ))
    }

    fn drain(&mut self) -> Vec<Vec<u8>> {
        self.notifications.try_iter().collect()
    }

    fn is_alive(&self) -> bool {
        self.device
            .ConnectionStatus()
            .map(|s| s == BluetoothConnectionStatus::Connected)
            .unwrap_or(false)
    }

    fn name(&self) -> String {
        self.name.clone()
    }
}

impl Drop for WinLink {
    fn drop(&mut self) {
        let _ = self.status.RemoveValueChanged(self.token);
        let _ = self.device.Close();
    }
}

pub fn forget(address: u64) -> Result<()> {
    let device = device(address)?;
    let pairing = device
        .DeviceInformation()
        .and_then(|info| info.Pairing())
        .map_err(|e| bt_error("pairing", e))?;
    if pairing.IsPaired().unwrap_or(false) {
        pairing
            .UnpairAsync()
            .and_then(|op| op.get())
            .map_err(|e| bt_error("removing the pairing", e))?;
    }
    Ok(())
}
