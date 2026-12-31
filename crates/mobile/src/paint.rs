//! Quem abre as imagens. No Android, o próprio aparelho. Nas provas, em outro lugar, só se contam.

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub use android::{Decoder, Window};

#[cfg(not(target_os = "android"))]
pub use counted::{Decoder, Window};

#[cfg(not(target_os = "android"))]
mod counted {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use nekoyobu_network::{Codec, Picture};

    #[derive(Clone, Default)]
    pub struct Window(Arc<AtomicU32>);

    impl PartialEq for Window {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    impl Window {
        pub fn shown(&self) -> u32 {
            self.0.load(Ordering::Relaxed)
        }
    }

    pub struct Decoder(Window);

    impl Decoder {
        #[allow(clippy::unnecessary_wraps)] // No Android, pode não abrir.
        pub fn open(_: Codec, _: (u32, u32), window: &Window) -> Option<Self> {
            Some(Self(window.clone()))
        }

        pub fn feed(&mut self, picture: &Picture) -> bool {
            self.0.0.fetch_add(1, Ordering::Relaxed);
            !picture.data.is_empty()
        }

        #[allow(clippy::unused_self)]
        pub const fn look(&mut self) -> bool {
            true
        }
    }
}
