use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::job_lifecycle_io::CancellationToken;
use crate::modules::module_03::ortho_source::resampler_struct::ChannelCount;
use crate::modules::module_03::ortho_source::streaming_resampler_logic::{
    resample_buffer_parallel, StreamingResampler,
};

/// Implementasi referensi naif (full frame area averaging) untuk memverifikasi fidelitas.
fn naive_box_filter(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    channels: usize,
) -> Vec<u8> {
    let scale_x = src_w as f64 / dst_w as f64;
    let scale_y = src_h as f64 / dst_h as f64;
    let mut out = vec![0u8; dst_w as usize * dst_h as usize * channels];

    for y_out in 0..dst_h {
        let top_in = y_out as f64 * scale_y;
        let bot_in = (y_out + 1) as f64 * scale_y;

        for x_out in 0..dst_w {
            let left_in = x_out as f64 * scale_x;
            let right_in = (x_out + 1) as f64 * scale_x;

            let mut sums = vec![0.0f64; channels];
            let mut total_w = 0.0f64;

            let y_start = top_in.floor() as usize;
            let y_end = (bot_in.ceil() as usize).min(src_h as usize);
            let x_start = left_in.floor() as usize;
            let x_end = (right_in.ceil() as usize).min(src_w as usize);

            for in_y in y_start..y_end {
                let wy = (in_y as f64 + 1.0).min(bot_in) - (in_y as f64).max(top_in);
                if wy <= 0.0 {
                    continue;
                }
                for in_x in x_start..x_end {
                    let wx = (in_x as f64 + 1.0).min(right_in) - (in_x as f64).max(left_in);
                    if wx <= 0.0 {
                        continue;
                    }
                    let w = wx * wy;
                    total_w += w;
                    let src_idx = (in_y * src_w as usize + in_x) * channels;
                    for c in 0..channels {
                        sums[c] += src[src_idx + c] as f64 * w;
                    }
                }
            }

            let out_idx = (y_out as usize * dst_w as usize + x_out as usize) * channels;
            for c in 0..channels {
                let v = if total_w > 0.0 {
                    (sums[c] / total_w).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                };
                out[out_idx + c] = v;
            }
        }
    }

    out
}

#[test]
fn test_fidelity_against_naive_reference_synthetic_gradient_and_edges() {
    // Ukuran non-integer scale factor: 103 x 77 -> 31 x 23 (RGB 3 channel)
    let src_w = 103u32;
    let src_h = 77u32;
    let dst_w = 31u32;
    let channels = 3usize;

    let mut src_data = vec![0u8; src_w as usize * src_h as usize * channels];
    for y in 0..src_h {
        for x in 0..src_w {
            let idx = (y as usize * src_w as usize + x as usize) * channels;
            // Buat pola gradien + tepi tajam (checkerboard di pinggir)
            src_data[idx] = ((x * 255) / src_w) as u8;
            src_data[idx + 1] = ((y * 255) / src_h) as u8;
            src_data[idx + 2] = if (x + y) % 2 == 0 { 255 } else { 0 };
        }
    }

    let mut resampler = StreamingResampler::new(
        src_w,
        src_h,
        dst_w, // dst_w adalah sisi terpanjang
        ChannelCount::Rgb,
    )
    .unwrap();

    for y in 0..src_h {
        let row_start = y as usize * src_w as usize * channels;
        let row_end = row_start + src_w as usize * channels;
        resampler
            .push_row_u8(y, &src_data[row_start..row_end], None)
            .unwrap();
    }

    let resampled = resampler.finish().unwrap();
    let naive = naive_box_filter(
        &src_data,
        src_w,
        src_h,
        resampled.width,
        resampled.height,
        channels,
    );

    assert_eq!(resampled.data.len(), naive.len());

    // Verifikasi deviasi maksimal <= 1 LSB akibat pembulatan floating point
    let mut max_diff = 0i32;
    for (&act, &exp) in resampled.data.iter().zip(naive.iter()) {
        let diff = (act as i32 - exp as i32).abs();
        if diff > max_diff {
            max_diff = diff;
        }
    }
    assert!(
        max_diff <= 1,
        "Deviasi streaming resampler terhadap naive reference melebihi 1 LSB! max_diff = {}",
        max_diff
    );
}

#[test]
fn test_no_upscale_when_source_smaller_than_target() {
    let src_w = 200u32;
    let src_h = 150u32;
    let max_target = 4096u32; // Jauh lebih besar dari sumber

    let resampler = StreamingResampler::new(src_w, src_h, max_target, ChannelCount::Rgba).unwrap();
    // Dimensi tujuan harus tetap 200 x 150 (tanpa upscale!)
    assert_eq!(resampler.dst_width(), 200);
    assert_eq!(resampler.dst_height(), 150);
}

#[test]
fn test_cancellation_per_row() {
    let cancel_token = CancellationToken::new();
    let mut resampler = StreamingResampler::new(100, 100, 50, ChannelCount::Rgb).unwrap();

    // Push baris 0 sukses
    let dummy_row = vec![128u8; 100 * 3];
    resampler
        .push_row_u8(0, &dummy_row, Some(&cancel_token))
        .unwrap();

    // Batalkan
    cancel_token.cancel();

    // Push baris 1 harus langsung gagal dengan OrthoImportError::Dibatalkan
    let res = resampler.push_row_u8(1, &dummy_row, Some(&cancel_token));
    match res {
        Err(OrthoImportError::Dibatalkan) => {}
        other => panic!("Harusnya Dibatalkan, didapat: {:?}", other),
    }
}

#[test]
fn test_u16_input_and_percentile_range_mapping() {
    let src_w = 10u32;
    let src_h = 10u32;
    let mut resampler = StreamingResampler::new(src_w, src_h, 5, ChannelCount::Gray).unwrap();

    // Baris berisi 1000 (min), 3000 (mid), 5000 (max)
    let row_data = vec![
        1000u16, 1000, 3000, 3000, 5000, 5000, 1000, 3000, 5000, 5000,
    ];
    for y in 0..src_h {
        resampler
            .push_row_u16(y, &row_data, 1000.0, 5000.0, None)
            .unwrap();
    }

    let res = resampler.finish().unwrap();
    assert_eq!(res.width, 5);
    assert_eq!(res.height, 5);
    // Piksel pertama adalah rata-rata dari 1000 -> harus 0
    assert_eq!(res.data[0], 0);
    // Piksel kedua adalah rata-rata dari 3000 -> harus ~128
    assert!((res.data[1] as i32 - 128).abs() <= 2);
    // Piksel ketiga adalah rata-rata dari 5000 -> harus 255
    assert_eq!(res.data[2], 255);
}

#[test]
fn test_rgba_straight_alpha_resampling_no_dark_fringe() {
    let src_w = 4u32;
    let src_h = 4u32;
    let mut resampler = StreamingResampler::new(src_w, src_h, 2, ChannelCount::Rgba).unwrap();

    // 4 baris:
    // Baris 0, 1: 2 piksel transparan (0,0,0,0), lalu 2 piksel opaque (100, 150, 200, 255)
    // Baris 2, 3: seluruh 4 piksel transparan (0,0,0,0)
    let top_row = vec![
        0u8, 0, 0, 0, // Px 0: transparan
        0, 0, 0, 0, // Px 1: transparan
        100, 150, 200, 255, // Px 2: opaque
        100, 150, 200, 255, // Px 3: opaque
    ];
    let transparent_row = vec![0u8; 16];

    resampler.push_row_u8(0, &top_row, None).unwrap();
    resampler.push_row_u8(1, &top_row, None).unwrap();
    resampler.push_row_u8(2, &transparent_row, None).unwrap();
    resampler.push_row_u8(3, &transparent_row, None).unwrap();

    let res = resampler.finish().unwrap();
    assert_eq!(res.width, 2);
    assert_eq!(res.height, 2);

    // Px (0,0) [Top-Left] di output 2x2 menggabungkan 4 piksel transparan (0,0,0,0) -> harus (0,0,0,0)
    assert_eq!(&res.data[0..4], &[0, 0, 0, 0]);

    // Px (1,0) [Top-Right] di output 2x2 menggabungkan 4 piksel opaque (100, 150, 200, 255) -> harus (100, 150, 200, 255)
    assert_eq!(&res.data[4..8], &[100, 150, 200, 255]);

    // Px (0,1) & Px (1,1) [Bottom row] di output 2x2 menggabungkan baris transparan -> harus (0,0,0,0)
    assert_eq!(&res.data[8..12], &[0, 0, 0, 0]);
    assert_eq!(&res.data[12..16], &[0, 0, 0, 0]);
}

#[test]
fn test_parallel_buffer_resample_matches_naive_and_alpha() {
    let src_w = 103u32;
    let src_h = 77u32;
    let dst_w = 31u32;
    let channels = 3usize;
    let mut src_data = vec![0u8; src_w as usize * src_h as usize * channels];
    for y in 0..src_h {
        for x in 0..src_w {
            let idx = (y as usize * src_w as usize + x as usize) * channels;
            src_data[idx] = ((x * 255) / src_w) as u8;
            src_data[idx + 1] = ((y * 255) / src_h) as u8;
            src_data[idx + 2] = if (x + y) % 2 == 0 { 255 } else { 0 };
        }
    }

    let resampled =
        resample_buffer_parallel(&src_data, src_w, src_h, dst_w, ChannelCount::Rgb).unwrap();
    let naive = naive_box_filter(
        &src_data,
        src_w,
        src_h,
        resampled.width,
        resampled.height,
        channels,
    );
    assert_eq!(resampled.data.len(), naive.len());
    let max_diff = resampled
        .data
        .iter()
        .zip(naive.iter())
        .map(|(&a, &e)| (a as i32 - e as i32).abs())
        .max()
        .unwrap_or(0);
    assert!(max_diff <= 1);

    // Verifikasi RGBA straight alpha
    let rgba_src = [
        0u8, 0, 0, 0, 0, 0, 0, 0, 100, 150, 200, 255, 100, 150, 200, 255, 0, 0, 0, 0, 0, 0, 0, 0,
        100, 150, 200, 255, 100, 150, 200, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let rgba_res = resample_buffer_parallel(&rgba_src, 4, 4, 2, ChannelCount::Rgba).unwrap();
    assert_eq!(&rgba_res.data[0..4], &[0, 0, 0, 0]);
    assert_eq!(&rgba_res.data[4..8], &[100, 150, 200, 255]);
    assert_eq!(&rgba_res.data[8..16], &[0; 8]);
}
