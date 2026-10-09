use super::{
  Error,
  PlatformTrait,
  ShmTrait,
};

pub struct Shm<P: PlatformTrait> {
  inner: P::Shm,
}

impl<P: PlatformTrait> Shm<P> {
  pub fn new(name: &str, size: usize) -> Result<Shm<P>, Error> {
    let inner = P::create_shm(name, size)?;
    Ok(Shm { inner })
  }

  pub fn open(name: &str) -> Result<Shm<P>, Error> {
    let inner = P::open_shm(name)?;
    Ok(Shm { inner })
  }

  pub fn as_slice_mut(&mut self) -> Result<&mut [u8], Error> {
    self.inner.as_slice_mut()
  }

  pub fn set_owner(&mut self, owner: bool) -> () {
    self.inner.set_owner(owner);
  }
}
