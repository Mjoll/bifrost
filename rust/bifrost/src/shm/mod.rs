use crate::platform;

use std::marker::PhantomData;

use super::{
  Error,
  MemoryMappable,
  SlicerMut,
};

pub struct Shm<T: MemoryMappable> {
  shm: platform::Shm,
  name: String,
  _marker: PhantomData<T>,
}

impl<T: MemoryMappable> Shm<T> {
  pub fn new(name: &str, data: T) -> Result<Shm<T>, Error> {
    let memory_layout = data.memory_layout();
    let mut shm = platform::Shm::new(name, memory_layout.size)?;

    {
      let data_mut = shm.as_slice_mut()?;
      let slicer = SlicerMut::new(data_mut);
      data.initialize(slicer)?;
    }

    Ok(Shm { shm, name: name.to_string(), _marker: Default::default() })
  }

  pub fn open(name: &str) -> Result<Shm<T>, Error> {
    let shm = platform::Shm::open(name)?;

    Ok(Shm { shm, name: name.to_string(), _marker: Default::default() })
  }

  pub fn name(&self) -> &str {
    &self.name
  }

  pub fn release_ownership(&mut self) {
    self.shm.set_owner(false);
  }


  pub fn acquire_ownership(&mut self) {
    self.shm.set_owner(true);
  }

  // TODO: Currently this is unsafe as shared memory is just that; shared.
  // We should not allow accessing the data without some sort of Mutex or lock.
  pub fn data_mut(&mut self) -> Result<T::Mut<'_>, Error> {
    let data_mut = self.shm.as_slice_mut()?;
    let slicer = SlicerMut::new(data_mut);
    let (_slicer, mapped) = T::map_mut(slicer)?;
    Ok(mapped)
  }
}

// Delete shared memory without doing any on the content
pub fn delete_shm(name: &str) -> Result<(), Error> {
  match platform::Shm::open(name) {
    Ok(mut shm) => {
      shm.set_owner(true);
      Ok(())
    },
    Err(error) => {
      let error : Error = error.into();
      match error {
        Error::NotFound => Ok(()),
        other_error => Err(other_error)
      }
    }
  }
}

#[cfg(test)]
mod tests;

