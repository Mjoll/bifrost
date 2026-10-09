mod error;
pub use error::Error;

mod platform;

mod shm;
pub use shm::{
  delete_shm,
  Shm,
};
