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
  MemoryMappable,
  SlicerMut,
};

use super::{
  Error,
  EventTrait,
  MutexTrait,
  Name,
  PlatformTrait,
  ShmTrait,
};

pub struct LinuxShm {
  name: Name,
  #[allow(dead_code)] // Closed on Drop
  fd: OwnedFd,
  ptr: NonNull<c_void>,
  owner: bool,
  size: usize,
}

impl LinuxShm {
  fn create(name: Name, size: usize) -> Result<LinuxShm, Error> {
    let Some(non_zero_size) = NonZeroUsize::new(size) else {
      return Err(Error::ZeroShmSize);
    };

    let fd = match shm_open(
      name.to_str()?,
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


  fn open(name: Name) -> Result<LinuxShm, Error> {
    let fd = match shm_open(
        name.to_str()?,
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
      if let Ok(name) = self.name.to_str() {
        match shm_unlink(name) {
          Ok(_) => { },
          Err(_) => {
            eprintln!("bifrost: failed to unlink SHM");
          }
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

  fn is_owner(&self) -> bool {
    self.owner
  }
}

pub struct LinuxMutex<'m> {
  pthread_mutex: &'m mut libc::pthread_mutex_t,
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

pub struct LinuxLock<'l, 'm> {
  mutex: &'l mut LinuxMutex<'m>,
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

pub struct LinuxOwnedLock<'m> {
  mutex: LinuxMutex<'m>,
}

impl<'m> LinuxOwnedLock<'m> {
  fn new(
    mutex: LinuxMutex<'m>,
    duration: Duration,
  ) -> Result<LinuxOwnedLock<'m>, Error> {
    pthread_mutex_lock_helper(mutex.pthread_mutex, duration)?;
    Ok(LinuxOwnedLock { mutex })
  }
}

impl<'m> Drop for LinuxOwnedLock<'m> {
  fn drop(&mut self) {
    unsafe {
      if libc::pthread_mutex_unlock(self.mutex.pthread_mutex) != 0 {
        eprintln!("Bifrost: Failed to unlock pthread mutex");
      }
    }
  }
}

pub struct LinuxOwnedLockMut<'m> {
  mutex: LinuxMutex<'m>,
}

impl<'m> LinuxOwnedLockMut<'m> {
  fn new(
    mutex: LinuxMutex<'m>,
    duration: Duration,
  ) -> Result<LinuxOwnedLockMut<'m>, Error> {
    pthread_mutex_lock_helper(mutex.pthread_mutex, duration)?;
    Ok(LinuxOwnedLockMut { mutex })
  }
}

impl<'m> Drop for LinuxOwnedLockMut<'m> {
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
  type OwnedLock = LinuxOwnedLock<'m>;
  type OwnedLockMut = LinuxOwnedLockMut<'m>;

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
  fn to_lock(self, timeout: Duration) -> Result<Self::OwnedLock, Error> {
    LinuxOwnedLock::new(self, timeout)
  }
  fn to_lock_mut(self, timeout: Duration) -> Result<Self::OwnedLockMut, Error> {
    LinuxOwnedLockMut::new(self, timeout)
  }
}

pub struct LinuxEvent<'e> {
  mutex: LinuxMutex<'e>,
  pthread_cond: &'e mut libc::pthread_cond_t,
  signaled: &'e mut u32,
}

impl<'e> LinuxEvent<'e> {
  /**
   *  Utility function for locking the mutex and treating a 5 second
   *  timeout as an error. The signal lock is not meant to be held for
   *  long. If it takes more than 5 seconds to lock something has gone
   *  horribly wrong so we just map this to FailedToSignal
   */
  fn lock_with_event_error<'l>(
    mutex: &'l mut LinuxMutex<'e>
  ) -> Result<LinuxLock<'l, 'e>, Error> {
    match mutex.lock(EVENT_MUTEX_TIMEOUT) {
      Ok(lock) => Ok(lock),
      Err(Error::Timeout) => {
        return Err(Error::FailedToUpdateEventSignal);
      },
      Err(error) => {
        return Err(error);
      }
    }
  }

  fn set_signal_value(&mut self, value: u32) -> Result<(), Error> {
    let _lock = Self::lock_with_event_error(&mut self.mutex)?;

    *self.signaled = value;

    unsafe {
      if libc::pthread_cond_broadcast(self.pthread_cond) != 0 {
        return Err(Error::FailedToUpdateEventSignal);
      }
    }
    Ok(())
  }
}

struct CondBuilder {
  attr: libc::pthread_condattr_t,
}

impl CondBuilder {
  pub fn new() -> Result<CondBuilder, Error> {
    let attr : libc::pthread_condattr_t = unsafe {
      let mut attr : libc::pthread_condattr_t = mem::zeroed();


      if libc::pthread_condattr_init(&mut attr) != 0 {
        return Err(Error::FailedToInitializeEvent);
      }
      attr
    };

    Ok(CondBuilder { attr })
  }

  pub fn with_pshared(mut self) -> Result<CondBuilder, Error> {
    unsafe {
      if libc::pthread_condattr_setpshared(&mut self.attr, libc::PTHREAD_PROCESS_SHARED) != 0 {
        return Err(Error::FailedToInitializeEvent);
      }
    }
    Ok(self)
  }

  pub fn build<'t>(self, dst: &mut [u8]) -> Result<(), Error> {
    let pthread_cond : *mut libc::pthread_cond_t =
      dst.as_mut_ptr().cast::<libc::pthread_cond_t>();

    unsafe {
      if libc::pthread_cond_init(pthread_cond, &self.attr) != 0 {
        return Err(Error::FailedToInitializeEvent);
      }
    };
    Ok(())
  }
}

impl Drop for CondBuilder {
  fn drop(&mut self) {
    unsafe {
      // There really is nothing to do if exit code is non zero
      libc::pthread_condattr_destroy(&mut self.attr);
    }
  }
}



const EVENT_MUTEX_TIMEOUT : Duration = Duration::from_secs(5);

impl<'e> EventTrait<'e> for LinuxEvent<'e> {
  fn clear(&mut self) -> Result<(), Error> {
    self.set_signal_value(0)
  }
  fn signal(&mut self) -> Result<(), Error> {
    self.set_signal_value(1)
  }
  fn wait(
    &mut self,
    duration: Duration,
    interrupt: Option<&dyn Fn() -> bool>,
  ) -> Result<(), Error> {
    let lock = Self::lock_with_event_error(&mut self.mutex)?;

    let now = SystemTime::now();
    let abs_timeout = now + duration;
    let time_spec = system_time_to_timespec(abs_timeout)?;

    while *self.signaled == 0 {
      if interrupt.as_ref().map(|i| i()).unwrap_or(false) {
        return Err(Error::Interrupted);
      }
      if SystemTime::now() >= abs_timeout {
        return Err(Error::Timeout);
      }
      unsafe {
        match libc::pthread_cond_timedwait(
          self.pthread_cond,
          lock.mutex.pthread_mutex,
          &time_spec,
        ) {
          0 => { },
          libc::ETIMEDOUT => {
            return Err(Error::Timeout);
          },
          _other => {
            return Err(Error::FailedToWaitForEvent);
          }
        }
      }
    }

    return Ok(())
  }

  fn memory_layout() -> MemoryLayout {
    LinuxMutex::memory_layout()
      .with_memory_layout(pthread_cond_memory_layout())
      .with::<u32>()
  }

  fn initialize<'t>(slicer: SlicerMut<'t>) -> Result<SlicerMut<'t>, Error> {
    let slicer = LinuxMutex::initialize(slicer)?;

    let (slicer, cond_data_mut) = slicer.consume(pthread_cond_memory_layout())?;

    let _ : () = CondBuilder::new()?
      .with_pshared()?
      .build(cond_data_mut)?;

    let signaled = 0u32;
    let slicer = signaled.initialize(slicer)?;

    Ok(slicer)
  }

  fn from_existing_mut(slicer: SlicerMut<'e>) -> Result<(SlicerMut<'e>, Self), Error> {
    let (slicer, mutex) = LinuxMutex::from_existing_mut(slicer)?;

    let (slicer, cond_data_mut) = slicer.consume(pthread_cond_memory_layout())?;

    let pthread_cond : &'e mut libc::pthread_cond_t = {
      let byte_ptr : *mut u8 = cond_data_mut.as_mut_ptr();
      let pthread_cond : *mut libc::pthread_cond_t =
        byte_ptr.cast::<libc::pthread_cond_t>();
      unsafe { &mut *pthread_cond }
    };

    let (slicer, signaled) = u32::map_mut(slicer)?;

    let event = LinuxEvent {
      mutex,
      pthread_cond,
      signaled,
    };

    Ok((slicer, event))
  }
}


fn pthread_mutex_memory_layout() -> MemoryLayout {
  MemoryLayout {
    alignment: mem::align_of::<libc::pthread_mutex_t>(),
    size: mem::size_of::<libc::pthread_mutex_t>(),
  }
}

fn pthread_cond_memory_layout() -> MemoryLayout {
  MemoryLayout {
    alignment: mem::align_of::<libc::pthread_cond_t>(),
    size: mem::size_of::<libc::pthread_cond_t>(),
  }
}

pub struct LinuxPlatform;

impl PlatformTrait for LinuxPlatform {
  type Shm = LinuxShm;
  type Mutex<'m> = LinuxMutex<'m>;
  type Event<'e> = LinuxEvent<'e>;

  fn create_shm(name: Name, size: usize) -> Result<Self::Shm, Error> {
    LinuxShm::create(name, size)
  }

  fn open_shm(name: Name) -> Result<Self::Shm, Error> {
    LinuxShm::open(name)
  }

  fn reborrow_mutex_mut<'b, 'm>(mutex: &'b mut Self::Mutex<'m>) -> Self::Mutex<'b> {
    LinuxMutex { pthread_mutex: mutex.pthread_mutex }
  }

  fn reborrow_event_mut<'b, 'e>(event: &'b mut Self::Event<'e>) -> Self::Event<'b> {
    LinuxEvent {
      mutex: Self::reborrow_mutex_mut(&mut event.mutex),
      pthread_cond: event.pthread_cond,
      signaled: event.signaled,
    }
  }

  fn list_abandoned_shm_names(prefix: &str) -> Vec<Name> {
    use std::collections::HashMap;
    let mut candidates : HashMap<String, Name> = HashMap::new();
    use std::{
      fs,
      path::PathBuf,
    };
    let mut shm_dir = PathBuf::new();
    shm_dir.push("/dev");
    shm_dir.push("shm");

    let Ok(shm_entries) = fs::read_dir(shm_dir) else {
      return Vec::new();
    };

    for entry in shm_entries {
      let Ok(entry) = entry else { continue };
      let Ok(metadata) = entry.metadata() else { continue; };
      if !metadata.is_file() {
        continue;
      }
      if let Some(file_name) = entry.file_name().to_str() {
        if file_name.starts_with(prefix) {
          if let Some(path_str) = entry.path().to_str() {
            if let Ok(name) = Name::new(file_name) {
              candidates.insert(path_str.to_owned(), name);
            }
          }
        }
      }
    }

    let Ok(proc_entries) = fs::read_dir("/proc") else {
      return Vec::new();
    };

    for proc_entry in proc_entries {
      let Ok(proc_entry) = proc_entry else {
        continue;
      };
      for references in ["fd", "map_files"] {
        let mut reference_dir = proc_entry.path().clone();
        reference_dir.push(references);
        let Ok(reference_entries) = fs::read_dir(&reference_dir) else {
          continue;
        };
        for reference_entry in reference_entries {
          let Ok(reference_entry) = reference_entry else {
            continue;
          };

          if let Ok(link_to) = fs::read_link(reference_entry.path()) {
            if let Some(path_str) = link_to.to_str() {
              candidates.remove(path_str);
            }
          }
        }
      }
    }

    candidates.values().map(|c| c.clone()).collect()
  }
}

/**
 *  A mapping holds its own reference to the inode, so a segment whose
 *  descriptor has been closed is still in use. Such a segment is reachable
 *  only through /proc/<pid>/map_files, which is why the abandoned scan cannot
 *  rely on /proc/<pid>/fd alone.
 */
#[test]
fn abandoned_scan_ignores_mapped_without_fd() {
  use std::ffi::CString;

  let name = "bifrost-mapped-without-fd-test";
  let shm_name = CString::new(format!("/{name}")).unwrap();
  const SIZE : usize = 1 << 20;

  let address = unsafe {
    libc::shm_unlink(shm_name.as_ptr());

    let fd = libc::shm_open(
      shm_name.as_ptr(),
      libc::O_CREAT | libc::O_EXCL | libc::O_RDWR,
      0o600,
    );
    assert!(fd >= 0, "shm_open failed");
    assert_eq!(libc::ftruncate(fd, SIZE as libc::off_t), 0);

    let address = libc::mmap(
      std::ptr::null_mut(),
      SIZE,
      libc::PROT_READ | libc::PROT_WRITE,
      libc::MAP_SHARED,
      fd,
      0,
    );
    assert_ne!(address, libc::MAP_FAILED);

    assert_eq!(libc::close(fd), 0);

    address
  };

  let abandoned = LinuxPlatform::list_abandoned_shm_names(name);
  let listed : Vec<String> = abandoned
    .iter()
    .filter_map(|name| name.to_str().ok())
    .map(String::from)
    .collect();

  unsafe {
    libc::munmap(address, SIZE);
    libc::shm_unlink(shm_name.as_ptr());
  }

  assert!(
    !listed.iter().any(|listed_name| listed_name == name),
    "a live mapping was reported as abandoned: {listed:?}"
  );
}
