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
}
