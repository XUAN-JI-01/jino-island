use super::{wait, BatteryReading, BatterySource, Sample, Target};
use std::{sync::atomic::AtomicBool, time::Instant};
use windows::{
    core::{Interface, GUID, HSTRING},
    Devices::Bluetooth::{
        BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice,
        GenericAttributeProfile::{GattCommunicationStatus, GattDeviceService},
    },
    Foundation::IClosable,
    Storage::Streams::DataReader,
};

struct Close<T: Interface>(T);
impl<T: Interface> Drop for Close<T> {
    fn drop(&mut self) {
        if let Ok(closable) = self.0.cast::<IClosable>() {
            let _ = closable.Close();
        }
    }
}
fn uuid(short: u16) -> GUID {
    GUID::from_u128((u128::from(short) << 96) | 0x0000_1000_8000_00805f9b34fb)
}
fn bytes(service: &GattDeviceService, id: u16, cancel: &AtomicBool) -> Option<Vec<u8>> {
    let chars = wait(
        service.GetCharacteristicsForUuidWithCacheModeAsync(uuid(id), BluetoothCacheMode::Cached),
        cancel,
    )?;
    if chars.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let c = chars.Characteristics().ok()?.GetAt(0).ok()?;
    let result = wait(
        c.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached),
        cancel,
    )?;
    if result.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buffer = result.Value().ok()?;
    let size = buffer.Length().ok()?;
    if !(1..=64).contains(&size) {
        return None;
    }
    let mut output = vec![0; size as usize];
    DataReader::FromBuffer(&buffer)
        .ok()?
        .ReadBytes(&mut output)
        .ok()?;
    Some(output)
}
pub(super) fn read(t: &Target, cancel: &AtomicBool) -> Option<Sample> {
    let device = Close(wait(
        BluetoothLEDevice::FromIdAsync(&HSTRING::from(t.endpoint.id.as_str())),
        cancel,
    )?);
    if device.0.ConnectionStatus().ok()? != BluetoothConnectionStatus::Connected {
        return None;
    }
    let response = wait(
        device
            .0
            .GetGattServicesForUuidWithCacheModeAsync(uuid(0x180f), BluetoothCacheMode::Cached),
        cancel,
    )?;
    if response.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let mut weakest = None;
    for service in response.Services().ok()? {
        let current = Close(service);
        let level = bytes(&current.0, 0x2a19, cancel).and_then(|r| match r.as_slice() {
            [v @ 0..=100] => Some(*v),
            _ => None,
        });
        let flags =
            bytes(&current.0, 0x2bed, cancel).and_then(|r| super::super::bas::parse_status(&r));
        if let Some(pair) = super::super::bas::service_level(level, flags) {
            if weakest.is_none_or(|(n, _)| pair.0 < n) {
                weakest = Some(pair);
            }
        }
    }
    let (level, charge) = weakest?;
    Some(Sample {
        key: t.key.clone(),
        session: t.session,
        reading: BatteryReading::new(level, BatterySource::Gatt, Instant::now(), charge),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adopted_uuids_preserve_the_bluetooth_sig_base() {
        assert_eq!(
            uuid(0x180f),
            GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb)
        );
        assert_eq!(
            uuid(0x2bed),
            GUID::from_u128(0x00002bed_0000_1000_8000_00805f9b34fb)
        );
    }
}
