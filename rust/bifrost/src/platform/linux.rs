use std::{
  num::NonZeroUsize,
  ptr::NonNull,
  os::fd::OwnedFd,
  ffi::c_void,
  slice,
};

use nix::{
  errno::Errno,
  sys::{
    mman::{
      MapFlags,
      ProtFlags,
      mmap,
      munmap,
      shm_open,
      shm_unlink,
    },
    stat::{
      Mode,
      fstat,
    },
  },
  fcntl::{
    OFlag,
    posix_fallocate,
  },
};

use super::{
  Error,
  PlatformTrait,
  ShmTrait,
};

pub struct LinuxShm {
  name: String,
  #[allow(dead_code)] // Closed on Drop
  fd: OwnedFd,
  ptr: NonNull<c_void>,
  owner: bool,
  size: usize,
}

impl LinuxShm {
  fn create(name: &str, size: usize) -> Result<LinuxShm, Error> {
    let name = name.to_string();

    let Some(non_zero_size) = NonZeroUsize::new(size) else {
      return Err(Error::ZeroShmSize);
    };

    let fd = match shm_open(
      name.as_str(),
      OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_RDWR,
      Mode::S_IRUSR | Mode::S_IWUSR,
    ) {
        Ok(v) => {
            v
        }
        Err(nix::Error::EEXIST) => return Err(Error::AlreadyExists),
        Err(_) => return Err(Error::FailedToCreateShm),
    };

    let Ok(req_size) = i64::try_from(size) else {
      return Err(Error::ShmSizeTooLarge);
    };

    match posix_fallocate(&fd, 0, req_size) {
      Ok(_) => { },
      Err(Errno::ENOSPC) => {
        return Err(Error::OutOfMemory);
      },
      Err(_) => {
        return Err(Error::FailedToCreateShm);
      }
    };

    let prot_flags = ProtFlags::PROT_READ | ProtFlags::PROT_WRITE;
    let map_flags = MapFlags::MAP_SHARED;

    let ptr : NonNull<c_void> = unsafe {
      match mmap(None, non_zero_size, prot_flags, map_flags, &fd, 0) {
        Ok(ptr) => {
          ptr
        },
        Err(_) => {
          return Err(Error::MemoryMapFailed);
        }
      }
    };

    Ok(LinuxShm { name, ptr, fd, owner: true, size })
  }


  fn open(name: &str) -> Result<LinuxShm, Error> {
    let name = name.to_string();

    let fd = match shm_open(
        name.as_str(),
        OFlag::O_RDWR, //Open read write
        Mode::S_IRUSR,
    ) {
        Ok(v) => {
            v
        }
        Err(Errno::ENOENT) => return Err(Error::NotFound),
        Err(_) => return Err(Error::FailedToOpenShm),
    };


    let size = match fstat(&fd) {
        Ok(v) => {
          if v.st_size < 0 {
            return Err(Error::NegativeShmSize);
          }
          v.st_size as usize
        },
        Err(_) => return Err(Error::FailedToOpenShm),
    };

    let Some(non_zero_size) = NonZeroUsize::new(size) else {
      return Err(Error::ZeroShmSize);
    };

    let prot_flags = ProtFlags::PROT_READ | ProtFlags::PROT_WRITE;
    let map_flags = MapFlags::MAP_SHARED;

    let ptr : NonNull<c_void> = unsafe {
      match mmap(None, non_zero_size, prot_flags, map_flags, &fd, 0) {
        Ok(ptr) => {
          ptr
        },
        Err(_) => {
          return Err(Error::MemoryMapFailed);
        }
      }
    };

    Ok(LinuxShm { name, ptr, fd, owner: false, size })
  }
}

impl Drop for LinuxShm {
  fn drop(&mut self) {
    match unsafe { munmap(self.ptr, self.size) } {
      Ok(_) => { },
      Err(_) => {
        eprintln!("bifrost: failed to unmap memory");
      }
    }

    if self.owner {
      match shm_unlink(self.name.as_str()) {
        Ok(_) => { },
        Err(_) => {
          eprintln!("bifrost: failed to unlink SHM");
        }
      }
    }
  }
}

impl ShmTrait for LinuxShm {
  fn as_slice_mut(&mut self) -> Result<&mut [u8], Error> {
    Ok(unsafe {
      let byte_ptr : *mut u8 = self.ptr.as_ptr().cast();
      slice::from_raw_parts_mut(byte_ptr, self.size)
    })
  }

  fn set_owner(&mut self, owner: bool) -> () {
    self.owner = owner;
  }
}

pub struct LinuxPlatform;

impl PlatformTrait for LinuxPlatform {
  type Shm = LinuxShm;

  fn create_shm(name: &str, size: usize) -> Result<Self::Shm, Error> {
    LinuxShm::create(name, size)
  }

  fn open_shm(name: &str) -> Result<Self::Shm, Error> {
    LinuxShm::open(name)
  }
}
