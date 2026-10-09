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
}

impl From<bytemuck::PodCastError> for Error {
  fn from(value: bytemuck::PodCastError) -> Self {
    Error::ByteMuck(value)
  }
}
