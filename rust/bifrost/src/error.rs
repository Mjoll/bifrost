use std::time::SystemTimeError;

use super::FourCC;

#[derive(Debug)]
pub enum Error {
  NotFound,
  AlreadyExists,
  ZeroShmSize,
  FailedToCreateShm,
  OutOfMemory,
  ShmSizeTooLarge,
  FailedToOpenShm,
  NegativeShmSize,
  MemoryMapFailed,
  NotEnoughBytes,
  ByteMuck(bytemuck::PodCastError),
  /**
   *  In order to keep memory compatible with both 64-bit and 32-bit usize
   *  values are serialized as u32. If any of the usize values are larger
   *  than u32 MAX this error will be thrown. Places where this might be an
   *  issue:
   *
   *    Mapped vector sizes
   *    Mapped memory size
   *    Mapped memory alignment
   *
   *  In other words, quite rare to occur. But worth keeping in mind that
   *  shared memory over 4 GB may run into these issues.
   */
  ValueTooLarge,
  NotInitialized,
  FourCCMismatch { expected: FourCC, found: FourCC },
  FailedToInitializeMutex,
  FailedToLockMutex,
  Timeout,
  SystemTimeError(SystemTimeError),
  FailedToInitializeEvent,
  FailedToUpdateEventSignal,
  FailedToWaitForEvent,
  QueueClosed,
  NameTooLong,
  Utf8Error,
  Interrupted,
}

impl From<bytemuck::PodCastError> for Error {
  fn from(value: bytemuck::PodCastError) -> Self {
    Error::ByteMuck(value)
  }
}

impl From<SystemTimeError> for Error {
  fn from(value: SystemTimeError) -> Self {
    Error::SystemTimeError(value)
  }
}

