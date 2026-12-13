//! Every EXIF and XMP tag of an image as text ([`RawTags`]).
//!
//! The typed extraction in the parent module reads a fixed set of tags
//! (standard EXIF plus DJI's `drone-dji:` XMP). Other drones keep their
//! telemetry under their own XMP namespaces, so a drone recipe needs to see
//! *every* tag. This module lists them, pure and total: a quirk in a tag
//! never fails the import.
//!
//! Keys are `EXIF:<TagName>` (primary image only) and `XMP:<prefix>:<Name>`
//! for both XMP serialisations (`prefix:Name="value"` attributes and
//! `<prefix:Name>value</prefix:Name>` elements). Namespace declarations and
//! RDF structure are skipped; so are long binary EXIF values (`MakerNote`).

use crate::models::drone_profile::RawTags;

/// Most tags kept per image, so a huge packet cannot balloon memory.
const MAX_TAGS: usize = 512;
/// Longest value kept, in characters.
const MAX_VALUE_CHARS: usize = 256;
/// Longest binary (BYTE/UNDEFINED) EXIF value listed, in bytes.
const MAX_BINARY_BYTES: usize = 64;
/// XMP prefixes that are structure, not data.
const SKIPPED_PREFIXES: &[&str] = &["xmlns", "xml", "rdf", "x"];

/// Lists the primary-image EXIF fields and every XMP property.
///
/// Pure, total. `exif` is the parsed EXIF block if any, `xmp` the raw XMP
/// packet bytes if any. On a key seen twice the first value wins.
pub(super) fn collect_raw_tags(exif: Option<&exif::Exif>, xmp: Option<&[u8]>) -> RawTags {
    let mut tags = RawTags::new();
    if let Some(exif) = exif {
        exif_tags(exif, &mut tags);
    }
    if let Some(xmp) = xmp {
        let text = String::from_utf8_lossy(xmp);
        let packet =
            super::xmp_packet_span(&text).map_or(&text[..], |(start, end)| &text[start..end]);
        xmp_tags(packet, &mut tags);
    }
    tags
}

fn exif_tags(exif: &exif::Exif, tags: &mut RawTags) {
    for field in exif.fields() {
        if tags.len() >= MAX_TAGS {
            return;
        }
        if field.ifd_num != exif::In::PRIMARY {
            continue;
        }
        let binary_len = match &field.value {
            exif::Value::Byte(bytes) | exif::Value::Undefined(bytes, _) => Some(bytes.len()),
            _ => None,
        };
        if binary_len.is_some_and(|len| len > MAX_BINARY_BYTES) {
            continue;
        }
        let value = field.display_value().to_string();
        insert(tags, format!("EXIF:{}", field.tag), &value);
    }
}

/// Scans XMP text for `prefix:Name` properties.
///
/// Every index the scan stops at is an ASCII byte, so all slices fall on
/// UTF-8 boundaries.
fn xmp_tags(text: &str, tags: &mut RawTags) {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() && tags.len() < MAX_TAGS {
        let starts_name = bytes[i].is_ascii_alphabetic() && (i == 0 || !is_name_char(bytes[i - 1]));
        if !starts_name {
            i += 1;
            continue;
        }
        let prefix_end = scan_name(bytes, i);
        if bytes.get(prefix_end) != Some(&b':') {
            i = prefix_end;
            continue;
        }
        let local_start = prefix_end + 1;
        let local_end = scan_name(bytes, local_start);
        if local_end == local_start {
            i = local_start;
            continue;
        }
        let prefix = &text[i..prefix_end];
        let local = &text[local_start..local_end];
        let is_element = i > 0 && bytes[i - 1] == b'<';
        let after = skip_whitespace(bytes, local_end);
        let found = if is_element {
            element_value(text, after, prefix, local)
        } else {
            attribute_value(text, after)
        };
        match found {
            Some((value, next)) => {
                if !SKIPPED_PREFIXES.contains(&prefix) {
                    insert(tags, format!("XMP:{prefix}:{local}"), value);
                }
                i = next;
            }
            None => i = local_end,
        }
    }
}

/// `<prefix:Name>value</prefix:Name>`: the text when the element holds only
/// text, and the index after it.
fn element_value<'a>(
    text: &'a str,
    at: usize,
    prefix: &str,
    local: &str,
) -> Option<(&'a str, usize)> {
    if text.as_bytes().get(at) != Some(&b'>') {
        return None;
    }
    let start = at + 1;
    let end = text[start..]
        .find('<')
        .map_or(text.len(), |offset| start + offset);
    let closing = format!("</{prefix}:{local}>");
    text[end..]
        .starts_with(&closing)
        .then(|| (&text[start..end], end + closing.len()))
}

/// `= "value"` or `= 'value'`: the value and the index after it.
fn attribute_value(text: &str, at: usize) -> Option<(&str, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b'=') {
        return None;
    }
    let open = skip_whitespace(bytes, at + 1);
    let quote = *bytes
        .get(open)
        .filter(|byte| matches!(byte, b'"' | b'\''))?;
    let start = open + 1;
    let end = bytes[start..]
        .iter()
        .position(|byte| *byte == quote)
        .map_or(bytes.len(), |offset| start + offset);
    Some((&text[start..end], (end + 1).min(bytes.len())))
}

fn insert(tags: &mut RawTags, key: String, value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    tags.entry(key)
        .or_insert_with(|| value.chars().take(MAX_VALUE_CHARS).collect());
}

fn is_name_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
}

fn scan_name(bytes: &[u8], from: usize) -> usize {
    from + bytes[from..]
        .iter()
        .take_while(|byte| is_name_char(**byte))
        .count()
}

fn skip_whitespace(bytes: &[u8], from: usize) -> usize {
    from + bytes[from.min(bytes.len())..]
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKET: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:drone-dji="http://www.dji.com/drone-dji/1.0/"
    xmlns:Camera="http://pix4d.com/camera/1.0/"
    drone-dji:RelativeAltitude="+60.20"
    drone-dji:GimbalYawDegree='-12.5'
    Camera:Yaw="301.2">
   <Camera:AboveGround>59.9</Camera:AboveGround>
   <Camera:BandName><rdf:Seq><rdf:li>Red</rdf:li></rdf:Seq></Camera:BandName>
   <dc:title>Flight: 2024:01:02</dc:title>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    #[test]
    fn lists_attribute_and_element_properties() {
        let tags = collect_raw_tags(None, Some(PACKET.as_bytes()));
        let expected = [
            ("XMP:Camera:AboveGround", "59.9"),
            ("XMP:Camera:Yaw", "301.2"),
            ("XMP:dc:title", "Flight: 2024:01:02"),
            ("XMP:drone-dji:GimbalYawDegree", "-12.5"),
            ("XMP:drone-dji:RelativeAltitude", "+60.20"),
        ];
        let got: Vec<_> = tags.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(got, expected);
    }

    #[test]
    fn survives_truncated_and_hostile_text() {
        for text in [
            "Camera:Yaw=\"12",
            "<Camera:Yaw>12",
            "a:",
            ":b",
            "é:ü=\"x\" Ünïcode:Name=\"ok\"",
            "",
        ] {
            let _ = collect_raw_tags(None, Some(text.as_bytes()));
        }
        let tags = collect_raw_tags(None, Some("Camera:Yaw=\"12".as_bytes()));
        assert_eq!(tags.get("XMP:Camera:Yaw").map(String::as_str), Some("12"));
    }

    #[test]
    fn caps_tag_count_and_value_length() {
        let many: String = (0..MAX_TAGS + 50)
            .map(|n| format!("p:T{n}=\"{}\" ", "v".repeat(400)))
            .collect();
        let tags = collect_raw_tags(None, Some(many.as_bytes()));
        assert_eq!(tags.len(), MAX_TAGS);
        assert!(tags
            .values()
            .all(|value| value.chars().count() == MAX_VALUE_CHARS));
    }
}
