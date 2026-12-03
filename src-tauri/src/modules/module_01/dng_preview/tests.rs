use super::*;

/// An IFD entry value in a fixture: a literal number, or a reference to
/// one of the fixture's blobs, patched with its offset when built.
enum FixtureValue {
    Number(u32),
    Blob(usize),
}

/// One IFD in a fixture.
struct FixtureIfd {
    entries: Vec<(u16, u16, u32, FixtureValue)>,
    next: Option<usize>,
}

/// Builds little-endian TIFF fixtures for the preview reader.
///
/// The layout is header, then every IFD in the order they were added,
/// then every blob. IFD 0 is the one the TIFF header points at, so a
/// fixture that needs a thumbnail adds its IFD 0 first and links to the
/// later IFD with [`TiffFixture::link`].
#[derive(Default)]
struct TiffFixture {
    ifds: Vec<FixtureIfd>,
    blobs: Vec<Vec<u8>>,
}

impl TiffFixture {
    fn new() -> Self {
        Self::default()
    }

    /// Registers a blob and returns its index.
    fn blob(&mut self, bytes: Vec<u8>) -> usize {
        self.blobs.push(bytes);
        self.blobs.len() - 1
    }

    /// Registers an IFD and returns its index.
    fn ifd(&mut self, entries: Vec<(u16, u16, u32, FixtureValue)>) -> usize {
        self.ifds.push(FixtureIfd {
            entries,
            next: None,
        });
        self.ifds.len() - 1
    }

    /// Makes the IFD `from` point at the IFD `to`.
    fn link(&mut self, from: usize, to: usize) {
        self.ifds[from].next = Some(to);
    }

    /// The byte offset of every IFD in the current layout.
    fn ifd_offsets(&self) -> Vec<usize> {
        let mut offsets = Vec::with_capacity(self.ifds.len());
        let mut position = 8usize;
        for ifd in &self.ifds {
            offsets.push(position);
            position += 2 + ifd.entries.len() * 12 + 4;
        }
        offsets
    }

    /// Lays the fixture out and returns the file bytes.
    fn build(&self) -> Vec<u8> {
        let ifd_offsets = self.ifd_offsets();
        let mut blob_offsets = Vec::with_capacity(self.blobs.len());
        let mut position = 8usize;
        for ifd in &self.ifds {
            position += 2 + ifd.entries.len() * 12 + 4;
        }
        for blob in &self.blobs {
            blob_offsets.push(position);
            position += blob.len();
            if position % 2 == 1 {
                position += 1;
            }
        }

        let mut out = vec![0x49, 0x49, 0x2A, 0x00];
        out.extend_from_slice(&(ifd_offsets[0] as u32).to_le_bytes());
        for ifd in &self.ifds {
            out.extend_from_slice(&(ifd.entries.len() as u16).to_le_bytes());
            for (tag, typ, count, value) in &ifd.entries {
                out.extend_from_slice(&tag.to_le_bytes());
                out.extend_from_slice(&typ.to_le_bytes());
                out.extend_from_slice(&count.to_le_bytes());
                let raw = match value {
                    FixtureValue::Number(number) => *number,
                    FixtureValue::Blob(index) => blob_offsets[*index] as u32,
                };
                out.extend_from_slice(&raw.to_le_bytes());
            }
            let next = ifd.next.map(|index| ifd_offsets[index] as u32).unwrap_or(0);
            out.extend_from_slice(&next.to_le_bytes());
        }
        for blob in &self.blobs {
            out.extend_from_slice(blob);
            if out.len() % 2 == 1 {
                out.push(0);
            }
        }
        out
    }
}

/// A JPEG blob of the requested total length, with the start and end
/// markers a real file carries.
fn jpeg_bytes(total: usize) -> Vec<u8> {
    let total = total.max(4);
    let mut bytes = vec![0x11u8; total];
    bytes[0] = 0xFF;
    bytes[1] = 0xD8;
    bytes[total - 2] = 0xFF;
    bytes[total - 1] = 0xD9;
    bytes
}

/// Writes a fixture to a `.dng` in a fresh temp directory and returns the
/// path.
fn write_dng(dir: &std::path::Path, name: &str, fixture: &TiffFixture) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, fixture.build()).expect("write fixture");
    path
}

#[test]
fn preview_tags_return_the_stored_bytes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    let blob = fixture.blob(jpeg_bytes(64));
    fixture.ifd(vec![
        (PREVIEW_IMAGE_START, 4, 1, FixtureValue::Blob(blob)),
        (PREVIEW_IMAGE_LENGTH, 4, 1, FixtureValue::Number(64)),
    ]);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    let preview = read_dng_preview(&path).expect("preview");
    assert_eq!(preview, jpeg_bytes(64));
}

#[test]
fn ifd1_interchange_format_is_used_without_preview_tags() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    let blob = fixture.blob(jpeg_bytes(80));
    let ifd0 = fixture.ifd(vec![(256, 4, 1, FixtureValue::Number(400))]);
    let ifd1 = fixture.ifd(vec![
        (JPEG_INTERCHANGE_FORMAT, 4, 1, FixtureValue::Blob(blob)),
        (
            JPEG_INTERCHANGE_FORMAT_LENGTH,
            4,
            1,
            FixtureValue::Number(80),
        ),
    ]);
    fixture.link(ifd0, ifd1);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    let preview = read_dng_preview(&path).expect("preview");
    assert_eq!(preview, jpeg_bytes(80));
}

#[test]
fn ifd0_interchange_format_is_used_without_a_thumbnail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    let blob = fixture.blob(jpeg_bytes(48));
    fixture.ifd(vec![
        (JPEG_INTERCHANGE_FORMAT, 4, 1, FixtureValue::Blob(blob)),
        (
            JPEG_INTERCHANGE_FORMAT_LENGTH,
            4,
            1,
            FixtureValue::Number(48),
        ),
    ]);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    let preview = read_dng_preview(&path).expect("preview");
    assert_eq!(preview, jpeg_bytes(48));
}

#[test]
fn a_sub_ifd_preview_is_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    let blob = fixture.blob(jpeg_bytes(32));
    let ifd0 = fixture.ifd(vec![(256, 4, 1, FixtureValue::Number(400))]);
    let sub = fixture.ifd(vec![
        (JPEG_INTERCHANGE_FORMAT, 4, 1, FixtureValue::Blob(blob)),
        (
            JPEG_INTERCHANGE_FORMAT_LENGTH,
            4,
            1,
            FixtureValue::Number(32),
        ),
    ]);
    // The SubIFDs tag on IFD0 points at the reduced-resolution IFD. That
    // offset depends on the layout, which depends on this entry being
    // present, so the entry is added first and patched once the offsets
    // are known.
    fixture.ifds[ifd0]
        .entries
        .push((SUB_IFD_TAG, 4, 1, FixtureValue::Number(0)));
    let offsets = fixture.ifd_offsets();
    fixture.ifds[ifd0]
        .entries
        .last_mut()
        .expect("subifd entry")
        .3 = FixtureValue::Number(offsets[sub] as u32);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    let preview = read_dng_preview(&path).expect("preview");
    assert_eq!(preview, jpeg_bytes(32));
}

#[test]
fn the_largest_valid_jpeg_wins() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    let small = fixture.blob(jpeg_bytes(40));
    let large = fixture.blob(jpeg_bytes(400));
    let ifd0 = fixture.ifd(vec![
        (PREVIEW_IMAGE_START, 4, 1, FixtureValue::Blob(small)),
        (PREVIEW_IMAGE_LENGTH, 4, 1, FixtureValue::Number(40)),
    ]);
    let ifd1 = fixture.ifd(vec![
        (JPEG_INTERCHANGE_FORMAT, 4, 1, FixtureValue::Blob(large)),
        (
            JPEG_INTERCHANGE_FORMAT_LENGTH,
            4,
            1,
            FixtureValue::Number(400),
        ),
    ]);
    fixture.link(ifd0, ifd1);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    let preview = read_dng_preview(&path).expect("preview");
    assert_eq!(preview, jpeg_bytes(400));
}

#[test]
fn a_strip_payload_is_not_a_preview() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    // Raw sensor data: no JPEG marker at the front.
    let strip = fixture.blob(vec![0x00, 0x01, 0x02, 0x03, 0x04, 0x05]);
    fixture.ifd(vec![
        (PREVIEW_IMAGE_START, 4, 1, FixtureValue::Blob(strip)),
        (PREVIEW_IMAGE_LENGTH, 4, 1, FixtureValue::Number(6)),
    ]);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    match read_dng_preview(&path) {
        Err(MetadataError::PreviewUnavailable { path: got }) => {
            assert_eq!(got, path.display().to_string());
        }
        other => panic!("expected PreviewUnavailable, got {other:?}"),
    }
}

#[test]
fn a_dng_without_any_preview_reports_it_as_unavailable() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    fixture.ifd(vec![
        (256, 4, 1, FixtureValue::Number(400)),
        (257, 4, 1, FixtureValue::Number(300)),
    ]);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    match read_dng_preview(&path) {
        Err(MetadataError::PreviewUnavailable { path: got }) => {
            assert_eq!(got, path.display().to_string());
        }
        other => panic!("expected PreviewUnavailable, got {other:?}"),
    }
}

#[test]
fn a_preview_over_the_cap_is_ignored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut fixture = TiffFixture::new();
    let oversized = fixture.blob(jpeg_bytes(MAX_PREVIEW_BYTES + 1));
    fixture.ifd(vec![
        (PREVIEW_IMAGE_START, 4, 1, FixtureValue::Blob(oversized)),
        (
            PREVIEW_IMAGE_LENGTH,
            4,
            1,
            FixtureValue::Number((MAX_PREVIEW_BYTES + 1) as u32),
        ),
    ]);
    let path = write_dng(dir.path(), "a.dng", &fixture);

    match read_dng_preview(&path) {
        Err(MetadataError::PreviewUnavailable { .. }) => {}
        other => panic!("expected PreviewUnavailable, got {other:?}"),
    }
}

#[test]
fn a_jpeg_is_not_read_as_a_dng_preview() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, jpeg_bytes(32)).expect("write fixture");
    match read_dng_preview(&path) {
        Err(MetadataError::UnsupportedFormat {
            path: got,
            extension,
        }) => {
            assert_eq!(got, path.display().to_string());
            assert_eq!(extension, "jpg");
        }
        other => panic!("expected UnsupportedFormat, got {other:?}"),
    }
}

#[test]
fn a_missing_dng_is_an_io_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("missing.dng");
    match read_dng_preview(&path) {
        Err(MetadataError::Io(_)) => {}
        other => panic!("expected Io, got {other:?}"),
    }
}
