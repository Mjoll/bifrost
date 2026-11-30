/**
 *  Internal module defines internal representations of all objects exposed as
 *  JavaScript objects. These all follow the same pattern in that they are
 *  enums. The reason they have to be defined like this is that on the
 *  javascript side the object still remains even after close. For instance:
 *
 *    const frame = get_frame();
 *    frame.close();
 *    frame.close();
 *
 *  Since Javascript does not have move semantics the internal frame state
 *  has to switch from BifrostFrame::Allocated to BifrostFrame::Closed. The
 *  second attempt at closing will throw an exception saying the frame is
 *  already closed.
 *
 *  This module also have its own error type which gets translated to a
 *  NAPI error in the top layer for easy error handling.
 *
 */

use std::{
  mem,
  time::Duration,
};

#[derive(Debug)]
pub enum Error {
  General(String),
  AsyncStreamIsClosed,
  FrameClosed,
  FrameLocked,
  LockReleased,
}

pub fn bifrost_error_to_string(value: bifrost_frames::Error) -> String {
  use bifrost_frames::Error::*;
  match value {
    ShmError(inner) => {
      format!("Shared memory error: {:?}", inner)
    },
    OutOfMemory => "Out of memory".to_string(),
    BadEnumValue => "Bad enum value".to_string(),
    NotFound => "Shared memory not found".to_string(),
    AlreadyExists => "Shared memory already exists".to_string(),
    NotAFrame => "Not a frame".to_string(),
    BadResolution(resolution) => format!("Bad resolution: {:?}", resolution),
    BadFrameRate(fps) => format!("Bad frame rate: {:?}", fps),
    BadSampleRate(sample_rate) => format!("Bad sample rate: {}", sample_rate),
    NotAFrameQueue => "Not a frame queue".to_string(),
    NotAStream => "Not a stream".to_string(),
    Timeout => "Timeout".to_string(),
    QueueClosed => "Queue is closed".to_string(),
    StreamFormatChange => "Stream format changed".to_string(),
    CorruptStream => "Corrupt stream".to_string(),
    Interrupted => "Interrupted".to_string(),
    AsyncStreamThreadDead => "AsyncStream thread died".to_string(),
  }
}

impl From<bifrost::Error> for Error {
  fn from(value: bifrost::Error) -> Self {
    Error::General(bifrost_error_to_string(bifrost_frames::Error::ShmError(value)))
  }
}

impl From<bifrost_frames::Error> for Error {
  fn from(value: bifrost_frames::Error) -> Self {
    Error::General(bifrost_error_to_string(value))
  }
}

pub enum BifrostFrame {
  Allocated(bifrost_frames::Frame),
  Closed,
  Locked,
}

impl BifrostFrame {
  fn take(&mut self, next: BifrostFrame) -> Result<bifrost_frames::Frame, Error> {
    match self {
      BifrostFrame::Allocated(_) => {
        match mem::replace(self, next) {
          BifrostFrame::Allocated(frame) => Ok(frame),
          _ => unreachable!(),
        }
      }
      BifrostFrame::Closed => Err(Error::FrameClosed),
      BifrostFrame::Locked => Err(Error::FrameLocked),
    }
  }

  pub fn close(&mut self) -> Result<bifrost_frames::Frame, Error>  {
    Ok(self.take(BifrostFrame::Closed)?)
  }

  fn inner(&mut self) -> Result<&mut bifrost_frames::Frame, Error> {
    match self {
      BifrostFrame::Allocated(frame) => Ok(frame),
      BifrostFrame::Closed => Err(Error::FrameClosed),
      BifrostFrame::Locked => Err(Error::FrameLocked),
    }
  }

  pub fn info(&mut self) -> Result<bifrost_frames::FrameInfo, Error> {
    Ok(self.inner()?.info()?)
  }

  pub fn lock(&mut self) -> Result<LockedBifrostFrame, Error>  {
    let mut frame = self.take(BifrostFrame::Locked)?;
    // Frames are not expected to be held for longer than the time needed to
    // write / read. Also the frame queue does attempt at some level to
    // transfer ownership of frames between processes. So it is unlikely
    // that a frame is held for more than 5 seconds unless it is this process
    // but the moving of the frame when locking prevents this.
    let lock = frame.lock_mut(Duration::from_secs(5))?;

    let static_lock : bifrost_frames::FrameLockMut<'static> = unsafe {
      // SAFETY: The lifetime of the lock maps to the shared memory array which
      // will not move nor be released as long as frame stays alive. The
      // lifetime also protects from making multiple mutable locks to the same
      // frame at the same time. Since we are moving the frame out of the
      // BifrostFrame when locking the API prevents this.
      mem::transmute(lock)
    };

    let locked_frame = LockedBifrostFrame::Locked {
      frame,
      lock: static_lock,
    };
    Ok(locked_frame)
  }
}

pub enum LockedBifrostFrame {
  Locked {
    lock: bifrost_frames::FrameLockMut<'static>,
    frame: bifrost_frames::Frame,
  },
  Unlocked,
}

impl LockedBifrostFrame {
  pub fn unlock(&mut self) -> Result<BifrostFrame, Error> {
    let mut state = LockedBifrostFrame::Unlocked;
    mem::swap(&mut state, self);
    match state {
      LockedBifrostFrame::Locked { lock, frame } => {
        drop(lock);
        Ok(BifrostFrame::Allocated(frame))
      },
      LockedBifrostFrame::Unlocked => {
        Err(Error::LockReleased)
      }
    }
  }

  fn lock_mut(&mut self) -> Result<&mut bifrost_frames::FrameLockMut<'static>, Error> {
    match self {
      LockedBifrostFrame::Locked { lock, .. } => {
        Ok(lock)
      },
      LockedBifrostFrame::Unlocked => {
        Err(Error::LockReleased)
      }
    }
  }

  pub fn frame_number(&mut self) -> Result<u64, Error> {
    let lock = self.lock_mut()?;
    Ok(lock.frame_number())
  }

  pub fn set_frame_number(&mut self, frame_number: u64) -> Result<(), Error> {
    let lock = self.lock_mut()?;
    lock.set_frame_number(frame_number);
    Ok(())
  }

  pub fn video(&mut self) -> Result<Option<bifrost_frames::VideoFrameMut<'_>>, Error> {
    let lock = self.lock_mut()?;
    Ok(lock.video()?)
  }

  pub fn audio(&mut self) -> Result<Option<bifrost_frames::AudioFrameMut<'_>>, Error> {
    let lock = self.lock_mut()?;
    Ok(lock.audio()?)
  }
}

pub enum AsyncStream {
  Open {
    async_stream: bifrost_frames::AsyncStream
  },
  Closed,
}

impl AsyncStream {
  pub fn create(name: String, queue_size: i32, pool_size: i32) -> Result<Self, Error> {
    let stream = bifrost_frames::Stream::new(&name, queue_size as usize, pool_size as usize)?;
    let async_stream = bifrost_frames::AsyncStream::new(stream)?;
    Ok(AsyncStream::Open { async_stream })
  }

  pub fn open(name: String) -> Result<Self, Error> {
    let stream = bifrost_frames::Stream::open(&name)?;
    let async_stream = bifrost_frames::AsyncStream::new(stream)?;
    Ok(AsyncStream::Open { async_stream })
  }

  fn inner(&mut self) -> Result<&mut bifrost_frames::AsyncStream, Error> {
    match self {
      AsyncStream::Open { async_stream } => Ok(async_stream),
      AsyncStream::Closed => {
        Err(Error::AsyncStreamIsClosed)
      }
    }
  }

  pub fn close(&mut self) -> Result<(), Error> {
    let mut state = AsyncStream::Closed;
    mem::swap(&mut state, self);
    match state {
      AsyncStream::Open { async_stream } => {
        drop(async_stream);
        Ok(())
      },
      AsyncStream::Closed => {
        Err(Error::AsyncStreamIsClosed)
      }
    }
  }

  pub fn allocate<F>(
    &mut self,
    frame_info: bifrost_frames::FrameInfo,
    callback: F,
  ) -> Result<(), Error>
    where F: FnOnce(Result<BifrostFrame, bifrost_frames::Error>) + Send + Sync + 'static
  {
    let async_stream = self.inner()?;
    async_stream.allocate(frame_info, move |frame| {
      match frame {
        Ok(frame) => {
          callback(Ok(BifrostFrame::Allocated(frame)))
        },
        Err(error) => {
          callback(Err(error))
        }
      };
    })?;
    Ok(())
  }

  pub fn release_frame<F>(
    &mut self,
    frame: &mut BifrostFrame,
    callback: F,
  ) -> Result<(), Error>
    where F: FnOnce(Result<(), bifrost_frames::Error>) + Send + Sync + 'static
  {
    match self.inner() {
      Ok(async_stream) => {
        let frame = frame.close()?;
        async_stream.release_frame(frame, move |result| {
          callback(result)
        })?;
        Ok(())
      },
      Err(Error::AsyncStreamIsClosed) => {
        frame.close()?;
        // The stream is closed. No point in recycling the frame. Let's just
        // drop it and clean it up here.
        Ok(())
      },
      Err(other) => {
        return Err(other);
      }
    }
  }

  pub fn push<F>(
    &mut self,
    frame: &mut BifrostFrame,
    timeout: Duration,
    callback: F,
  ) -> Result<(), Error>
    where F: FnOnce(Result<(), bifrost_frames::Error>) + Send + Sync + 'static
  {
    let async_stream = self.inner()?;
    let frame = frame.close()?;
    async_stream.push(frame, timeout, move |result| {
      callback(result)
    })?;
    Ok(())
  }

  pub fn pop<F>(
    &mut self,
    timeout: Duration,
    callback: F,
  ) -> Result<(), Error>
    where F: FnOnce(Result<Option<BifrostFrame>, bifrost_frames::Error>) + Send + Sync + 'static
  {
    let async_stream = self.inner()?;
    async_stream.pop(timeout, move |frame| {
      match frame {
        Ok(frame) => {
          callback(Ok(frame.map(|frame| BifrostFrame::Allocated(frame))))
        },
        Err(error) => {
          callback(Err(error))
        }
      };
    })?;
    Ok(())
  }

  pub fn wait_until_drained<F>(
    &mut self,
    timeout: Duration,
    callback: F,
  ) -> Result<(), Error>
    where F: FnOnce(Result<(), bifrost_frames::Error>) + Send + Sync + 'static
  {
    let async_stream = self.inner()?;
    async_stream.wait_until_drained(timeout, move |result| {
      callback(result)
    })?;
    Ok(())
  }
}

pub fn delete_shm(name: String) -> Result<(), Error> {
  let name = bifrost::Name::new(&name)?;
  bifrost::delete_shm(name)?;
  Ok(())
}
