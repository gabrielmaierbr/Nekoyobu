//! Nekoyobu: a placa em que as janelas são desenhadas, para saber por que ela sumiu.
//!
//! Guarda só o dispositivo do Direct3D 12. Perguntar a ele não passa pelo wgpu, que pode ter entrado
//! em pânico no meio de um trabalho.
#![allow(unsafe_code)]

use std::sync::{Mutex, PoisonError};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Device5};
use windows::core::Interface;

static CARD: Mutex<Option<ID3D12Device>> = Mutex::new(None);

pub(crate) fn keep(device: &wgpu::Device) {
    // SAFETY: o dispositivo só é copiado, e a cópia conta como mais um dono.
    let raw = unsafe {
        device
            .as_hal::<wgpu::hal::api::Dx12>()
            .map(|hal| hal.raw_device().clone())
    };
    *CARD.lock().unwrap_or_else(PoisonError::into_inner) = raw;
}

/// Uma placa que ninguém mais usa não pode continuar ocupada por isto.
pub(crate) fn forget() {
    *CARD.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// O código do Windows para a placa ter sumido. `None` com ela no lugar.
pub fn lost() -> Option<i32> {
    let card = CARD.try_lock().ok()?;
    // SAFETY: consulta, permitida de qualquer thread.
    let state = unsafe { card.as_ref()?.GetDeviceRemovedReason() };
    state.err().map(|error| error.code().0)
}

/// Para testes: a placa some de verdade, só para as janelas deste programa.
pub fn lose() -> bool {
    let card = CARD.lock().unwrap_or_else(PoisonError::into_inner);
    let device = card
        .as_ref()
        .and_then(|card| card.cast::<ID3D12Device5>().ok());
    if let Some(device) = &device {
        // SAFETY: feito para isto. Os outros programas não são afetados.
        unsafe { device.RemoveDevice() };
    }
    device.is_some()
}
