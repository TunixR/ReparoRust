use serde::Deserialize;
use strands::types::{ImageBlock, ImageFormat, ImageSource, TextBlock};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

pub struct Observation {
    pub text: Option<String>,
    pub image: Option<Image>,
}

pub struct Image {
    pub size: Size,
    format: ImageFormat,
    extension: &'static str,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub enum MediaType {
    #[serde(rename = "image/jpeg")]
    Jpeg,
    #[serde(rename = "image/png")]
    Png,
}

impl Observation {
    pub fn into_content<T: From<TextBlock> + From<ImageBlock>>(self) -> Vec<T> {
        let text = self.text.map(|text| TextBlock::new(text).into());
        let image = self
            .image
            .map(|image| ImageBlock::new(image.format, ImageSource::Bytes(image.bytes)).into());
        text.into_iter().chain(image).collect()
    }
}

impl Image {
    pub fn read(media_type: MediaType, bytes: Vec<u8>) -> Result<Self, String> {
        let (format, expected, extension) = match media_type {
            MediaType::Jpeg => (ImageFormat::Jpeg, imagesize::ImageType::Jpeg, "jpg"),
            MediaType::Png => (ImageFormat::Png, imagesize::ImageType::Png, "png"),
        };
        let found = imagesize::image_type(&bytes).map_err(|error| error.to_string())?;
        if found != expected {
            return Err(format!("it was announced as {expected:?} and is {found:?}"));
        }
        let size = imagesize::blob_size(&bytes).map_err(|error| error.to_string())?;
        let size = Size {
            width: u32::try_from(size.width).map_err(|error| error.to_string())?,
            height: u32::try_from(size.height).map_err(|error| error.to_string())?,
        };
        if size.width == 0 || size.height == 0 {
            return Err("it has no pixels".into());
        }
        Ok(Self {
            size,
            format,
            extension,
            bytes,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn extension(&self) -> &'static str {
        self.extension
    }
}
