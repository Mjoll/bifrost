use std::num::TryFromIntError;

use napi::bindgen_prelude::ArrayBuffer;
use napi_derive::napi;

pub enum FromJsError {
  TryFromIntError(TryFromIntError),
  UnknownPixelFormat(String),
  UnknownFieldOrder(String),
  UnknownAudioFormat(String),
}

impl From<TryFromIntError> for FromJsError {
  fn from(value: TryFromIntError) -> Self {
    FromJsError::TryFromIntError(value)
  }
}

pub enum ToJsError {
  TryFromIntError(TryFromIntError),
}

impl From<TryFromIntError> for ToJsError {
  fn from(value: TryFromIntError) -> Self {
    ToJsError::TryFromIntError(value)
  }
}

#[napi(object)]
pub struct Fraction {
  pub numerator: i64,
  pub denominator: i64,
}

#[napi(object)]
pub struct Resolution {
  pub width: i64,
  pub height: i64,
  pub pixel_aspect_ratio: Fraction,
}

#[napi(object)]
pub struct VideoInfo {
  pub resolution: Resolution,
  pub pixel_format: String,
  pub field_order: String,
}

#[napi(object)]
pub struct AudioInfo {
  pub sample_rate: i64,
  pub channel_count: i64,
  pub format: String,
}

#[napi(object, use_nullable = true)]
pub struct FrameInfo {
  pub frame_rate: Fraction,
  pub video: Option<VideoInfo>,
  pub audio: Option<AudioInfo>,
}

#[napi(object)]
pub struct VideoBuffer<'env> {
  pub bytes: ArrayBuffer<'env>,
}

#[napi(object)]
pub struct AudioBuffer<'env> {
  pub bytes: ArrayBuffer<'env>,
  pub sample_offset: i64,
  pub sample_count: i64,
}

pub fn num_cast<U, T: TryFrom<U, Error = TryFromIntError>>(value: U) -> Result<T, FromJsError> {
  Ok(value.try_into()?)
}

impl TryFrom<Fraction> for bifrost_frames::Fraction {
  type Error = FromJsError;
  fn try_from(value: Fraction) -> Result<Self, Self::Error> {
    Ok(bifrost_frames::Fraction {
      numerator: value.numerator.try_into()?,
      denominator: value.denominator.try_into()?,
    })
  }
}

impl TryFrom<bifrost_frames::Fraction> for Fraction {
  type Error = ToJsError;
  fn try_from(value: bifrost_frames::Fraction) -> Result<Self, Self::Error> {
    Ok(Fraction {
      numerator: value.numerator.into(),
      denominator: value.denominator.into(),
    })
  }
}

impl TryFrom<Resolution> for bifrost_frames::Resolution {
  type Error = FromJsError;
  fn try_from(value: Resolution) -> Result<Self, Self::Error> {
    Ok(bifrost_frames::Resolution {
      width: value.width.try_into()?,
      height: value.height.try_into()?,
      pixel_aspect_ratio: value.pixel_aspect_ratio.try_into()?,
    })
  }
}

impl TryFrom<bifrost_frames::Resolution> for Resolution {
  type Error = ToJsError;
  fn try_from(value: bifrost_frames::Resolution) -> Result<Self, Self::Error> {
    Ok(Resolution {
      width: value.width.into(),
      height: value.height.into(),
      pixel_aspect_ratio: value.pixel_aspect_ratio.try_into()?,
    })
  }
}

fn pixel_format_from_string(s: String) -> Result<bifrost_frames::PixelFormat, FromJsError> {
  Ok(match s.as_ref() {
    "rgba8" => bifrost_frames::PixelFormat::RGBA8,
    "rgba16" => bifrost_frames::PixelFormat::RGBA16,
    "yuv420p8" => bifrost_frames::PixelFormat::YUV420P8,
    "yuv420p10" => bifrost_frames::PixelFormat::YUV420P10,
    "yuv420p12" => bifrost_frames::PixelFormat::YUV420P12,
    "yuv422p8" => bifrost_frames::PixelFormat::YUV422P8,
    "yuv422p10" => bifrost_frames::PixelFormat::YUV422P10,
    "yuv422p12" => bifrost_frames::PixelFormat::YUV422P12,
    _ => return Err(FromJsError::UnknownPixelFormat(s)),
  })
}

fn pixel_format_to_string(pixel_format: bifrost_frames::PixelFormat) -> &'static str {
  match pixel_format {
    bifrost_frames::PixelFormat::RGBA8 => "rgba8",
    bifrost_frames::PixelFormat::RGBA16 => "rgba16",
    bifrost_frames::PixelFormat::YUV420P8 => "yuv420p8",
    bifrost_frames::PixelFormat::YUV420P10 => "yuv420p10",
    bifrost_frames::PixelFormat::YUV420P12 => "yuv420p12",
    bifrost_frames::PixelFormat::YUV422P8 => "yuv422p8",
    bifrost_frames::PixelFormat::YUV422P10 => "yuv422p10",
    bifrost_frames::PixelFormat::YUV422P12 => "yuv422p12",
  }
}

fn field_order_from_string(s: String) -> Result<bifrost_frames::FieldOrder, FromJsError> {
  Ok(match s.as_ref() {
    "progressive" => bifrost_frames::FieldOrder::Progressive,
    "top_field_first" => bifrost_frames::FieldOrder::TopFieldFirst,
    "bottom_field_first" => bifrost_frames::FieldOrder::BottomFieldFirst,
    _ => return Err(FromJsError::UnknownFieldOrder(s)),
  })
}

fn field_order_to_string(field_order: bifrost_frames::FieldOrder) -> &'static str {
  match field_order {
    bifrost_frames::FieldOrder::Progressive => "progressive",
    bifrost_frames::FieldOrder::TopFieldFirst => "top_field_first",
    bifrost_frames::FieldOrder::BottomFieldFirst => "bottom_field_first",
  }
}

impl TryFrom<VideoInfo> for bifrost_frames::VideoInfo {
  type Error = FromJsError;
  fn try_from(value: VideoInfo) -> Result<Self, Self::Error> {
    Ok(bifrost_frames::VideoInfo {
      resolution: value.resolution.try_into()?,
      pixel_format: pixel_format_from_string(value.pixel_format)?,
      field_order: field_order_from_string(value.field_order)?,
    })
  }
}

impl TryFrom<bifrost_frames::VideoInfo> for VideoInfo {
  type Error = ToJsError;
  fn try_from(value: bifrost_frames::VideoInfo) -> Result<Self, Self::Error> {
    Ok(VideoInfo {
      resolution: value.resolution.try_into()?,
      pixel_format: pixel_format_to_string(value.pixel_format).to_string(),
      field_order: field_order_to_string(value.field_order).to_string(),
    })
  }
}

fn audio_format_from_string(s: String) -> Result<bifrost_frames::AudioFormat, FromJsError> {
  Ok(match s.as_ref() {
    "s16" => bifrost_frames::AudioFormat::S16,
    "f32" => bifrost_frames::AudioFormat::F32,
    _ => return Err(FromJsError::UnknownAudioFormat(s)),
  })
}

fn audio_format_to_string(format: bifrost_frames::AudioFormat) -> &'static str {
  match format {
    bifrost_frames::AudioFormat::S16 => "s16",
    bifrost_frames::AudioFormat::F32 => "f32",
  }
}

impl TryFrom<AudioInfo> for bifrost_frames::AudioInfo {
  type Error = FromJsError;
  fn try_from(value: AudioInfo) -> Result<Self, Self::Error> {
    Ok(bifrost_frames::AudioInfo {
      sample_rate: value.sample_rate.try_into()?,
      channel_count: value.channel_count.try_into()?,
      format: audio_format_from_string(value.format)?,
    })
  }
}

impl TryFrom<bifrost_frames::AudioInfo> for AudioInfo {
  type Error = ToJsError;
  fn try_from(value: bifrost_frames::AudioInfo) -> Result<Self, Self::Error> {
    Ok(AudioInfo {
      sample_rate: value.sample_rate.into(),
      channel_count: value.channel_count.into(),
      format: audio_format_to_string(value.format).to_string(),
    })
  }
}

impl TryFrom<FrameInfo> for bifrost_frames::FrameInfo {
  type Error = FromJsError;
  fn try_from(value: FrameInfo) -> Result<Self, Self::Error> {
    Ok(bifrost_frames::FrameInfo {
      frame_rate: value.frame_rate.try_into()?,
      video: value.video.map(|v| v.try_into()).transpose()?,
      audio: value.audio.map(|a| a.try_into()).transpose()?,
    })
  }
}

impl TryFrom<bifrost_frames::FrameInfo> for FrameInfo {
  type Error = ToJsError;
  fn try_from(value: bifrost_frames::FrameInfo) -> Result<Self, Self::Error> {
    Ok(FrameInfo {
      frame_rate: value.frame_rate.try_into()?,
      video: value.video.map(|v| v.try_into()).transpose()?,
      audio: value.audio.map(|a| a.try_into()).transpose()?,
    })
  }
}


