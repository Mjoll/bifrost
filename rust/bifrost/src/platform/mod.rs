use std::time::Duration;

use crate::{
  Error,
  MemoryLayout,
  MemoryMappable,
  SlicerMut,
};

pub trait ShmTrait : 'static {
  fn as_slice_mut(&mut self) -> Result<&mut [u8], Error>;
  fn set_owner(&mut self, owner: bool) -> ();
}

pub trait MutexTrait<'m> : Sized {
  type LockMut<'l> where Self: 'l;
  fn memory_layout() -> MemoryLayout;
  fn initialize<'t>(slicer: SlicerMut<'t>) -> Result<SlicerMut<'t>, Error>;
  fn from_existing_mut(slicer: SlicerMut<'m>) -> Result<(SlicerMut<'m>, Self), Error>;
  fn lock_mut<'l>(&'l mut self, timeout: Duration) -> Result<Self::LockMut<'l>, Error>;
}

pub trait PlatformTrait : 'static {
  type Shm : ShmTrait;
  type Mutex<'m> : MutexTrait<'m>;

  fn create_shm(name: &str, size: usize) -> Result<Self::Shm, Error>;
  fn open_shm(name: &str) -> Result<Self::Shm, Error>;
}

mod shm;
mod mutex;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
mod default {
  pub use super::linux::LinuxPlatform as Platform;
  pub type Shm = super::shm::Shm<Platform>;
  pub type Mutex<T> = super::mutex::Mutex<Platform, T>;
  pub type MutexMut<'m, T> = super::mutex::MutexMut<'m, Platform, T>;
  pub type LockMut<'m, 'l, T> = super::mutex::LockMut<'l, 'm, Platform, T>;
}

pub use default::{
  Shm,
  LockMut,
  Mutex,
  MutexMut,
};
