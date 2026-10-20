use std::{
  num::NonZeroUsize,
  ptr::NonNull,
  os::fd::OwnedFd,
  ffi::c_void,
  slice,
  mem,
  time::{
    Duration,
    SystemTime,
    UNIX_EPOCH,
  },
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

use crate::{
  MemoryLayout,
  SlicerMut,
};

use super::{
  Error,
  MutexTrait,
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

pub struct LinuxMutex<'m> {
  pthread_mutex: &'m mut libc::pthread_mutex_t,
}

pub struct LinuxLock<'l, 'm> {
  mutex: &'l mut LinuxMutex<'m>,
}

fn system_time_to_timespec(system_time: SystemTime) -> Result<libc::timespec, Error> {
  let from_epoch = system_time.duration_since(UNIX_EPOCH)?;

  Ok(libc::timespec {
    tv_sec: from_epoch.as_secs() as libc::time_t,
    tv_nsec: from_epoch.subsec_nanos() as i64,
  })
}

fn pthread_mutex_lock_helper(
  pthread_mutex: &mut libc::pthread_mutex_t,
  timeout: Duration,
) -> Result<(), Error> {
  let now = SystemTime::now();
  let absolute_timeout = now + timeout;
  let timespec = system_time_to_timespec(absolute_timeout)?;

  unsafe {
    match libc::pthread_mutex_timedlock(pthread_mutex, &timespec) {
      0 => Ok (()),
      libc::EOWNERDEAD => {
        libc::pthread_mutex_unlock(pthread_mutex);
        Err(Error::FailedToLockMutex)
      },
      libc::ETIMEDOUT => {
        Err(Error::Timeout)
      },
      _ => Err(Error::FailedToLockMutex)
    }
  }
}

impl<'l, 'm> LinuxLock<'l, 'm> {
  fn new(
    mutex: &'l mut LinuxMutex<'m>,
    duration: Duration,
  ) -> Result<LinuxLock<'l, 'm>, Error> {
    pthread_mutex_lock_helper(mutex.pthread_mutex, duration)?;
    Ok(LinuxLock { mutex })
  }
}

impl<'l, 'm> Drop for LinuxLock<'l, 'm> {
  fn drop(&mut self) {
    unsafe {
      if libc::pthread_mutex_unlock(self.mutex.pthread_mutex) != 0 {
        eprintln!("Bifrost: Failed to unlock pthread mutex");
      }
    }
  }
}

struct MutexBuilder {
  attr: libc::pthread_mutexattr_t,
}

impl MutexBuilder {
  pub fn new() -> Result<MutexBuilder, Error> {
    let attr = unsafe {
      let mut attr = mem::zeroed();
      if libc::pthread_mutexattr_init(&mut attr) != 0 {
        return Err(Error::FailedToInitializeMutex);
      }
      attr
    };
    Ok(MutexBuilder { attr })
  }

  pub fn with_pshared(mut self) -> Result<MutexBuilder, Error> {
    unsafe {
      if libc::pthread_mutexattr_setpshared(&mut self.attr, libc::PTHREAD_PROCESS_SHARED) != 0 {
        return Err(Error::FailedToInitializeMutex);
      }
    }
    Ok(self)
  }

  pub fn with_robust(mut self) -> Result<MutexBuilder, Error> {
    unsafe {
      if libc::pthread_mutexattr_setrobust(&mut self.attr, libc::PTHREAD_MUTEX_ROBUST) != 0 {
        return Err(Error::FailedToInitializeMutex);
      }
    }
    Ok(self)
  }


  pub fn build<'t>(self, dst: &'t mut [u8]) -> Result<LinuxMutex<'t>, Error> {
    let pthread_mutex : *mut libc::pthread_mutex_t =
      dst.as_mut_ptr().cast::<libc::pthread_mutex_t>();

    let init_result = unsafe {
      libc::pthread_mutex_init(pthread_mutex, &self.attr)
    };

    if init_result != 0 {
      return Err(Error::FailedToInitializeMutex);
    } else {
      return Ok(LinuxMutex { pthread_mutex: unsafe { &mut *pthread_mutex } });
    }
  }
}

impl Drop for MutexBuilder {
  fn drop(&mut self) {
    // No point to check the return code of this, if mutex attr destruction
    // fails there is nothing to be done anyway
    unsafe { libc::pthread_mutexattr_destroy(&mut self.attr) };
  }
}

pub struct LinuxLockMut<'l, 'm> {
  mutex: &'l mut LinuxMutex<'m>,
}

impl<'l, 'm> LinuxLockMut<'l, 'm> {
  fn new(
    mutex: &'l mut LinuxMutex<'m>,
    duration: Duration,
  ) -> Result<LinuxLockMut<'l, 'm>, Error> {
    pthread_mutex_lock_helper(mutex.pthread_mutex, duration)?;
    Ok(LinuxLockMut { mutex })
  }
}

impl<'l, 'm> Drop for LinuxLockMut<'l, 'm> {
  fn drop(&mut self) {
    unsafe {
      if libc::pthread_mutex_unlock(self.mutex.pthread_mutex) != 0 {
        eprintln!("Bifrost: Failed to unlock pthread mutex");
      }
    }
  }
}

impl<'m> MutexTrait<'m> for LinuxMutex<'m> {
  type Lock<'l> = LinuxLock<'l, 'm> where Self: 'l;
  type LockMut<'l> = LinuxLockMut<'l, 'm> where Self: 'l;
  fn memory_layout() -> MemoryLayout {
    pthread_mutex_memory_layout()
  }
  fn initialize<'t>(slicer: SlicerMut<'t>) -> Result<SlicerMut<'t>, Error> {
    let (slicer, pthread_data) = slicer.consume(pthread_mutex_memory_layout())?;

    let _mutex : LinuxMutex<'t> = MutexBuilder::new()?
      .with_pshared()?
      .with_robust()?
      .build(pthread_data)?;

    Ok(slicer)
  }
  fn from_existing_mut(slicer: SlicerMut<'m>) -> Result<(SlicerMut<'m>, Self), Error> {
    let (slicer, data) = slicer.consume(pthread_mutex_memory_layout())?;

    let pthread_mutex : &'m mut libc::pthread_mutex_t = {
      let byte_ptr : *mut u8 = data.as_mut_ptr();
      let pthread_mutex : *mut libc::pthread_mutex_t =
        byte_ptr.cast::<libc::pthread_mutex_t>();
      unsafe { &mut *pthread_mutex }
    };

    let mutex = LinuxMutex { pthread_mutex };

    Ok((slicer, mutex))
  }

  fn lock<'l>(&'l mut self, timeout: Duration) -> Result<Self::Lock<'l>, Error> {
    LinuxLock::new(self, timeout)
  }
  fn lock_mut<'l>(&'l mut self, timeout: Duration) -> Result<Self::LockMut<'l>, Error> {
    LinuxLockMut::new(self, timeout)
  }
}

fn pthread_mutex_memory_layout() -> MemoryLayout {
  MemoryLayout {
    alignment: mem::align_of::<libc::pthread_mutex_t>(),
    size: mem::size_of::<libc::pthread_mutex_t>(),
  }
}

pub struct LinuxPlatform;

impl PlatformTrait for LinuxPlatform {
  type Shm = LinuxShm;
  type Mutex<'m> = LinuxMutex<'m>;

  fn create_shm(name: &str, size: usize) -> Result<Self::Shm, Error> {
    LinuxShm::create(name, size)
  }

  fn open_shm(name: &str) -> Result<Self::Shm, Error> {
    LinuxShm::open(name)
  }

  fn reborrow_mutex_mut<'b, 'm>(mutex: &'b mut Self::Mutex<'m>) -> Self::Mutex<'b> {
    LinuxMutex { pthread_mutex: mutex.pthread_mutex }
  }
}
