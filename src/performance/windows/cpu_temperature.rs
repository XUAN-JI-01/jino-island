//! Read the published Core Temp shared-memory prefix without retaining a mapping or copying all cores.
//! Field offsets and units are documented at https://www.alcpu.com/CoreTemp/developers.html.
use ::windows::core::{w, PCWSTR};
use ::windows::Win32::{
    Foundation::CloseHandle,
    System::Memory::{
        MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
    },
};

const MAX_CPUS: usize = 128;
const MAX_CORES: usize = 256;
const TJ_MAX: usize = MAX_CORES * 4;
const CORES_PER_CPU: usize = TJ_MAX + MAX_CPUS * 4;
const SOCKETS: usize = CORES_PER_CPU + 4;
const THERMOMETERS: usize = SOCKETS + 4;
const UNITS: usize = THERMOMETERS + MAX_CORES * 4 + 4 * 4 + 100;
const FLAGS_END: usize = UNITS + 2;

struct SharedSensors(MEMORY_MAPPED_VIEW_ADDRESS);

impl SharedSensors {
    fn open(name: PCWSTR) -> Option<Self> {
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
            let address = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, FLAGS_END);
            let _ = CloseHandle(handle);
            (!address.Value.is_null()).then_some(Self(address))
        }
    }

    fn word(&self, offset: usize) -> u32 {
        debug_assert!(offset % 4 == 0 && offset + 4 <= FLAGS_END);
        unsafe {
            self.0
                .Value
                .cast::<u8>()
                .add(offset)
                .cast::<u32>()
                .read_volatile()
        }
    }

    fn format(&self) -> u16 {
        unsafe {
            self.0
                .Value
                .cast::<u8>()
                .add(UNITS)
                .cast::<u16>()
                .read_volatile()
        }
    }

    fn peak(&self) -> Option<f32> {
        let per_socket = self.word(CORES_PER_CPU) as usize;
        let sockets = self.word(SOCKETS) as usize;
        let count = per_socket.checked_mul(sockets)?;
        let flags = self.format();
        if !(1..=MAX_CORES).contains(&count) || sockets > MAX_CPUS || flags & !0x0101 != 0 {
            return None;
        }
        let mut peak: Option<f32> = None;
        for n in 0..count {
            let reading = f32::from_bits(self.word(THERMOMETERS + 4 * n));
            let temperature = if flags & 0x0100 != 0 {
                let limit = self.word(TJ_MAX + 4 * (n / per_socket));
                if limit == 0 || reading < 0.0 {
                    continue;
                }
                limit as f32 - reading
            } else if reading != 0.0 {
                reading
            } else {
                continue;
            };
            let celsius = if flags & 1 == 1 {
                (temperature - 32.0) / 1.8
            } else {
                temperature
            };
            if (-60.0..=150.0).contains(&celsius) {
                peak = Some(peak.map_or(celsius, |previous| previous.max(celsius)));
            }
        }
        // A writer changing CPU topology or units invalidates this particular pass.
        if flags != self.format()
            || per_socket != self.word(CORES_PER_CPU) as usize
            || sockets != self.word(SOCKETS) as usize
        {
            return None;
        }
        peak
    }
}

impl Drop for SharedSensors {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.0);
        }
    }
}

pub(super) fn read() -> Option<f32> {
    let area = SharedSensors::open(w!("CoreTempMappingObjectEx"))
        .or_else(|| SharedSensors::open(w!("CoreTempMappingObject")))?;
    area.peak()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::windows::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Memory::{CreateFileMappingW, FILE_MAP_WRITE, PAGE_READWRITE},
    };
    #[test]
    fn performance_cpu_temperature_reads_mapping_and_ignores_invalid_data() {
        let name = w!("Local\\Dabai.Test.CoreTemperature31");
        assert!(SharedSensors::open(name).is_none());
        unsafe {
            let file =
                CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 2688, name)
                    .unwrap();
            let view = MapViewOfFile(file, FILE_MAP_WRITE, 0, 0, 2688);
            assert!(!view.Value.is_null());
            let words = std::slice::from_raw_parts_mut(view.Value.cast::<u32>(), 2688 / 4);
            words[384] = 2;
            words[385] = 2;
            for (out, value) in
                words[386..391]
                    .iter_mut()
                    .zip([42.0_f32, 64.0, 58.0, f32::NAN, 99.0])
            {
                *out = value.to_bits();
            }
            let sensors = SharedSensors::open(name).unwrap();
            assert_eq!(sensors.peak(), Some(64.0));
            words[671] = 0x0101;
            words[256..258].copy_from_slice(&[212, 221]);
            for (out, value) in words[386..390].iter_mut().zip([54.0_f32, 72.0, 36.0, 54.0]) {
                *out = value.to_bits();
            }
            assert_eq!(sensors.peak(), Some(85.0));
            words[385] = 129;
            assert_eq!(sensors.peak(), None);
            drop(sensors);
            UnmapViewOfFile(view).unwrap();
            CloseHandle(file).unwrap();
        }
        assert!(SharedSensors::open(name).is_none());
    }
}
