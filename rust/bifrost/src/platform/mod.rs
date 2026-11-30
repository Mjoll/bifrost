use std::time::Duration;

use crate::{
  Error,
  MemoryLayout,
  MemoryMappable,
  Name,
  SlicerMut,
};

pub trait ShmTrait : 'static {
  fn as_slice_mut(&mut self) -> Result<&mut [u8], Error>;
  fn set_owner(&mut self, owner: bool) -> ();
  fn is_owner(&self) -> bool;
}

pub trait MutexTrait<'m> : Sized {
  type Lock<'l> where Self: 'l;
  type LockMut<'l> where Self: 'l;
  type OwnedLock;
  type OwnedLockMut;

  fn memory_layout() -> MemoryLayout;
  fn initialize<'t>(slicer: SlicerMut<'t>) -> Result<SlicerMut<'t>, Error>;
  fn from_existing_mut(slicer: SlicerMut<'m>) -> Result<(SlicerMut<'m>, Self), Error>;
  fn lock<'l>(&'l mut self, timeout: Duration) -> Result<Self::Lock<'l>, Error>;
  fn lock_mut<'l>(&'l mut self, timeout: Duration) -> Result<Self::LockMut<'l>, Error>;
  fn to_lock(self, timeout: Duration) -> Result<Self::OwnedLock, Error>;
  fn to_lock_mut(self, timeout: Duration) -> Result<Self::OwnedLockMut, Error>;
}

/**
 *  Platform implementation of an [Event]. See [Event] for the semantics and
 *  for the rules callers must follow.
 *
 *  An implementation may take a lock of its own. The crate wide ordering is
 *  data mutex first, event internal lock second. Never acquire a data mutex
 *  while holding the event's own lock.
 */
pub trait EventTrait<'e> : Sized {
  fn signal(&mut self) -> Result<(), Error>;
  fn clear(&mut self) -> Result<(), Error>;
  fn wait(
    &mut self,
    duration: Duration,
    interrupt: Option<&dyn Fn() -> bool>,
  ) -> Result<(), Error>;
  fn memory_layout() -> MemoryLayout;
  fn initialize<'t>(slicer: SlicerMut<'t>) -> Result<SlicerMut<'t>, Error>;
  fn from_existing_mut(slicer: SlicerMut<'e>) -> Result<(SlicerMut<'e>, Self), Error>;
}

pub trait PlatformTrait : 'static + Send {
  type Shm : ShmTrait;
  type Mutex<'m> : MutexTrait<'m>;
  type Event<'e> : EventTrait<'e>;

  fn create_shm(name: Name, size: usize) -> Result<Self::Shm, Error>;
  fn open_shm(name: Name) -> Result<Self::Shm, Error>;

  fn reborrow_mutex_mut<'b, 'm>(mutex: &'b mut Self::Mutex<'m>) -> Self::Mutex<'b>;
  fn reborrow_event_mut<'b, 'e>(event: &'b mut Self::Event<'e>) -> Self::Event<'b>;

  /**
   *  Clean up all shared memory with the given prefix which is not referenced
   *  by any process.
   */
  fn list_abandoned_shm_names(prefix: &str) -> Vec<Name>;
}

mod shm;
mod mutex;
mod event;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
mod default {
  use super::{
    linux::LinuxPlatform as Platform,
    Name,
    PlatformTrait,
  };

  pub type Shm = super::shm::Shm<Platform>;
  pub type Mutex<T> = super::mutex::Mutex<Platform, T>;
  pub type MutexMut<'m, T> = super::mutex::MutexMut<'m, Platform, T>;
  pub type Lock<'m, 'l, T> = super::mutex::Lock<'l, 'm, Platform, T>;
  pub type LockMut<'m, 'l, T> = super::mutex::LockMut<'l, 'm, Platform, T>;
  pub type OwnedLock<'m, T> = super::mutex::OwnedLock<'m, Platform, T>;
  pub type OwnedLockMut<'m, T> = super::mutex::OwnedLockMut<'m, Platform, T>;
  pub type Event = super::event::Event<Platform>;
  pub type EventMut<'e> = super::event::EventMut<'e, Platform>;

  pub fn list_abandoned_shm_names(prefix: &str) -> Vec<Name> {
    Platform::list_abandoned_shm_names(prefix)
  }
}

pub use default::{
  list_abandoned_shm_names,
  Event,
  EventMut,
  Shm,
  Lock,
  LockMut,
  Mutex,
  MutexMut,
  OwnedLock,
  OwnedLockMut,
};

#[cfg(test)]
mod tests;
