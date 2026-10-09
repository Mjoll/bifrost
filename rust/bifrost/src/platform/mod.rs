use crate::Error;

pub trait ShmTrait : 'static {
  fn as_slice_mut(&mut self) -> Result<&mut [u8], Error>;
  fn set_owner(&mut self, owner: bool) -> ();
}

pub trait PlatformTrait : 'static + Send {
  type Shm : ShmTrait;

  fn create_shm(name: &str, size: usize) -> Result<Self::Shm, Error>;
  fn open_shm(name: &str) -> Result<Self::Shm, Error>;
}

mod shm;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
mod default {
  pub use super::linux::LinuxPlatform as Platform;
  pub type Shm = super::shm::Shm<Platform>;
}

pub use default::Shm;

