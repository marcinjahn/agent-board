//! An image as it is given to the board, and the types of image it takes.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::ImageError;

/// The size of the largest image the board takes.
pub(crate) const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// The length of the base64 text of an image of [`MAX_IMAGE_BYTES`].
const MAX_TEXT_LENGTH: usize = MAX_IMAGE_BYTES.div_ceil(3) * 4;

/// A type of image the board takes, which are those Claude Code reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageType {
    Png,
    Jpeg,
    Gif,
    WebP,
}

impl ImageType {
    pub(crate) const ALL: [Self; 4] = [Self::Png, Self::Jpeg, Self::Gif, Self::WebP];

    pub(crate) const fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::WebP => "image/webp",
        }
    }

    pub(crate) const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::WebP => "webp",
        }
    }

    /// The type of the image `data`, by its first bytes.
    fn of(data: &[u8]) -> Option<Self> {
        match data {
            [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', ..] => Some(Self::Png),
            [0xFF, 0xD8, 0xFF, ..] => Some(Self::Jpeg),
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(Self::Gif),
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => Some(Self::WebP),
            _ => None,
        }
    }
}

/// An image of a type and size the board takes.
#[derive(Debug)]
pub(crate) struct Image {
    image_type: ImageType,
    data: Vec<u8>,
}

impl Image {
    /// Reads an image from standard base64 with padding.
    pub(crate) fn from_base64(text: &str) -> Result<Self, ImageError> {
        if text.len() > MAX_TEXT_LENGTH {
            return Err(ImageError::TooLarge);
        }
        let data = STANDARD.decode(text).map_err(|_| ImageError::NotBase64)?;
        if data.len() > MAX_IMAGE_BYTES {
            return Err(ImageError::TooLarge);
        }
        let image_type = ImageType::of(&data).ok_or(ImageError::UnknownType)?;
        Ok(Self { image_type, data })
    }

    pub(crate) const fn image_type(&self) -> ImageType {
        self.image_type
    }

    pub(crate) fn data(&self) -> &[u8] {
        &self.data
    }
}

#[cfg(test)]
mod tests {
    use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE};

    use super::*;

    const PNG_HEAD: &[u8] = b"\x89PNG\r\n\x1a\n";

    fn read(data: &[u8]) -> Result<Image, ImageError> {
        Image::from_base64(&STANDARD.encode(data))
    }

    #[test]
    fn each_type_is_recognised_by_its_first_bytes() {
        let cases: [(&[u8], ImageType); 5] = [
            (b"\x89PNG\r\n\x1a\nrest", ImageType::Png),
            (b"\xff\xd8\xff\xe0rest", ImageType::Jpeg),
            (b"GIF87arest", ImageType::Gif),
            (b"GIF89arest", ImageType::Gif),
            (b"RIFF\x01\x02\x03\x04WEBPrest", ImageType::WebP),
        ];
        for (data, image_type) in cases {
            let image = read(data).unwrap();
            assert_eq!(image.image_type(), image_type);
            assert_eq!(image.data(), data);
        }
    }

    #[test]
    fn anything_else_is_of_no_known_type() {
        let cases: [&[u8]; 9] = [
            b"",
            b"\x89PNG\r\n\x1a",
            b"\xff\xd8",
            b"GIF88a",
            b"GIF89",
            b"RIFF\x01\x02\x03\x04WAVE",
            b"RIFF\x01\x02\x03\x04WEB",
            b" \x89PNG\r\n\x1a\n",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        ];
        for data in cases {
            assert!(
                matches!(read(data), Err(ImageError::UnknownType)),
                "{data:?}"
            );
        }
    }

    #[test]
    fn the_types_are_listed_with_their_media_types_and_extensions() {
        assert_eq!(
            ImageType::ALL.map(|image_type| (image_type.media_type(), image_type.extension())),
            [
                ("image/png", "png"),
                ("image/jpeg", "jpg"),
                ("image/gif", "gif"),
                ("image/webp", "webp"),
            ]
        );
    }

    #[test]
    fn only_standard_base64_with_padding_is_read() {
        // Encodes with a `+`, a `/` and padding, so that each variant differs from the standard.
        let data = [PNG_HEAD, b"\0\xfb\xef\xff\0"].concat();
        let standard = STANDARD.encode(&data);
        assert!(standard.contains('+') && standard.contains('/') && standard.ends_with('='));
        assert!(Image::from_base64(&standard).is_ok());

        let (first, second) = standard.split_at(8);
        let refused = [
            URL_SAFE.encode(&data),
            STANDARD_NO_PAD.encode(&data),
            format!("{first}\n{second}"),
            format!("{standard}\n"),
            format!("data:image/png;base64,{standard}"),
        ];
        for text in refused {
            assert!(
                matches!(Image::from_base64(&text), Err(ImageError::NotBase64)),
                "{text:?}"
            );
        }
    }

    #[test]
    fn an_image_may_have_five_mebibytes_and_no_byte_more() {
        let mut data = PNG_HEAD.to_vec();
        data.resize(5_242_880, 0);
        assert_eq!(read(&data).unwrap().data().len(), 5_242_880);

        data.push(0);
        assert!(matches!(read(&data), Err(ImageError::TooLarge)));
    }

    #[test]
    fn a_text_too_long_for_an_image_is_refused_without_decoding_it() {
        let text = "!".repeat(MAX_TEXT_LENGTH + 1);
        assert!(matches!(
            Image::from_base64(&text),
            Err(ImageError::TooLarge)
        ));
    }
}
