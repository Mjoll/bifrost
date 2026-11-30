use std::time::Duration;

use napi::{
  bindgen_prelude::{
    Error,
    Reference,
    Function,
    Env,
    ArrayBuffer,
  },
  threadsafe_function::ThreadsafeFunctionCallMode,
};
use napi_derive::napi;

mod internal;
mod js_objects;
use js_objects::{
  num_cast,
  AudioBuffer,
  FrameInfo,
  FromJsError,
  ToJsError,
  VideoBuffer,
};

impl From<FromJsError> for Error {
  fn from(value: FromJsError) -> Self {
    match value {
      FromJsError::TryFromIntError(inner) => {
        Error::from_reason(format!("Bad numeric value: {:?}", inner))
      },
      FromJsError::UnknownPixelFormat(value) => {
        Error::from_reason(format!("Unknown pixel format: {}", value))
      },
      FromJsError::UnknownFieldOrder(value) => {
        Error::from_reason(format!("Unknown field order: {}", value))
      },
      FromJsError::UnknownAudioFormat(value) => {
        Error::from_reason(format!("Unknown audio format: {}", value))
      },
    }
  }
}

impl From<ToJsError> for Error {
  fn from(value: ToJsError) -> Self {
    match value {
      ToJsError::TryFromIntError(inner) => {
        Error::from_reason(format!("Bad numeric value: {:?}", inner))
      },
    }
  }
}

#[napi]
pub struct LockedBifrostFrame {
  internal: internal::LockedBifrostFrame,
  frame: Reference<BifrostFrame>,
}

#[napi]
impl LockedBifrostFrame {
  #[napi]
  pub fn release(&mut self) -> Result<(), Error> {
    let frame = self.internal.unlock()?;
    self.frame.internal = frame;
    Ok(())
  }

  #[napi]
  pub fn frame_number(&mut self) -> Result<i64, Error> {
    Ok(num_cast(self.internal.frame_number()?)?)
  }

  #[napi]
  pub fn set_frame_number(&mut self, frame_number: i64) -> Result<(), Error> {
    self.internal.set_frame_number(num_cast(frame_number)?)?;
    Ok(())
  }

  #[napi]
  pub fn video(&mut self, env: &Env) -> Result<Option<VideoBuffer<'_>>, Error> {
    if let Some(video) = self.internal.video()? {
      let bytes = unsafe {
        ArrayBuffer::from_external(
          env,
          video.buffer.as_mut_ptr(),
          video.buffer.len(),
          (),
          |_, _| { }
        )?
      };
      Ok(Some(VideoBuffer { bytes }))
    } else {
      Ok(None)
    }
  }

  #[napi]
  pub fn audio(&mut self, env: &Env) -> Result<Option<AudioBuffer<'_>>, Error> {
    if let Some(audio) = self.internal.audio()? {
      let sample_offset : i64 = num_cast(audio.sample_offset)?;
      let sample_count : i64 = num_cast(audio.sample_count)?;
      let bytes = unsafe {
        ArrayBuffer::from_external(
          env,
          audio.buffer.as_mut_ptr(),
          audio.buffer.len(),
          (),
          |_, _| { }
        )?
      };
      Ok(Some(AudioBuffer {
        bytes,
        sample_offset,
        sample_count,
      }))
    } else {
      Ok(None)
    }
  }
}

#[napi(discriminant = "type", discriminant_case = "kebab-case")]
pub enum FrameCloseResult {
  Ok,
  Error {
    error_message: String,
  }
}


#[napi]
pub struct BifrostFrame {
  internal: internal::BifrostFrame,
  async_stream: Reference<AsyncStream>,
}

#[napi]
impl BifrostFrame {
  #[napi]
  pub fn info(&mut self) -> Result<FrameInfo, Error> {
    let info = self.internal.info()?;
    Ok(info.try_into()?)
  }

  #[napi]
  pub fn lock(&mut self, this: Reference<BifrostFrame>) -> Result<LockedBifrostFrame, Error> {
    let internal = self.internal.lock()?;
    Ok(LockedBifrostFrame { internal, frame: this })
  }

  #[napi]
  pub fn close(&mut self, callback: Function<'static, FrameCloseResult>) -> Result<(), Error> {
    let tsfn = callback.build_threadsafe_function().build()?;
    self.async_stream.internal.release_frame(
      &mut self.internal,
      move |result| {
        let frame_close_result = match result {
          Ok(()) => FrameCloseResult::Ok,
          Err(error) => FrameCloseResult::Error {
            error_message: internal::bifrost_error_to_string(error),
          }
        };
        tsfn.call(frame_close_result, ThreadsafeFunctionCallMode::Blocking);
      }
    )?;
    Ok(())
  }
}

#[napi(discriminant = "type", discriminant_case = "kebab-case", object_from_js = false)]
pub enum AllocateResult {
  Ok {
    frame: BifrostFrame,
  },
  Error {
    error_message: String,
  }
}

#[napi(discriminant = "type", discriminant_case = "kebab-case")]
pub enum ReleaseFrameResult {
  Ok,
  Error {
    error_message: String,
  }
}

#[napi(discriminant = "type", discriminant_case = "kebab-case")]
pub enum PushResult {
  Ok,
  Error {
    error_message: String,
  }
}

#[napi(discriminant = "type", discriminant_case = "kebab-case", object_from_js = false, use_nullable = true)]
pub enum PopResult {
  Ok {
    frame: Option<BifrostFrame>,
  },
  Error {
    error_message: String,
  }
}

#[napi(discriminant = "type", discriminant_case = "kebab-case")]
pub enum WaitUntilDrainedResult {
  Ok,
  Error {
    error_message: String,
  }
}

impl From<internal::Error> for Error {
  fn from(value: internal::Error) -> Self {
    use internal::Error::*;
    match value {
      General(message) => Error::from_reason(message),
      AsyncStreamIsClosed => Error::from_reason("AsyncStream is closed"),
      FrameLocked => Error::from_reason("BifrostFrame is locked"),
      FrameClosed => Error::from_reason("BifrostFrame is closed"),
      LockReleased => Error::from_reason("BifrostFrameLock is released"),
    }
  }
}

#[napi]
pub struct AsyncStream {
  internal: internal::AsyncStream,
}

#[napi]
impl AsyncStream {
  #[napi(factory)]
  pub fn create(name: String, queue_size: i32, pool_size: i32) -> Result<Self, Error> {
    let internal = internal::AsyncStream::create(name, queue_size, pool_size)?;
    Ok(AsyncStream { internal })
  }

  #[napi(factory)]
  pub fn open(name: String) -> Result<Self, Error> {
    let internal = internal::AsyncStream::open(name)?;
    Ok(AsyncStream { internal })
  }

  #[napi]
  pub fn allocate(&mut self, this: Reference<AsyncStream>, frame_info: FrameInfo, callback: Function<'static, AllocateResult>) -> Result<(), Error> {
    let frame_info : bifrost_frames::FrameInfo = frame_info.try_into()?;
    let mut this = Some(this);
    let tsfn = callback
      .build_threadsafe_function::<Result<internal::BifrostFrame, bifrost_frames::Error>>()
      .build_callback(move |ctx| {
        Ok(match ctx.value {
          Ok(internal) => {
            AllocateResult::Ok {
              frame: BifrostFrame {
                internal,
                async_stream: this.take().expect("Expected a single callback"),
              },
            }
          },
          Err(error) => {
            AllocateResult::Error {
              error_message: internal::bifrost_error_to_string(error),
            }
          }
        })
      })?;

    self.internal.allocate(
      frame_info,
      move |result| {
        tsfn.call(result, ThreadsafeFunctionCallMode::Blocking);
      }
    )?;
    Ok(())
  }

  #[napi]
  pub fn push(
    &mut self,
    frame: &mut BifrostFrame,
    timeout_ms: i64,
    callback: Function<'static, PushResult>
  ) -> Result<(), Error> {
    let timeout_ms : u64 = num_cast(timeout_ms)?;
    let tsfn = callback.build_threadsafe_function().build()?;
    self.internal.push(
      &mut frame.internal,
      Duration::from_millis(timeout_ms),
      move |result| {
        let push_result = match result {
          Ok(()) => PushResult::Ok,
          Err(error) => PushResult::Error {
            error_message: internal::bifrost_error_to_string(error),
          }
        };
        tsfn.call(push_result, ThreadsafeFunctionCallMode::Blocking);
      }
    )?;
    Ok(())
  }

  #[napi]
  pub fn pop(
    &mut self,
    this: Reference<AsyncStream>,
    timeout_ms: i64,
    callback: Function<'static, PopResult>
  ) -> Result<(), Error> {
    let timeout_ms : u64 = num_cast(timeout_ms)?;
    let mut this = Some(this);
    let tsfn = callback
      .build_threadsafe_function::<Result<Option<internal::BifrostFrame>, bifrost_frames::Error>>()
      .build_callback(move |ctx| {
        Ok(match ctx.value {
          Ok(frame) => PopResult::Ok {
            frame: frame.map(|internal| BifrostFrame {
              internal,
              async_stream: this.take().expect("Expected callback only once"),
            }),
          },
          Err(error) => PopResult::Error {
            error_message: internal::bifrost_error_to_string(error),
          }
        })
      })?;
    self.internal.pop(
      Duration::from_millis(timeout_ms),
      move |result| {
        tsfn.call(result, ThreadsafeFunctionCallMode::Blocking);
      }
    )?;
    Ok(())
  }

  #[napi]
  pub fn wait_until_drained(
    &mut self,
    timeout_ms: i64,
    callback: Function<'static, WaitUntilDrainedResult>
  ) -> Result<(), Error> {
    let timeout_ms : u64 = num_cast(timeout_ms)?;
    let tsfn = callback.build_threadsafe_function().build()?;
    self.internal.wait_until_drained(
      Duration::from_millis(timeout_ms),
      move |result| {
        let wait_until_drained_result = match result {
          Ok(()) => WaitUntilDrainedResult::Ok,
          Err(error) => WaitUntilDrainedResult::Error {
            error_message: internal::bifrost_error_to_string(error),
          }
        };
        tsfn.call(wait_until_drained_result, ThreadsafeFunctionCallMode::Blocking);
      }
    )?;
    Ok(())
  }

  #[napi]
  pub fn close(&mut self) -> Result<(), Error> {
    self.internal.close()?;
    Ok(())
  }
}

#[napi]
pub fn list_abandoned_shm_names(prefix: String) -> Vec<String> {
  bifrost::list_abandoned_shm_names(&prefix)
    .into_iter()
    .filter_map(|name| name.to_str().map(|s| s.to_owned()).ok())
    .collect()
}

#[napi]
pub fn delete_shm(name: String) -> Result<(), Error> {
  Ok(internal::delete_shm(name)?)
}
