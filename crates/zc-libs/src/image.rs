//! Image probing, resizing and the size ladder that prepares an image for a model.
//!
//! Ports `apps/zcode-cli/packages/adapters/src/image/` (`jimp-compression.ts`, `jimp-media.ts`,
//! `image-budget.ts`, `webp-passthrough.ts` and `resizeToFit` of `index.ts`) on top of the `image`
//! crate (PNG, JPEG, GIF and WebP decoding; PNG, JPEG and GIF encoding).
//!
//! The decisions and limits of the TypeScript are reproduced exactly: the JPEG quality steps
//! `[80, 60, 40, 20]`, the progressive scale factors `[0.75, 0.5, 0.25]`, the aggressive maximum
//! edges `[1000, 800, 600, 400, 300, 200]`, the order in which candidates are tried, the budget
//! test (raw bytes, base64 length, optional token estimate), `scaleToFit`'s rounding, the WebP
//! passthrough and the error codes and messages. Byte-identical output with Jimp is not a goal:
//! the encoders and the bicubic filter differ, so a candidate that is a few bytes over a budget in
//! one implementation may fit in the other.
//!
//! Differences: BMP and TIFF are not decoded (Jimp reads them; the `image` features here are PNG,
//! JPEG, GIF and WebP). `image/gif` candidates are re-encoded with the `image` crate's GIF
//! encoder (first frame only, like Jimp).

use std::fmt;
use std::io::Cursor;

use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::{self, FilterType};
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, Frame, ImageDecoder, ImageEncoder, ImageReader, RgbaImage,
};
use zc_rt::{CancelReason, CancelToken, RtError};

use crate::codec::base64_encoded_len;

/// JPEG qualities tried in turn (`JPEG_QUALITY_STEPS`).
pub const JPEG_QUALITY_STEPS: [u8; 4] = [80, 60, 40, 20];
/// Fractions of the bounded longest edge tried after the bounded image (`PROGRESSIVE_SCALE_FACTORS`).
pub const PROGRESSIVE_SCALE_FACTORS: [f64; 3] = [0.75, 0.5, 0.25];
/// Last-resort longest edges (`AGGRESSIVE_JPEG_MAX_EDGES`), each tried at quality 20.
pub const AGGRESSIVE_JPEG_MAX_EDGES: [u32; 6] = [1000, 800, 600, 400, 300, 200];
/// Smallest edge a progressive step may produce (`MIN_IMAGE_EDGE`).
pub const MIN_IMAGE_EDGE: u32 = 1;
/// Jimp's default JPEG quality when none is given.
pub const DEFAULT_JPEG_QUALITY: u8 = 100;
/// The default of `tokenToBase64CharRatio`.
pub const DEFAULT_TOKEN_TO_BASE64_CHAR_RATIO: f64 = 0.125;

/// The raster formats this module reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// `image/png`
    Png,
    /// `image/jpeg`
    Jpeg,
    /// `image/gif`
    Gif,
    /// `image/webp`
    Webp,
}

impl ImageFormat {
    /// The media type.
    pub fn media_type(self) -> &'static str {
        match self {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Gif => "image/gif",
            ImageFormat::Webp => "image/webp",
        }
    }
}

/// `detectImageMediaType`: the format named by the first bytes, if any.
pub fn detect_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(b"GIF") {
        Some(ImageFormat::Gif)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

/// `normalizeMediaType`: lower case, `image/jpg` is `image/jpeg`, anything that is not PNG, JPEG,
/// GIF or WebP is `image/png`.
pub fn normalize_media_type(value: &str) -> &'static str {
    match value.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "image/jpeg",
        "image/gif" => "image/gif",
        "image/webp" => "image/webp",
        _ => "image/png",
    }
}

/// What can go wrong; the variants are the `ImageProcessorErrorCode`s of the contracts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    /// The data is empty.
    Empty,
    /// A limit in the request is not a positive finite number.
    InvalidRequest(String),
    /// The data could not be decoded or an encoder failed. `message` is the text of the
    /// TypeScript error (`Unable to decode image data`), `cause` the underlying library error.
    ProcessingFailed {
        /// The message.
        message: String,
        /// The cause, when there is one.
        cause: Option<String>,
    },
    /// Nothing on the ladder fits the budget.
    TooLarge(String),
    /// Valid but not possible with this processor (a WebP over budget).
    Unsupported(String),
    /// The cancel token fired (`Image resize was cancelled`).
    Cancelled(CancelReason),
}

impl ImageError {
    /// The `ImageProcessorErrorCode` string (`cancelled` has no code in the TypeScript).
    pub fn code(&self) -> &'static str {
        match self {
            ImageError::Empty => "empty",
            ImageError::InvalidRequest(_) => "invalid_request",
            ImageError::ProcessingFailed { .. } => "processing_failed",
            ImageError::TooLarge(_) => "too_large",
            ImageError::Unsupported(_) => "unsupported",
            ImageError::Cancelled(_) => "cancelled",
        }
    }

    /// True for `Cancelled`.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, ImageError::Cancelled(_))
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageError::Empty => f.write_str("Image file is empty (0 bytes)"),
            ImageError::Cancelled(_) => f.write_str("Image resize was cancelled"),
            ImageError::ProcessingFailed { message, .. } => f.write_str(message),
            ImageError::InvalidRequest(text)
            | ImageError::TooLarge(text)
            | ImageError::Unsupported(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for ImageError {}

impl ImageError {
    fn failed(message: &str, cause: impl fmt::Display) -> ImageError {
        ImageError::ProcessingFailed {
            message: message.to_string(),
            cause: Some(cause.to_string()),
        }
    }
}

impl From<RtError> for ImageError {
    fn from(err: RtError) -> Self {
        match err {
            RtError::Cancelled(reason) => ImageError::Cancelled(reason),
            other => ImageError::failed("Image processing failed", other),
        }
    }
}

/// Facts about an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    /// The format.
    pub format: ImageFormat,
    /// Width in pixels, after the EXIF orientation is applied.
    pub width: u32,
    /// Height in pixels, after the EXIF orientation is applied.
    pub height: u32,
}

fn processing_failed(err: impl fmt::Display) -> ImageError {
    ImageError::failed("Unable to decode image data", err)
}

fn format_of(reader_format: Option<image::ImageFormat>) -> Option<ImageFormat> {
    match reader_format? {
        image::ImageFormat::Png => Some(ImageFormat::Png),
        image::ImageFormat::Jpeg => Some(ImageFormat::Jpeg),
        image::ImageFormat::Gif => Some(ImageFormat::Gif),
        image::ImageFormat::WebP => Some(ImageFormat::Webp),
        _ => None,
    }
}

/// Reads the format and the size from the headers without decoding the pixels.
pub fn probe(bytes: &[u8]) -> Result<ImageInfo, ImageError> {
    if bytes.is_empty() {
        return Err(ImageError::Empty);
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(processing_failed)?;
    let guessed = format_of(reader.format());
    let mut decoder = reader.into_decoder().map_err(processing_failed)?;
    let (mut width, mut height) = decoder.dimensions();
    if let Ok(orientation) = decoder.orientation()
        && swaps_axes(orientation)
    {
        std::mem::swap(&mut width, &mut height);
    }
    let format = detect_format(bytes)
        .or(guessed)
        .ok_or_else(|| ImageError::Unsupported("Unsupported image format".to_string()))?;
    Ok(ImageInfo {
        format,
        width,
        height,
    })
}

fn swaps_axes(orientation: Orientation) -> bool {
    matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// Decodes to RGBA 8-bit (Jimp's bitmap), applying the EXIF orientation like Jimp does.
fn decode(bytes: &[u8]) -> Result<RgbaImage, ImageError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(processing_failed)?;
    let mut decoder = reader.into_decoder().map_err(processing_failed)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(processing_failed)?;
    decoded.apply_orientation(orientation);
    Ok(decoded.into_rgba8())
}

/// `Math.round` for non-negative numbers.
fn round_js(value: f64) -> f64 {
    (value + 0.5).floor()
}

/// The size `image.scaleToFit({ w: max_edge, h: max_edge })` of Jimp produces.
pub fn scale_to_fit_size(width: u32, height: u32, max_edge: f64) -> (u32, u32) {
    let (w, h) = (f64::from(width), f64::from(height));
    // Jimp compares `w / h` (both the maximum edge, so 1) with the aspect ratio of the image.
    let factor = if 1.0 > w / h {
        max_edge / h
    } else {
        max_edge / w
    };
    let scaled = |edge: f64| {
        let rounded = round_js(edge * factor);
        if rounded >= 1.0 {
            rounded.min(f64::from(u32::MAX)) as u32
        } else {
            1
        }
    };
    (scaled(w), scaled(h))
}

/// `resizeToMaxEdge`: a copy of `image`, scaled down (bicubic) when its longest edge is longer
/// than `max_edge`.
fn resize_to_max_edge(image: &RgbaImage, max_edge: f64) -> RgbaImage {
    let longest = image.width().max(image.height());
    if f64::from(longest) <= max_edge {
        return image.clone();
    }
    let (width, height) = scale_to_fit_size(image.width(), image.height(), max_edge);
    imageops::resize(image, width, height, FilterType::CatmullRom)
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, ImageError> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Best, PngFilterType::Adaptive)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|err| ImageError::failed("PNG encoding failed", err))?;
    Ok(out)
}

fn encode_jpeg(image: &RgbaImage, quality: u8) -> Result<Vec<u8>, ImageError> {
    // The encoder of Jimp ignores the alpha channel; so does converting to RGB here.
    let rgb = DynamicImage::ImageRgba8(image.clone()).into_rgb8();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|err| ImageError::failed("JPEG encoding failed", err))?;
    Ok(out)
}

fn encode_gif(image: &RgbaImage) -> Result<Vec<u8>, ImageError> {
    let mut out = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut out);
        encoder
            .encode_frame(Frame::new(image.clone()))
            .map_err(|err| ImageError::failed("GIF encoding failed", err))?;
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Resizing
// ---------------------------------------------------------------------------------------------

/// A request of [`resize_to_fit_with`] (`ImageResizeRequest`).
#[derive(Debug, Clone)]
pub struct ResizeRequest<'a> {
    /// The encoded image.
    pub data: &'a [u8],
    /// The media type the caller says the data has; it also selects the output format.
    pub media_type: &'a str,
    /// The longest edge allowed.
    pub max_dimension: f64,
}

/// The answer to a [`ResizeRequest`] (`ImageResizeResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct ResizeResult {
    /// The encoded image (the input itself when nothing had to change).
    pub data: Vec<u8>,
    /// The media type of `data`.
    pub media_type: String,
    /// Width before resizing; `None` for WebP, which is passed through unread.
    pub original_width: Option<u32>,
    /// Height before resizing; `None` for WebP.
    pub original_height: Option<u32>,
    /// Width of `data`; `None` for WebP.
    pub width: Option<u32>,
    /// Height of `data`; `None` for WebP.
    pub height: Option<u32>,
    /// Whether the pixels were scaled.
    pub resized: bool,
}

/// `resizeToFit` of the Jimp adapter: images already within `max_dimension` come back as the same
/// bytes; larger ones are scaled (bicubic) to fit and encoded as the requested media type
/// (JPEG at quality 100, PNG with maximum compression, GIF); WebP is returned unchanged.
pub fn resize_to_fit_with(
    request: &ResizeRequest<'_>,
    cancel: &CancelToken,
) -> Result<ResizeResult, ImageError> {
    cancel.check()?;
    if !(request.max_dimension.is_finite() && request.max_dimension > 0.0) {
        return Err(ImageError::InvalidRequest(
            "Image resize maxDimension must be a positive finite number".into(),
        ));
    }
    if request.media_type == "image/webp" {
        return Ok(ResizeResult {
            data: request.data.to_vec(),
            media_type: request.media_type.to_string(),
            original_width: None,
            original_height: None,
            width: None,
            height: None,
            resized: false,
        });
    }
    let image = decode(request.data)?;
    cancel.check()?;
    let (original_width, original_height) = image.dimensions();
    if f64::from(original_width) <= request.max_dimension
        && f64::from(original_height) <= request.max_dimension
    {
        return Ok(ResizeResult {
            data: request.data.to_vec(),
            media_type: request.media_type.to_string(),
            original_width: Some(original_width),
            original_height: Some(original_height),
            width: Some(original_width),
            height: Some(original_height),
            resized: false,
        });
    }
    let (width, height) = scale_to_fit_size(original_width, original_height, request.max_dimension);
    let scaled = imageops::resize(&image, width, height, FilterType::CatmullRom);
    cancel.check()?;
    let detected = detect_format(request.data);
    let output = match request.media_type {
        "image/jpeg" | "image/gif" | "image/png" => request.media_type,
        _ => detected
            .filter(|format| *format != ImageFormat::Webp)
            .map_or("image/png", ImageFormat::media_type),
    };
    let data = match output {
        "image/jpeg" => encode_jpeg(&scaled, DEFAULT_JPEG_QUALITY)?,
        "image/gif" => encode_gif(&scaled)?,
        _ => encode_png(&scaled)?,
    };
    cancel.check()?;
    Ok(ResizeResult {
        data,
        media_type: output.to_string(),
        original_width: Some(original_width),
        original_height: Some(original_height),
        width: Some(width),
        height: Some(height),
        resized: true,
    })
}

/// Scales the image to fit `max_edge` (see [`resize_to_fit_with`]); the output format follows the
/// input. Unchanged bytes are returned for an image that already fits.
pub fn resize_to_fit(bytes: &[u8], max_edge: u32) -> Result<Vec<u8>, ImageError> {
    let media_type = detect_format(bytes).map_or("image/png", ImageFormat::media_type);
    let request = ResizeRequest {
        data: bytes,
        media_type,
        max_dimension: f64::from(max_edge),
    };
    resize_to_fit_with(&request, &CancelToken::new()).map(|result| result.data)
}

// ---------------------------------------------------------------------------------------------
// Preparing an image for a model
// ---------------------------------------------------------------------------------------------

/// The limits of [`compress_for_model`] (`ImagePrepareForModelRequest` without the data).
#[derive(Debug, Clone, PartialEq)]
pub struct ImageLimits {
    /// The media type the caller says the data has; used when the bytes name none.
    pub media_type: String,
    /// Longest edge allowed.
    pub max_dimension: f64,
    /// Most base64 characters allowed.
    pub max_base64_bytes: f64,
    /// Most raw bytes allowed.
    pub max_raw_bytes: f64,
    /// Most tokens allowed (estimated from the base64 length); `None` for no token limit.
    pub max_tokens: Option<f64>,
    /// Tokens per base64 character; `None` is [`DEFAULT_TOKEN_TO_BASE64_CHAR_RATIO`].
    pub token_to_base64_char_ratio: Option<f64>,
}

/// `ImageCompressionStrategy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// The input bytes, untouched.
    Original,
    /// Re-encoded in the source format (GIF).
    PreserveFormat,
    /// Re-encoded as PNG with maximum compression.
    PngOptimized,
    /// Colour-quantised PNG (declared by the contract, never produced by the adapter).
    PngQuantized,
    /// Scaled to the maximum dimension, in the source format.
    Resized,
    /// JPEG at one of the quality steps.
    JpegQuality,
    /// JPEG at quality 20 and a hard maximum edge.
    JpegFallback,
}

impl Strategy {
    /// The string of the contract (`"png-optimized"`, ...).
    pub fn as_str(self) -> &'static str {
        match self {
            Strategy::Original => "original",
            Strategy::PreserveFormat => "preserve-format",
            Strategy::PngOptimized => "png-optimized",
            Strategy::PngQuantized => "png-quantized",
            Strategy::Resized => "resized",
            Strategy::JpegQuality => "jpeg-quality",
            Strategy::JpegFallback => "jpeg-fallback",
        }
    }
}

/// The outcome of [`compress_for_model`] (`ImagePrepareForModelResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct CompressedImage {
    /// The encoded image.
    pub data: Vec<u8>,
    /// Its media type.
    pub media_type: String,
    /// Width of the input; `None` for WebP, which is passed through unread.
    pub original_width: Option<u32>,
    /// Height of the input; `None` for WebP.
    pub original_height: Option<u32>,
    /// Width of `data`; `None` for WebP.
    pub width: Option<u32>,
    /// Height of `data`; `None` for WebP.
    pub height: Option<u32>,
    /// The pixels were scaled.
    pub resized: bool,
    /// `data` is smaller than the input or in another format.
    pub compressed: bool,
    /// Size of the input in bytes.
    pub original_size_bytes: usize,
    /// Size of `data` in bytes.
    pub transformed_size_bytes: usize,
    /// Which step of the ladder produced `data`.
    pub strategy: Strategy,
}

#[derive(Debug, Clone, Copy)]
struct Budget {
    max_base64_bytes: f64,
    max_raw_bytes: f64,
    max_tokens: Option<f64>,
    ratio: f64,
}

impl Budget {
    fn new(limits: &ImageLimits) -> Budget {
        Budget {
            max_base64_bytes: limits.max_base64_bytes.floor(),
            max_raw_bytes: limits.max_raw_bytes.floor(),
            max_tokens: limits.max_tokens,
            ratio: limits
                .token_to_base64_char_ratio
                .unwrap_or(DEFAULT_TOKEN_TO_BASE64_CHAR_RATIO),
        }
    }

    /// `fitsImageBudget`.
    fn fits(&self, len: usize) -> bool {
        let base64 = base64_encoded_len(len) as f64;
        if len as f64 > self.max_raw_bytes || base64 > self.max_base64_bytes {
            return false;
        }
        match self.max_tokens {
            None => true,
            Some(max) => (base64 * self.ratio).ceil() <= max,
        }
    }
}

/// `validatePrepareRequest`.
fn validate_limits(limits: &ImageLimits) -> Result<(), ImageError> {
    let positive = |value: f64| value.is_finite() && value > 0.0;
    if !positive(limits.max_dimension) {
        return Err(ImageError::InvalidRequest(
            "Image resize maxDimension must be a positive finite number".into(),
        ));
    }
    if !positive(limits.max_base64_bytes) {
        return Err(ImageError::InvalidRequest(
            "Image maxBase64Bytes must be a positive finite number".into(),
        ));
    }
    if !positive(limits.max_raw_bytes) {
        return Err(ImageError::InvalidRequest(
            "Image maxRawBytes must be a positive finite number".into(),
        ));
    }
    Ok(())
}

struct Candidate {
    data: Vec<u8>,
    media_type: &'static str,
    strategy: Strategy,
    width: u32,
    height: u32,
}

struct Ladder<'a> {
    budget: Budget,
    cancel: &'a CancelToken,
    trace: Option<&'a mut Vec<String>>,
}

impl Ladder<'_> {
    fn note(&mut self, text: String) {
        if let Some(trace) = self.trace.as_deref_mut() {
            trace.push(text);
        }
    }

    fn candidate(
        &mut self,
        image: &RgbaImage,
        media_type: &'static str,
        strategy: Strategy,
        data: Vec<u8>,
    ) -> Result<Option<Candidate>, ImageError> {
        self.cancel.check()?;
        if !self.budget.fits(data.len()) {
            return Ok(None);
        }
        Ok(Some(Candidate {
            data,
            media_type,
            strategy,
            width: image.width(),
            height: image.height(),
        }))
    }

    /// `findJpegQualityCandidate`.
    fn jpeg_quality(&mut self, image: &RgbaImage) -> Result<Option<Candidate>, ImageError> {
        for quality in JPEG_QUALITY_STEPS {
            self.cancel.check()?;
            self.note(format!(
                "jpeg-quality q{quality} {}x{}",
                image.width(),
                image.height()
            ));
            let data = encode_jpeg(image, quality)?;
            if let Some(found) = self.candidate(image, "image/jpeg", Strategy::JpegQuality, data)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// `findFormatPreservingCandidate`.
    fn format_preserving(
        &mut self,
        image: &RgbaImage,
        source: &'static str,
    ) -> Result<Option<Candidate>, ImageError> {
        self.cancel.check()?;
        match source {
            "image/png" => {
                self.note(format!(
                    "png-optimized {}x{}",
                    image.width(),
                    image.height()
                ));
                let data = encode_png(image)?;
                self.candidate(image, "image/png", Strategy::PngOptimized, data)
            }
            "image/jpeg" => self.jpeg_quality(image),
            "image/gif" => {
                self.note(format!(
                    "preserve-format gif {}x{}",
                    image.width(),
                    image.height()
                ));
                let data = encode_gif(image)?;
                self.candidate(image, "image/gif", Strategy::PreserveFormat, data)
            }
            _ => Ok(None),
        }
    }

    /// `encodeCandidate(image, sourceMediaType, "resized")`.
    fn resized_in_source_format(
        &mut self,
        image: &RgbaImage,
        source: &'static str,
    ) -> Result<Option<Candidate>, ImageError> {
        self.note(format!(
            "resized {source} {}x{}",
            image.width(),
            image.height()
        ));
        let data = match source {
            "image/jpeg" => encode_jpeg(image, DEFAULT_JPEG_QUALITY)?,
            "image/gif" => encode_gif(image)?,
            _ => encode_png(image)?,
        };
        let media_type = match source {
            "image/jpeg" => "image/jpeg",
            "image/gif" => "image/gif",
            _ => "image/png",
        };
        self.candidate(image, media_type, Strategy::Resized, data)
    }

    /// `findFirstFittingCandidate`.
    fn find_first_fitting(
        &mut self,
        image: &RgbaImage,
        max_dimension: f64,
        source: &'static str,
    ) -> Result<Option<Candidate>, ImageError> {
        let within =
            f64::from(image.width()) <= max_dimension && f64::from(image.height()) <= max_dimension;
        // A PNG gets one lossless attempt at its original size; after that it only goes to JPEG.
        let preserve_after_initial = source != "image/png";
        if within && let Some(found) = self.format_preserving(image, source)? {
            return Ok(Some(found));
        }
        let bounded = resize_to_max_edge(image, max_dimension);
        let same_dimensions = bounded.dimensions() == image.dimensions();
        if preserve_after_initial
            && !same_dimensions
            && let Some(found) = self.resized_in_source_format(&bounded, source)?
        {
            return Ok(Some(found));
        }
        if !within
            && preserve_after_initial
            && let Some(found) = self.format_preserving(&bounded, source)?
        {
            return Ok(Some(found));
        }
        if let Some(found) = self.jpeg_quality(&bounded)? {
            return Ok(Some(found));
        }
        for scale in PROGRESSIVE_SCALE_FACTORS {
            let longest = f64::from(bounded.width().max(bounded.height()));
            let edge = round_js(longest * scale).max(f64::from(MIN_IMAGE_EDGE));
            let scaled = resize_to_max_edge(&bounded, edge);
            if preserve_after_initial
                && let Some(found) = self.format_preserving(&scaled, source)?
            {
                return Ok(Some(found));
            }
            if let Some(found) = self.jpeg_quality(&scaled)? {
                return Ok(Some(found));
            }
        }
        for max_edge in AGGRESSIVE_JPEG_MAX_EDGES {
            self.cancel.check()?;
            let scaled = resize_to_max_edge(image, f64::from(max_edge).min(max_dimension));
            self.note(format!(
                "jpeg-fallback q20 {}x{}",
                scaled.width(),
                scaled.height()
            ));
            let data = encode_jpeg(&scaled, 20)?;
            if let Some(found) =
                self.candidate(&scaled, "image/jpeg", Strategy::JpegFallback, data)?
            {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }
}

/// Prepares an image for a model within `limits` (`prepareJimpImageForModel`): the original bytes
/// when the image already fits, otherwise the first candidate of the quality and size ladder
/// that fits the budget.
pub fn compress_for_model(
    bytes: &[u8],
    limits: &ImageLimits,
) -> Result<CompressedImage, ImageError> {
    compress_for_model_cancellable(bytes, limits, &CancelToken::new())
}

/// [`compress_for_model`] with a cancel token, checked before every candidate is encoded.
pub fn compress_for_model_cancellable(
    bytes: &[u8],
    limits: &ImageLimits,
    cancel: &CancelToken,
) -> Result<CompressedImage, ImageError> {
    compress_traced(bytes, limits, cancel, None)
}

fn compress_traced(
    bytes: &[u8],
    limits: &ImageLimits,
    cancel: &CancelToken,
    trace: Option<&mut Vec<String>>,
) -> Result<CompressedImage, ImageError> {
    cancel.check()?;
    validate_limits(limits)?;
    if bytes.is_empty() {
        return Err(ImageError::Empty);
    }
    let budget = Budget::new(limits);
    let detected = detect_format(bytes).map_or_else(
        || normalize_media_type(&limits.media_type),
        ImageFormat::media_type,
    );
    if detected == "image/webp" {
        if !budget.fits(bytes.len()) {
            return Err(ImageError::Unsupported(
                "WebP image exceeds the model image budget and the current image adapter cannot \
                 transcode WebP"
                    .into(),
            ));
        }
        return Ok(CompressedImage {
            data: bytes.to_vec(),
            media_type: "image/webp".into(),
            original_width: None,
            original_height: None,
            width: None,
            height: None,
            resized: false,
            compressed: false,
            original_size_bytes: bytes.len(),
            transformed_size_bytes: bytes.len(),
            strategy: Strategy::Original,
        });
    }
    let image = decode(bytes)?;
    cancel.check()?;
    let (original_width, original_height) = image.dimensions();
    let source = normalize_media_type(detected);
    let within = f64::from(original_width) <= limits.max_dimension
        && f64::from(original_height) <= limits.max_dimension;
    if within && budget.fits(bytes.len()) {
        return Ok(CompressedImage {
            data: bytes.to_vec(),
            media_type: source.to_string(),
            original_width: Some(original_width),
            original_height: Some(original_height),
            width: Some(original_width),
            height: Some(original_height),
            resized: false,
            compressed: false,
            original_size_bytes: bytes.len(),
            transformed_size_bytes: bytes.len(),
            strategy: Strategy::Original,
        });
    }
    let mut ladder = Ladder {
        budget,
        cancel,
        trace,
    };
    let Some(found) = ladder.find_first_fitting(&image, limits.max_dimension, source)? else {
        return Err(ImageError::TooLarge(format!(
            "Unable to compress image ({} bytes) within the requested model image budget",
            bytes.len()
        )));
    };
    let resized = found.width != original_width || found.height != original_height;
    let compressed = found.data.len() < bytes.len() || found.media_type != source;
    Ok(CompressedImage {
        transformed_size_bytes: found.data.len(),
        data: found.data,
        media_type: found.media_type.to_string(),
        original_width: Some(original_width),
        original_height: Some(original_height),
        width: Some(found.width),
        height: Some(found.height),
        resized,
        compressed,
        original_size_bytes: bytes.len(),
        strategy: found.strategy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic pseudo-random pixels (a PNG of them does not compress).
    fn noise(width: u32, height: u32) -> RgbaImage {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        RgbaImage::from_fn(width, height, |_, _| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let bytes = state.to_le_bytes();
            image::Rgba([bytes[0], bytes[1], bytes[2], 255])
        })
    }

    fn solid(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, image::Rgba([0x20, 0x60, 0xa0, 0xff]))
    }

    fn limits(max_dimension: f64, max_raw: f64, max_base64: f64) -> ImageLimits {
        ImageLimits {
            media_type: "image/png".into(),
            max_dimension,
            max_base64_bytes: max_base64,
            max_raw_bytes: max_raw,
            max_tokens: None,
            token_to_base64_char_ratio: None,
        }
    }

    fn base64_len(raw: usize) -> f64 {
        base64_encoded_len(raw) as f64
    }

    #[test]
    fn the_ladder_constants_are_those_of_the_typescript() {
        assert_eq!(JPEG_QUALITY_STEPS, [80, 60, 40, 20]);
        assert_eq!(PROGRESSIVE_SCALE_FACTORS, [0.75, 0.5, 0.25]);
        assert_eq!(AGGRESSIVE_JPEG_MAX_EDGES, [1000, 800, 600, 400, 300, 200]);
        assert_eq!(MIN_IMAGE_EDGE, 1);
        assert_eq!(DEFAULT_TOKEN_TO_BASE64_CHAR_RATIO, 0.125);
    }

    #[test]
    fn scale_to_fit_rounds_like_jimp() {
        assert_eq!(scale_to_fit_size(3000, 1000, 2048.0), (2048, 683));
        assert_eq!(scale_to_fit_size(1000, 3000, 2048.0), (683, 2048));
        assert_eq!(scale_to_fit_size(100, 100, 50.0), (50, 50));
        assert_eq!(
            scale_to_fit_size(5, 1, 2.0),
            (2, 1),
            "a side that rounds to 0 becomes 1"
        );
        assert_eq!(scale_to_fit_size(7, 3, 4.0), (4, 2));
        assert_eq!(scale_to_fit_size(320, 2400, 2000.0), (267, 2000));
        assert_eq!(
            scale_to_fit_size(10, 10, 5.5),
            (6, 6),
            "Math.round rounds halves up"
        );
    }

    #[test]
    fn formats_and_media_types_are_recognised_from_the_first_bytes() {
        let png = encode_png(&solid(2, 2)).expect("png");
        let jpeg = encode_jpeg(&solid(8, 8), 80).expect("jpeg");
        let gif = encode_gif(&solid(2, 2)).expect("gif");
        assert_eq!(detect_format(&png), Some(ImageFormat::Png));
        assert_eq!(detect_format(&jpeg), Some(ImageFormat::Jpeg));
        assert_eq!(detect_format(&gif), Some(ImageFormat::Gif));
        assert_eq!(
            detect_format(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageFormat::Webp)
        );
        assert_eq!(detect_format(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(detect_format(b"GI"), None);
        assert_eq!(detect_format(b""), None);
        assert_eq!(normalize_media_type("IMAGE/JPG"), "image/jpeg");
        assert_eq!(normalize_media_type("image/webp"), "image/webp");
        assert_eq!(normalize_media_type("image/bmp"), "image/png");
        assert_eq!(normalize_media_type("text/plain"), "image/png");
    }

    #[test]
    fn probe_reads_format_and_size_of_every_supported_format() {
        let png = encode_png(&solid(30, 20)).expect("png");
        assert_eq!(
            probe(&png),
            Ok(ImageInfo {
                format: ImageFormat::Png,
                width: 30,
                height: 20
            })
        );
        let jpeg = encode_jpeg(&solid(31, 21), 70).expect("jpeg");
        assert_eq!(
            probe(&jpeg),
            Ok(ImageInfo {
                format: ImageFormat::Jpeg,
                width: 31,
                height: 21
            })
        );
        let gif = encode_gif(&solid(5, 7)).expect("gif");
        assert_eq!(
            probe(&gif),
            Ok(ImageInfo {
                format: ImageFormat::Gif,
                width: 5,
                height: 7
            })
        );
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
            .write_image(solid(9, 4).as_raw(), 9, 4, ExtendedColorType::Rgba8)
            .expect("webp");
        assert_eq!(
            probe(&webp),
            Ok(ImageInfo {
                format: ImageFormat::Webp,
                width: 9,
                height: 4
            })
        );
        assert_eq!(probe(&[]), Err(ImageError::Empty));
        assert!(matches!(
            probe(b"not an image at all"),
            Err(ImageError::ProcessingFailed { .. })
        ));
    }

    /// A JPEG with an EXIF orientation tag inserted after the start-of-image marker.
    fn jpeg_with_orientation(width: u32, height: u32, orientation: u16) -> Vec<u8> {
        let jpeg = encode_jpeg(&solid(width, height), 90).expect("jpeg");
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II*\0");
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&orientation.to_le_bytes());
        tiff.extend_from_slice(&[0, 0]);
        tiff.extend_from_slice(&0u32.to_le_bytes());
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xff, 0xe1]);
        out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn the_exif_orientation_is_applied_like_jimp_does_on_read() {
        let rotated = jpeg_with_orientation(24, 12, 6);
        assert_eq!(
            probe(&rotated).map(|info| (info.width, info.height)),
            Ok((12, 24))
        );
        let plain = jpeg_with_orientation(24, 12, 1);
        assert_eq!(
            probe(&plain).map(|info| (info.width, info.height)),
            Ok((24, 12))
        );
        let result = compress_for_model(&rotated, &limits(2048.0, 1e9, 1e9)).expect("compress");
        assert_eq!(
            (result.original_width, result.original_height),
            (Some(12), Some(24))
        );
    }

    #[test]
    fn resize_to_fit_scales_the_longest_edge_and_keeps_images_that_fit() {
        let big = encode_png(&solid(3000, 1000)).expect("png");
        let request = ResizeRequest {
            data: &big,
            media_type: "image/png",
            max_dimension: 2048.0,
        };
        let result = resize_to_fit_with(&request, &CancelToken::new()).expect("resize");
        assert!(result.resized);
        assert_eq!(
            (result.original_width, result.original_height),
            (Some(3000), Some(1000))
        );
        assert_eq!((result.width, result.height), (Some(2048), Some(683)));
        assert_eq!(result.media_type, "image/png");
        assert_eq!(
            probe(&result.data).map(|info| (info.width, info.height)),
            Ok((2048, 683))
        );
        let small = encode_png(&solid(64, 32)).expect("png");
        let kept = resize_to_fit_with(
            &ResizeRequest {
                data: &small,
                media_type: "image/png",
                max_dimension: 2048.0,
            },
            &CancelToken::new(),
        )
        .expect("resize");
        assert!(!kept.resized);
        assert_eq!(kept.data, small);
        assert_eq!((kept.width, kept.height), (Some(64), Some(32)));
        assert_eq!(resize_to_fit(&small, 100).expect("fits"), small);
        let shrunk = resize_to_fit(&small, 16).expect("shrinks");
        assert_eq!(
            probe(&shrunk).map(|info| (info.width, info.height)),
            Ok((16, 8))
        );
        // The requested media type selects the output format, not the input's.
        let as_jpeg = resize_to_fit_with(
            &ResizeRequest {
                data: &big,
                media_type: "image/jpeg",
                max_dimension: 500.0,
            },
            &CancelToken::new(),
        )
        .expect("resize");
        assert_eq!(detect_format(&as_jpeg.data), Some(ImageFormat::Jpeg));
        assert_eq!(as_jpeg.media_type, "image/jpeg");
    }

    #[test]
    fn resize_to_fit_passes_webp_through_and_validates_its_arguments() {
        let request = ResizeRequest {
            data: b"webp-bytes",
            media_type: "image/webp",
            max_dimension: 2048.0,
        };
        let result = resize_to_fit_with(&request, &CancelToken::new()).expect("passthrough");
        assert_eq!(result.data, b"webp-bytes");
        assert_eq!(
            (result.resized, result.width, result.height),
            (false, None, None)
        );
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let request = ResizeRequest {
                data: b"x",
                media_type: "image/png",
                max_dimension: bad,
            };
            let err = resize_to_fit_with(&request, &CancelToken::new()).expect_err("invalid");
            assert_eq!(
                err.to_string(),
                "Image resize maxDimension must be a positive finite number"
            );
        }
        let token = CancelToken::new();
        token.cancel(CancelReason::User);
        let request = ResizeRequest {
            data: b"x",
            media_type: "image/png",
            max_dimension: 5.0,
        };
        let err = resize_to_fit_with(&request, &token).expect_err("cancelled");
        assert_eq!(err.to_string(), "Image resize was cancelled");
    }

    #[test]
    fn images_that_fit_come_back_untouched() {
        let png = encode_png(&solid(64, 32)).expect("png");
        let result =
            compress_for_model(&png, &limits(2048.0, 1_048_576.0, 1_048_576.0)).expect("fits");
        assert_eq!(result.strategy, Strategy::Original);
        assert_eq!((result.compressed, result.resized), (false, false));
        assert_eq!(result.data, png);
        assert_eq!(result.transformed_size_bytes, png.len());
        assert_eq!((result.width, result.height), (Some(64), Some(32)));
        assert_eq!(result.media_type, "image/png");
    }

    #[test]
    fn a_too_large_image_is_scaled_to_the_maximum_dimension() {
        let png = encode_png(&solid(3000, 1000)).expect("png");
        let result = compress_for_model(&png, &limits(2048.0, 1e7, 1e7)).expect("compress");
        assert!(result.resized);
        assert_eq!(
            (result.original_width, result.original_height),
            (Some(3000), Some(1000))
        );
        assert!(result.width.expect("width") <= 2048 && result.height.expect("height") <= 2048);
        assert_eq!(result.original_size_bytes, png.len());
        assert_eq!(result.transformed_size_bytes, result.data.len());
        // A PNG gets a single lossless attempt at its original size; one that is too large in
        // pixels goes straight to JPEG (the comment of findFirstFittingCandidate).
        assert_eq!(result.media_type, "image/jpeg");
        assert_eq!(result.strategy, Strategy::JpegQuality);
    }

    fn traced(
        bytes: &[u8],
        limits: &ImageLimits,
    ) -> (Result<CompressedImage, ImageError>, Vec<String>) {
        let mut trace = Vec::new();
        let result = compress_traced(bytes, limits, &CancelToken::new(), Some(&mut trace));
        (result, trace)
    }

    #[test]
    fn a_png_gets_one_lossless_attempt_then_only_jpeg_candidates() {
        let source = noise(96, 96);
        // An uncompressed input, so that the optimised PNG is smaller than the original bytes.
        let mut input = Vec::new();
        PngEncoder::new_with_quality(
            &mut input,
            CompressionType::Uncompressed,
            PngFilterType::NoFilter,
        )
        .write_image(source.as_raw(), 96, 96, ExtendedColorType::Rgba8)
        .expect("png");
        let optimized = encode_png(&source).expect("png").len();
        assert!(optimized < input.len());
        // Budget just above the optimised PNG: png-optimized wins and nothing else is tried.
        let (result, trace) = traced(
            &input,
            &limits(2048.0, optimized as f64, base64_len(optimized)),
        );
        assert_eq!(result.expect("fits").strategy, Strategy::PngOptimized);
        assert_eq!(trace, ["png-optimized 96x96"]);
        // One byte less: the JPEG steps at the original size are next. The first that fits is chosen.
        let jpegs: Vec<usize> = JPEG_QUALITY_STEPS
            .iter()
            .map(|&q| encode_jpeg(&source, q).expect("jpeg").len())
            .collect();
        let smallest = *jpegs.last().expect("four steps");
        assert!(
            smallest < optimized,
            "noise: JPEG is smaller than PNG ({smallest} vs {optimized})"
        );
        let fits = jpegs
            .iter()
            .position(|&len| len < optimized)
            .expect("one fits");
        let budget = optimized - 1;
        let (result, trace) = traced(&input, &limits(2048.0, budget as f64, base64_len(budget)));
        let result = result.expect("a jpeg fits");
        assert_eq!(result.media_type, "image/jpeg");
        assert_eq!(result.strategy, Strategy::JpegQuality);
        assert_eq!((result.width, result.height), (Some(96), Some(96)));
        assert!(!result.resized);
        let mut expected = vec!["png-optimized 96x96".to_string()];
        expected.extend(
            JPEG_QUALITY_STEPS[..=fits]
                .iter()
                .map(|q| format!("jpeg-quality q{q} 96x96")),
        );
        assert_eq!(trace, expected);
    }

    #[test]
    fn a_png_below_every_jpeg_goes_to_smaller_scales_in_the_documented_order() {
        let source = noise(80, 80);
        let input = encode_png(&source).expect("png");
        let smallest_jpeg = encode_jpeg(&source, 20).expect("jpeg").len();
        let budget = smallest_jpeg - 1;
        let (result, trace) = traced(&input, &limits(2048.0, budget as f64, base64_len(budget)));
        let result = result.expect("a scaled jpeg fits");
        assert_eq!(result.media_type, "image/jpeg");
        assert!(result.resized);
        assert!(result.width.expect("w") < 80 && result.height.expect("h") < 80);
        assert!(matches!(
            result.strategy,
            Strategy::JpegQuality | Strategy::JpegFallback
        ));
        assert_eq!(
            &trace[..5],
            [
                "png-optimized 80x80",
                "jpeg-quality q80 80x80",
                "jpeg-quality q60 80x80",
                "jpeg-quality q40 80x80",
                "jpeg-quality q20 80x80"
            ]
        );
        assert_eq!(
            trace[5], "jpeg-quality q80 60x60",
            "0.75 of the bounded edge comes next: {trace:?}"
        );
    }

    #[test]
    fn when_nothing_fits_the_whole_ladder_is_walked_and_the_error_says_so() {
        let source = noise(40, 20);
        let input = encode_png(&source).expect("png");
        let (result, trace) = traced(&input, &limits(30.0, 1.0, 1.0));
        let err = result.expect_err("nothing fits in one byte");
        assert_eq!(err.code(), "too_large");
        assert_eq!(
            err.to_string(),
            format!(
                "Unable to compress image ({} bytes) within the requested model image budget",
                input.len()
            )
        );
        let mut expected = Vec::new();
        // Bounded to 30x15, then 0.75 (23x12), 0.5 (15x8), 0.25 (8x4) of the bounded longest edge.
        for dims in ["30x15", "23x12", "15x8", "8x4"] {
            for q in JPEG_QUALITY_STEPS {
                expected.push(format!("jpeg-quality q{q} {dims}"));
            }
        }
        // The aggressive edges are capped by the maximum dimension, so every one is 30x15.
        for _ in AGGRESSIVE_JPEG_MAX_EDGES {
            expected.push("jpeg-fallback q20 30x15".to_string());
        }
        assert_eq!(trace, expected);
    }

    #[test]
    fn a_jpeg_source_tries_its_own_format_first_and_a_gif_is_preserved() {
        let source = noise(48, 24);
        let jpeg = encode_jpeg(&source, 100).expect("jpeg");
        let (result, trace) = traced(&jpeg, &limits(32.0, 1.0, 1.0));
        assert!(result.is_err());
        // Not within 32 px: resized in the source format first, then the quality steps.
        assert_eq!(trace[0], "resized image/jpeg 32x16");
        assert_eq!(trace[1], "jpeg-quality q80 32x16");
        let gif = encode_gif(&source).expect("gif");
        let (result, trace) = traced(&gif, &limits(2048.0, 1e9, 1e9));
        assert_eq!(result.expect("original").strategy, Strategy::Original);
        assert!(trace.is_empty());
        let tight = gif.len() - 1;
        let (result, trace) = traced(&gif, &limits(2048.0, tight as f64, base64_len(tight)));
        assert_eq!(trace[0], "preserve-format gif 48x24");
        if let Ok(done) = result {
            assert!(done.compressed);
        }
    }

    #[test]
    fn a_tall_noisy_screenshot_ends_up_as_a_jpeg_within_the_base64_budget() {
        let input = encode_png(&noise(80, 600)).expect("png");
        let max_base64: f64 = 20.0 * 1024.0;
        let max_raw = (max_base64 * 3.0 / 4.0).floor();
        let result = compress_for_model(&input, &limits(500.0, max_raw, max_base64)).expect("fits");
        assert!(base64_encoded_len(input.len()) as f64 > max_base64);
        assert!(base64_encoded_len(result.data.len()) as f64 <= max_base64);
        assert!(result.data.len() as f64 <= max_raw);
        assert!(result.width.expect("w").max(result.height.expect("h")) <= 500);
        assert!(result.compressed);
        assert_eq!(result.media_type, "image/jpeg");
    }

    #[test]
    fn the_token_budget_is_estimated_from_the_base64_length() {
        let png = encode_png(&noise(40, 40)).expect("png");
        let base64 = base64_encoded_len(png.len()) as f64;
        let mut request = limits(2048.0, 1e9, 1e9);
        request.max_tokens = Some((base64 * 0.125).ceil());
        assert_eq!(
            compress_for_model(&png, &request).expect("fits").strategy,
            Strategy::Original
        );
        request.max_tokens = Some((base64 * 0.125).ceil() - 1.0);
        assert_ne!(
            compress_for_model(&png, &request).map(|r| r.strategy).ok(),
            Some(Strategy::Original)
        );
        request.token_to_base64_char_ratio = Some(0.0001);
        assert_eq!(
            compress_for_model(&png, &request).expect("fits").strategy,
            Strategy::Original
        );
        let budget = Budget {
            max_base64_bytes: 12.0,
            max_raw_bytes: 8.0,
            max_tokens: None,
            ratio: 0.125,
        };
        assert!(budget.fits(8) && !budget.fits(9));
        let budget = Budget {
            max_base64_bytes: 8.0,
            max_raw_bytes: 100.0,
            max_tokens: None,
            ratio: 0.125,
        };
        assert!(
            budget.fits(6) && !budget.fits(7),
            "base64 of 7 bytes is 12 characters"
        );
    }

    #[test]
    fn errors_match_the_typescript_codes_and_messages() {
        let empty = compress_for_model(&[], &limits(10.0, 10.0, 10.0)).expect_err("empty");
        assert_eq!(
            (empty.code(), empty.to_string().as_str()),
            ("empty", "Image file is empty (0 bytes)")
        );
        let webp = [b"RIFF\0\0\0\0WEBP".as_slice(), &[0u8; 32]].concat();
        let mut request = limits(2048.0, 8.0, 12.0);
        request.media_type = "image/webp".into();
        let err = compress_for_model(&webp, &request).expect_err("over budget");
        assert_eq!(err.code(), "unsupported");
        assert_eq!(
            err.to_string(),
            "WebP image exceeds the model image budget and the current image adapter cannot transcode WebP"
        );
        let fine = compress_for_model(&webp, &limits(2048.0, 1000.0, 2000.0)).expect("passthrough");
        assert_eq!(
            (fine.strategy, fine.media_type.as_str(), fine.width),
            (Strategy::Original, "image/webp", None)
        );
        assert_eq!(fine.data, webp);
        let bad = compress_for_model(b"definitely not an image", &limits(10.0, 1e6, 1e6))
            .expect_err("garbage");
        assert_eq!(bad.code(), "processing_failed");
        assert!(
            bad.to_string().starts_with("Unable to decode image data"),
            "{bad}"
        );
        let cases = [
            (
                limits(0.0, 1.0, 1.0),
                "Image resize maxDimension must be a positive finite number",
            ),
            (
                limits(1.0, 0.0, 1.0),
                "Image maxRawBytes must be a positive finite number",
            ),
            (
                limits(1.0, 1.0, f64::INFINITY),
                "Image maxBase64Bytes must be a positive finite number",
            ),
        ];
        for (request, message) in cases {
            let err = compress_for_model(b"x", &request).expect_err("invalid");
            assert_eq!(
                (err.code(), err.to_string().as_str()),
                ("invalid_request", message)
            );
        }
        let token = CancelToken::new();
        token.cancel(CancelReason::User);
        let png = encode_png(&solid(4, 4)).expect("png");
        let err = compress_for_model_cancellable(&png, &limits(2048.0, 1e6, 1e6), &token)
            .expect_err("cancelled");
        assert!(err.is_cancelled());
    }

    #[test]
    fn strategy_names_match_the_contract() {
        let names: Vec<&str> = [
            Strategy::Original,
            Strategy::PreserveFormat,
            Strategy::PngOptimized,
            Strategy::PngQuantized,
            Strategy::Resized,
            Strategy::JpegQuality,
            Strategy::JpegFallback,
        ]
        .into_iter()
        .map(Strategy::as_str)
        .collect();
        assert_eq!(
            names,
            [
                "original",
                "preserve-format",
                "png-optimized",
                "png-quantized",
                "resized",
                "jpeg-quality",
                "jpeg-fallback"
            ]
        );
    }
}
