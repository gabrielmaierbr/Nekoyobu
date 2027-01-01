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
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use nekoyobu_network::{Codec, Picture};

    #[derive(Clone, Default)]
    pub struct Window(Arc<AtomicU32>, Arc<AtomicBool>);

    impl PartialEq for Window {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    impl Window {
        /// Daqui em diante, nada aparece.
        #[cfg(test)]
        pub fn close_eyes(&self) {
            self.1.store(true, Ordering::Relaxed);
        }

        pub fn shown(&self) -> u32 {
            self.0.load(Ordering::Relaxed)
        }
    }

    pub struct Decoder(Window, bool);

    impl Decoder {
        #[allow(clippy::unnecessary_wraps)] // No Android, pode não abrir.
        pub fn open(_: Codec, _: (u32, u32), window: &Window) -> Option<Self> {
            Some(Self(window.clone(), false))
        }

        pub fn feed(&mut self, picture: &Picture) -> bool {
            if !self.0.1.load(Ordering::Relaxed) {
                self.0.0.fetch_add(1, Ordering::Relaxed);
                self.1 = true;
            }
            !picture.data.is_empty()
        }

        /// Algo apareceu desde a última vez que se perguntou.
        pub const fn has_shown(&mut self) -> bool {
            std::mem::replace(&mut self.1, false)
        }

        #[allow(clippy::unused_self)]
        pub const fn look(&mut self) -> bool {
            true
        }
    }
}
