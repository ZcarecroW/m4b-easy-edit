//! New pictures: checked, and made smaller if they are huge. Players want JPEG or PNG.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

use crate::error::{Error, Result};
use crate::tags::Cover;

/// Larger files are not covers.
pub const LARGEST_FILE: u64 = 60 << 20;
/// Up to this size a JPEG or PNG is taken as it is.
const FINE_BYTES: usize = 4 << 20;
const FINE_PIXELS: u32 = 3000;
const SHRUNK_TO: u32 = 2000;

impl Cover {
    pub fn from_picture(data: Vec<u8>) -> Result<Self> {
        let unusable = |e: &dyn std::fmt::Display| Error::Picture(e.to_string());
        let mut reader =
            ImageReader::new(Cursor::new(&data)).with_guessed_format().map_err(|e| unusable(&e))?;
        let format = reader.format().ok_or_else(|| unusable(&"neither JPEG, PNG nor WebP"))?;
        // A small file can claim to be a picture of any size.
        let mut limits = Limits::default();
        limits.max_image_width = Some(20_000);
        limits.max_image_height = Some(20_000);
        limits.max_alloc = Some(512 << 20);
        reader.limits(limits.clone());
        let mut decoder = reader.into_decoder().map_err(|e| unusable(&e))?;
        limits.reserve(decoder.total_bytes()).map_err(|e| unusable(&e))?;
        decoder.set_limits(limits).map_err(|e| unusable(&e))?;
        // A phone notes how it was held instead of turning the picture. Players do not look at that note.
        let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let mut picture = DynamicImage::from_decoder(decoder).map_err(|e| unusable(&e))?;
        picture.apply_orientation(turned);

        let fine = data.len() <= FINE_BYTES
            && picture.width().max(picture.height()) <= FINE_PIXELS
            && turned == Orientation::NoTransforms;
        match format {
            ImageFormat::Jpeg if fine => return Ok(Self { mime: "image/jpeg", data }),
            ImageFormat::Png if fine => return Ok(Self { mime: "image/png", data }),
            _ => {}
        }
        let picture = if picture.width().max(picture.height()) > SHRUNK_TO {
            picture.resize(SHRUNK_TO, SHRUNK_TO, image::imageops::FilterType::Lanczos3)
        } else {
            picture
        };
        let mut out = Vec::new();
        // JPEG has no transparency: it becomes black there, as in every other program
        let encoder = JpegEncoder::new_with_quality(&mut out, 90);
        picture.to_rgb8().write_with_encoder(encoder).map_err(|e| unusable(&e))?;
        Ok(Self { mime: "image/jpeg", data: out })
    }
}

#[cfg(test)]
mod tests {
    use image::RgbImage;

    use super::*;

    fn picture(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image = RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 90]));
        let mut out = Cursor::new(Vec::new());
        DynamicImage::from(image).write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn good_pictures_stay_as_they_are() {
        for (format, mime) in [(ImageFormat::Jpeg, "image/jpeg"), (ImageFormat::Png, "image/png")] {
            let data = picture(60, 60, format);
            assert_eq!(Cover::from_picture(data.clone()).unwrap(), Cover { mime, data });
        }
    }

    #[test]
    fn others_become_jpeg_and_huge_ones_smaller() {
        for data in [picture(60, 40, ImageFormat::WebP), picture(3600, 1800, ImageFormat::Png)] {
            let cover = Cover::from_picture(data).unwrap();
            assert_eq!(cover.mime, "image/jpeg");
            let size = image::load_from_memory(&cover.data).unwrap();
            assert!([(60, 40), (2000, 1000)].contains(&(size.width(), size.height())));
        }
    }

    #[test]
    fn a_photo_taken_upright_stands_upright() {
        let exif = [
            &[0xff, 0xe1, 0, 34][..],
            b"Exif\0\0MM\0*\0\0\0\x08\0\x01",
            // the note about the orientation: a quarter to the right
            &[0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0],
        ]
        .concat();
        for (width, height, becomes) in [(3200, 1600, (1000, 2000)), (60, 40, (40, 60))] {
            let mut photo = picture(width, height, ImageFormat::Jpeg);
            photo.splice(2..2, exif.clone());
            let cover = image::load_from_memory(&Cover::from_picture(photo).unwrap().data).unwrap();
            assert_eq!((cover.width(), cover.height()), becomes);
        }
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(matches!(Cover::from_picture(b"not a picture".to_vec()), Err(Error::Picture(_))));
        assert!(matches!(Cover::from_picture(Vec::new()), Err(Error::Picture(_))));
        let mut cut = picture(300, 300, ImageFormat::Png);
        cut.truncate(200);
        assert!(matches!(Cover::from_picture(cut), Err(Error::Picture(_))));
    }
}
