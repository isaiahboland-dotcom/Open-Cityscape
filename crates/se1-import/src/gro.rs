use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::{Error, Result};

/// Compression mode for packed `.gro` archive entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroCompression {
    Stored,
    Deflated,
}

/// Options controlling non-destructive `.gro` override archive packing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroPackOptions {
    pub compression: GroCompression,
    pub include_dir_entries: bool,
}

impl Default for GroPackOptions {
    fn default() -> Self {
        Self {
            compression: GroCompression::Deflated,
            include_dir_entries: true,
        }
    }
}

/// Normalizes a relative asset path for storage inside a `.gro` PKZIP archive.
///
/// Converts backslashes to forward slashes, strips leading `./`, and rejects
/// empty, absolute, drive-prefixed, trailing-slash, or parent-traversal (`..`) paths.
pub fn normalize_gro_path(raw: &str) -> Result<String> {
    let replaced = raw.replace('\\', "/");
    let mut trimmed = replaced.as_str();
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }

    if trimmed.is_empty() {
        return Err(Error::new(0, "GRO entry path cannot be empty"));
    }
    if trimmed.starts_with('/') {
        return Err(Error::new(
            0,
            format!("GRO entry path must be relative: '{raw}'"),
        ));
    }
    if trimmed.ends_with('/') {
        return Err(Error::new(
            0,
            format!("GRO entry path must refer to a file, not a directory: '{raw}'"),
        ));
    }
    if trimmed.contains(':') {
        return Err(Error::new(
            0,
            format!("GRO entry path must not contain drive prefix or colon: '{raw}'"),
        ));
    }

    let mut segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(Error::new(
                0,
                format!("GRO entry path must not contain '..': '{raw}'"),
            ));
        }
        segments.push(seg);
    }

    if segments.is_empty() {
        return Err(Error::new(
            0,
            format!("GRO entry path has no valid segments: '{raw}'"),
        ));
    }

    Ok(segments.join("/"))
}

/// Packs relative asset paths and raw bytes into a standard PKZIP `.gro` override archive.
pub fn pack_override<I, P, B>(entries: I, opts: GroPackOptions) -> Result<Vec<u8>>
where
    I: IntoIterator<Item = (P, B)>,
    P: AsRef<str>,
    B: AsRef<[u8]>,
{
    let mut normalized: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut dirs: BTreeSet<String> = BTreeSet::new();

    for (path, data) in entries {
        let key = normalize_gro_path(path.as_ref())?;
        if normalized.contains_key(&key) {
            return Err(Error::new(
                0,
                format!("duplicate GRO entry path after normalization: '{key}'"),
            ));
        }
        if opts.include_dir_entries {
            let mut prefix = String::new();
            let parts: Vec<&str> = key.split('/').collect();
            for part in &parts[..parts.len() - 1] {
                prefix.push_str(part);
                prefix.push('/');
                dirs.insert(prefix.clone());
            }
        }
        normalized.insert(key, data.as_ref().to_vec());
    }

    let cursor = Cursor::new(Vec::new());
    let mut writer = ZipWriter::new(cursor);

    if opts.include_dir_entries {
        let dir_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for dir in &dirs {
            writer
                .add_directory(dir, dir_opts)
                .map_err(|e| Error::new(0, format!("failed to add GRO directory '{dir}': {e}")))?;
        }
    }

    let method = match opts.compression {
        GroCompression::Stored => CompressionMethod::Stored,
        GroCompression::Deflated => CompressionMethod::Deflated,
    };
    let file_opts = SimpleFileOptions::default().compression_method(method);

    for (path, bytes) in &normalized {
        writer
            .start_file(path, file_opts)
            .map_err(|e| Error::new(0, format!("failed to start GRO entry '{path}': {e}")))?;
        writer
            .write_all(bytes)
            .map_err(|e| Error::new(0, format!("failed to write GRO entry '{path}': {e}")))?;
    }

    let finished = writer
        .finish()
        .map_err(|e| Error::new(0, format!("failed to finalize GRO archive: {e}")))?;
    Ok(finished.into_inner())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;
    use crate::mdl::{encode_static_v10, MdlEncodeOptions, MdlFile};
    use crate::tex::{encode_v4, PixelFormat, TexEncodeOptions, TexFile};

    #[test]
    fn test_normalize_gro_path() {
        assert_eq!(
            normalize_gro_path(r"Textures\Mod\Test.tex").unwrap(),
            "Textures/Mod/Test.tex"
        );
        assert_eq!(
            normalize_gro_path("./Models/Mod/Cube.mdl").unwrap(),
            "Models/Mod/Cube.mdl"
        );
        assert!(normalize_gro_path("").is_err());
        assert!(normalize_gro_path("/abs/path.tex").is_err());
        assert!(normalize_gro_path("../evil.tex").is_err());
        assert!(normalize_gro_path("Textures/../evil.tex").is_err());
        assert!(normalize_gro_path("C:/Windows/file.tex").is_err());
        assert!(normalize_gro_path("Textures/Mod/").is_err());
    }

    #[test]
    fn test_pack_override_deflated_and_stored_round_trip() {
        let tex_bytes = encode_v4(
            2,
            2,
            &[
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ],
            PixelFormat::Rgba8,
            TexEncodeOptions::default(),
        )
        .unwrap();
        let mdl_bytes = encode_static_v10(
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1 2/2 3/3\n",
            &MdlEncodeOptions::default(),
        )
        .unwrap();

        for compression in [GroCompression::Deflated, GroCompression::Stored] {
            let opts = GroPackOptions {
                compression,
                include_dir_entries: true,
            };
            let gro_bytes = pack_override(
                [
                    (r"Textures\Mod\Test.tex", tex_bytes.as_slice()),
                    ("Models/Mod/Tri.mdl", mdl_bytes.as_slice()),
                ],
                opts,
            )
            .unwrap();

            let mut archive = zip::ZipArchive::new(Cursor::new(gro_bytes)).unwrap();
            let names: Vec<String> = (0..archive.len())
                .map(|i| archive.by_index(i).unwrap().name().to_string())
                .collect();
            assert!(names.contains(&"Textures/".to_string()));
            assert!(names.contains(&"Textures/Mod/".to_string()));
            assert!(names.contains(&"Models/".to_string()));
            assert!(names.contains(&"Models/Mod/".to_string()));
            assert!(names.contains(&"Textures/Mod/Test.tex".to_string()));
            assert!(names.contains(&"Models/Mod/Tri.mdl".to_string()));

            let mut read_tex = Vec::new();
            archive
                .by_name("Textures/Mod/Test.tex")
                .unwrap()
                .read_to_end(&mut read_tex)
                .unwrap();
            assert_eq!(read_tex, tex_bytes);
            assert!(TexFile::parse(&read_tex).is_ok());

            let mut read_mdl = Vec::new();
            archive
                .by_name("Models/Mod/Tri.mdl")
                .unwrap()
                .read_to_end(&mut read_mdl)
                .unwrap();
            assert_eq!(read_mdl, mdl_bytes);
            assert!(MdlFile::parse(&read_mdl).is_ok());
        }
    }

    #[test]
    fn test_pack_override_rejects_duplicates() {
        let res = pack_override(
            [
                (r"Textures\Mod\Test.tex", b"a".as_slice()),
                ("Textures/Mod/Test.tex", b"b".as_slice()),
            ],
            GroPackOptions::default(),
        );
        assert!(res.is_err());
    }
}
