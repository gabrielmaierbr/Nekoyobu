//! O volume de outro programa no misturador do Windows.
#![allow(unsafe_code)]

use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::Interface;

use crate::Result;

/// Põe os sons deste programa neste volume, de 0 a 1. Devolve quantos achou.
pub fn set_level(process: u32, level: f32) -> Result<usize> {
    let run = move || -> Result<usize> {
        let mut count = 0;
        // SAFETY: COM está ligado nesta thread, que é só disto, e nada daqui sai dela.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for at in 0..devices.GetCount()? {
                let manager: IAudioSessionManager2 =
                    devices.Item(at)?.Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
                for at in 0..sessions.GetCount()? {
                    let session: IAudioSessionControl2 = sessions.GetSession(at)?.cast()?;
                    if session.GetProcessId() == Ok(process) {
                        let volume: ISimpleAudioVolume = session.cast()?;
                        volume.SetMasterVolume(level, std::ptr::null())?;
                        count += 1;
                    }
                }
            }
        }
        Ok(count)
    };
    std::thread::spawn(run).join().map_err(|_| "o volume não mudou")?
}
