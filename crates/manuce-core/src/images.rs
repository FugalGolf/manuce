//! Lecture minimale des images (JPEG, PNG) : format et dimensions en pixels,
//! sans décoder l'image. Sert à vérifier la résolution de la couverture et à
//! l'intégrer dans l'EPUB et le PDF.

use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
}

impl ImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Png => "png",
        }
    }

    pub fn media_type(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Png => "image/png",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
}

/// Format et dimensions d'une image JPEG ou PNG.
pub fn image_info(data: &[u8]) -> Option<ImageInfo> {
    // PNG : signature, puis le bloc IHDR (largeur et hauteur sur 4 octets).
    if data.len() >= 24 && data.starts_with(b"\x89PNG\r\n\x1a\n") && &data[12..16] == b"IHDR" {
        let width = u32::from_be_bytes(data[16..20].try_into().ok()?);
        let height = u32::from_be_bytes(data[20..24].try_into().ok()?);
        return Some(ImageInfo { format: ImageFormat::Png, width, height });
    }
    // JPEG : on parcourt les segments jusqu'à l'en-tête de trame (SOFn).
    if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 {
        let mut i = 2;
        while i + 9 < data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = data[i + 1];
            match marker {
                0xFF => i += 1,
                0x01 | 0xD0..=0xD8 => i += 2,
                0xD9 | 0xDA => break,
                _ => {
                    let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
                    let is_frame = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
                    if is_frame {
                        let height = u32::from(u16::from_be_bytes([data[i + 5], data[i + 6]]));
                        let width = u32::from(u16::from_be_bytes([data[i + 7], data[i + 8]]));
                        return Some(ImageInfo { format: ImageFormat::Jpeg, width, height });
                    }
                    i += 2 + len;
                }
            }
        }
    }
    None
}

/// Lit une image sur le disque et vérifie qu'elle est utilisable.
pub fn load_image(path: &str) -> Result<(Vec<u8>, ImageInfo), Error> {
    let data =
        std::fs::read(path).map_err(|_| Error::Image(crate::tr!("fichier introuvable ({path})", path = path)))?;
    let info = image_info(&data).ok_or_else(|| {
        Error::Image(crate::tr!("format non pris en charge, JPEG ou PNG uniquement ({path})", path = path))
    })?;
    Ok((data, info))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Petit PNG valide de `w` × `h` pixels (une seule couleur).
    pub(crate) fn tiny_png(w: u32, h: u32) -> Vec<u8> {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            !crc
        }
        fn adler32(data: &[u8]) -> u32 {
            let (mut a, mut b) = (1u32, 0u32);
            for &d in data {
                a = (a + u32::from(d)) % 65521;
                b = (b + a) % 65521;
            }
            (b << 16) | a
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
            out.extend((data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend(data);
            out.extend(&body);
            out.extend(crc32(&body).to_be_bytes());
        }
        // Données brutes : chaque ligne = filtre 0 + pixels RVB.
        let row: Vec<u8> = std::iter::once(0).chain([180, 60, 40].repeat(w as usize)).collect();
        let raw = row.repeat(h as usize);
        // Compression « stockée » (zlib sans compression), par blocs de 65535 octets.
        let mut z = vec![0x78, 0x01];
        let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
        for (k, block) in blocks.iter().enumerate() {
            z.push(u8::from(k == blocks.len() - 1));
            let len = block.len() as u16;
            z.extend(len.to_le_bytes());
            z.extend((!len).to_le_bytes());
            z.extend(*block);
        }
        z.extend(adler32(&raw).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend(w.to_be_bytes());
        ihdr.extend(h.to_be_bytes());
        ihdr.extend([8, 2, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn reads_png_size() {
        let info = image_info(&tiny_png(30, 20)).unwrap();
        assert_eq!((info.format, info.width, info.height), (ImageFormat::Png, 30, 20));
    }

    #[test]
    fn reads_jpeg_size() {
        // En-tête JPEG minimal : SOI, APP0 (court), SOF0 avec hauteur 600 et largeur 400.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
        jpeg.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x02, 0x58, 0x01, 0x90, 0x03]);
        jpeg.extend([0u8; 16]);
        let info = image_info(&jpeg).unwrap();
        assert_eq!((info.format, info.width, info.height), (ImageFormat::Jpeg, 400, 600));
    }

    #[test]
    fn rejects_other_formats() {
        assert!(image_info(b"GIF89a....").is_none());
    }
}
