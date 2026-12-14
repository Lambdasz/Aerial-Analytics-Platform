use std::fs::File;
use std::io::Write;

use crate::modules::module_03::ortho_source::import_raster::image_decoder_io::decode_and_scale_png;

#[test]
fn test_decode_png_indexed_palette_normalized() {
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, 4, 4);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(&[
            255, 0, 0, // 0: Red
            0, 255, 0, // 1: Green
            0, 0, 255, // 2: Blue
            255, 255, 0, // 3: Yellow
        ]);
        let mut writer = encoder.write_header().expect("Gagal menulis header PNG");
        let data = [
            0, 1, 2, 3, // row 0
            3, 2, 1, 0, // row 1
            1, 0, 3, 2, // row 2
            2, 3, 0, 1, // row 3
        ];
        writer
            .write_image_data(&data)
            .expect("Gagal menulis piksel PNG");
    }

    let temp_dir = std::env::temp_dir().join(format!("test_png_indexed_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let test_file = temp_dir.join("test_indexed.png");
    {
        let mut f = File::create(&test_file).expect("Gagal membuat test file");
        f.write_all(&png_bytes).expect("Gagal menulis bytes PNG");
    }

    let res = decode_and_scale_png(&test_file, 4);
    assert!(
        res.is_ok(),
        "PNG Indexed harus berhasil didecode dengan normalisasi: {:?}",
        res.err()
    );
    let (dynamic_img, has_alpha) = res.unwrap();
    assert!(!has_alpha);
    assert_eq!(dynamic_img.width(), 4);
    assert_eq!(dynamic_img.height(), 4);

    let _ = std::fs::remove_file(test_file);
    let _ = std::fs::remove_dir(temp_dir);
}

#[test]
fn test_decode_png_16bit_grayscale_normalized() {
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, 4, 4);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        let mut writer = encoder.write_header().expect("Gagal menulis header PNG");
        let data = vec![128u8; 32];
        writer
            .write_image_data(&data)
            .expect("Gagal menulis piksel 16-bit");
    }

    let temp_dir = std::env::temp_dir().join(format!("test_png_16bit_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let test_file = temp_dir.join("test_16bit.png");
    {
        let mut f = File::create(&test_file).expect("Gagal membuat test file");
        f.write_all(&png_bytes).expect("Gagal menulis bytes PNG");
    }

    let res = decode_and_scale_png(&test_file, 4);
    assert!(
        res.is_ok(),
        "PNG 16-bit harus berhasil didecode dengan normalisasi: {:?}",
        res.err()
    );
    let (dynamic_img, has_alpha) = res.unwrap();
    assert!(!has_alpha);
    assert_eq!(dynamic_img.width(), 4);
    assert_eq!(dynamic_img.height(), 4);

    let _ = std::fs::remove_file(test_file);
    let _ = std::fs::remove_dir(temp_dir);
}
