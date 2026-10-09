mod error;
pub use error::Error;

mod memory_mapping;
pub use memory_mapping::MemoryMappable;

mod platform;

mod shm;
pub use shm::{
  delete_shm,
  Shm,
};
