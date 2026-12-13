//! Berkas ini berisi logika streaming resampler murni dengan algoritma Box Filter (Area Averaging).
//!
//! Catatan fungsi bawaan Rust: antrean baris streaming memakai `std::collections::VecDeque`;
//! perhitungan bobot dan clamping piksel memanfaatkan `f64::{floor, ceil, round, clamp, min, max}`
//! serta iterator `enumerate`, `filter_map`, dan `zip`.
//!
//! Daftar Struktur & Logika Resampling:
//! - `ChannelCount`: Enum penentu jumlah kanal format citra (Gray, Rgb, Rgba).
//! - `HorizContribution`: Struktur bobot kontribusi horizontal piksel input terhadap piksel target.
//! - `StreamingResampler`: Engine akumulator streaming baris-demi-baris hemat memori (< 1 MB RAM aktif).
//! - Menghitung integrasi bobot area kontinu (Box Filter) untuk u8 dan u16 (dengan contrast stretch) tanpa alokasi frame penuh.

use std::collections::VecDeque;

use rayon::prelude::*;

use super::job_lifecycle_io::CancellationToken;
pub(crate) use super::resampler_struct::ActiveRowAccumulator;
pub use super::resampler_struct::{
    ChannelCount, ColMapping, HorizContribution, ResampledImage, StreamingResampler,
};
use crate::modules::module_03::error::OrthoImportError;

/// Menghitung tabel kontribusi box-filter horizontal untuk setiap kolom output.
pub(crate) fn precompute_horiz_mappings(src_width: u32, dst_width: u32) -> Vec<ColMapping> {
    let scale_x = src_width as f64 / dst_width as f64;
    (0..dst_width)
        .map(|x_out| {
            let left_in = x_out as f64 * scale_x;
            let right_in = (x_out + 1) as f64 * scale_x;
            let in_x_start = left_in.floor() as usize;
            let in_x_end = (right_in.ceil() as usize).min(src_width as usize);

            let contributions = (in_x_start..in_x_end)
                .filter_map(|in_x| {
                    let overlap_left = (in_x as f64).max(left_in);
                    let overlap_right = ((in_x + 1) as f64).min(right_in);
                    let weight = (overlap_right - overlap_left).max(0.0);
                    (weight > 0.0).then_some(HorizContribution { in_x, weight })
                })
                .collect();

            ColMapping { contributions }
        })
        .collect()
}

/// Menghitung dimensi output agar sisi terpanjang tidak melebihi `max_target_dim` tanpa upscale.
pub(crate) fn compute_resampled_dimensions(
    src_width: u32,
    src_height: u32,
    max_target_dim: u32,
) -> (u32, u32) {
    let longest = src_width.max(src_height);
    if longest > max_target_dim && max_target_dim > 0 {
        let scale = max_target_dim as f64 / longest as f64;
        let dw = ((src_width as f64 * scale).round() as u32).max(1);
        let dh = ((src_height as f64 * scale).round() as u32).max(1);
        (dw, dh)
    } else {
        (src_width, src_height)
    }
}

/// Melakukan box-filter resampling secara paralel per baris output menggunakan Rayon (`par_chunks_mut`)
/// ketika seluruh buffer sumber `u8` sudah berada di memori.
pub fn resample_buffer_parallel(
    src: &[u8],
    src_width: u32,
    src_height: u32,
    max_target_dim: u32,
    channel_type: ChannelCount,
) -> Result<ResampledImage, OrthoImportError> {
    if src_width == 0 || src_height == 0 {
        return Err(OrthoImportError::FileKorup(
            "Dimensi citra tidak boleh nol".to_string(),
        ));
    }

    let channels = channel_type.channels();
    let expected_len = src_width as usize * src_height as usize * channels;
    if src.len() < expected_len {
        return Err(OrthoImportError::FileKorup(format!(
            "Buffer piksel sumber tidak lengkap ({} < {})",
            src.len(),
            expected_len
        )));
    }

    let (dst_width, dst_height) =
        compute_resampled_dimensions(src_width, src_height, max_target_dim);
    let scale_y = src_height as f64 / dst_height as f64;
    let horiz_mappings = precompute_horiz_mappings(src_width, dst_width);
    let src_stride = src_width as usize * channels;
    let dst_stride = dst_width as usize * channels;

    let mut out_buf = vec![0u8; dst_stride * dst_height as usize];

    out_buf
        .par_chunks_mut(dst_stride)
        .enumerate()
        .for_each(|(y_out, out_row)| {
            let out_top = y_out as f64 * scale_y;
            let out_bottom = (y_out + 1) as f64 * scale_y;
            let y_start = out_top.floor() as usize;
            let y_end = (out_bottom.ceil() as usize).min(src_height as usize);

            for (x_out, mapping) in horiz_mappings.iter().enumerate() {
                let mut sums = [0.0f64; 4];
                let mut total_w = 0.0f64;

                for in_y in y_start..y_end {
                    let wy = ((in_y + 1) as f64).min(out_bottom) - (in_y as f64).max(out_top);
                    if wy <= 0.0 {
                        continue;
                    }
                    let row_offset = in_y * src_stride;
                    for contrib in &mapping.contributions {
                        let w = contrib.weight * wy;
                        total_w += w;
                        let src_px = row_offset + contrib.in_x * channels;
                        for c in 0..channels {
                            sums[c] += src[src_px + c] as f64 * w;
                        }
                    }
                }

                let dst_px = x_out * channels;
                if total_w > 0.0 {
                    if channels == 4 {
                        let alpha_weight = sums[3] / 255.0;
                        if alpha_weight > 0.001 {
                            for c in 0..3 {
                                out_row[dst_px + c] =
                                    (sums[c] / alpha_weight).round().clamp(0.0, 255.0) as u8;
                            }
                            out_row[dst_px + 3] =
                                (sums[3] / total_w).round().clamp(0.0, 255.0) as u8;
                        } else {
                            out_row[dst_px..dst_px + 4].fill(0);
                        }
                    } else {
                        for c in 0..channels {
                            out_row[dst_px + c] =
                                (sums[c] / total_w).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            }
        });

    Ok(ResampledImage {
        width: dst_width,
        height: dst_height,
        data: out_buf,
    })
}

impl StreamingResampler {
    /// Membuat resampler baru.
    ///
    /// Jika `src_width <= max_target_dim && src_height <= max_target_dim`,
    /// resampler TIDAK melakukan upscale dan menetapkan dimensi tujuan sama persis dengan sumber.
    pub fn new(
        src_width: u32,
        src_height: u32,
        max_target_dim: u32,
        channel_type: ChannelCount,
    ) -> Result<Self, OrthoImportError> {
        if src_width == 0 || src_height == 0 {
            return Err(OrthoImportError::FileKorup(
                "Dimensi citra tidak boleh nol".to_string(),
            ));
        }

        let (dst_width, dst_height) =
            compute_resampled_dimensions(src_width, src_height, max_target_dim);
        let scale_y = src_height as f64 / dst_height as f64;
        let horiz_mappings = precompute_horiz_mappings(src_width, dst_width);

        let total_output_bytes = dst_width as usize * dst_height as usize * channel_type.channels();
        let final_output = vec![0u8; total_output_bytes];

        Ok(Self {
            src_width,
            src_height,
            dst_width,
            dst_height,
            channel_type,
            scale_y,
            horiz_mappings,
            active_rows: VecDeque::new(),
            final_output,
            next_expected_y_in: 0,
        })
    }

    /// Returns the target resampled image width in pixels.
    #[cfg(test)]
    pub fn dst_width(&self) -> u32 {
        self.dst_width
    }

    /// Returns the target resampled image height in pixels.
    #[cfg(test)]
    pub fn dst_height(&self) -> u32 {
        self.dst_height
    }

    /// Returns the number of channels per pixel.
    pub fn channels(&self) -> usize {
        self.channel_type.channels()
    }

    /// Memasukkan satu baris sampel `u8` (panjang data harus `src_width * channels`).
    pub fn push_row_u8(
        &mut self,
        y_in: u32,
        row_data: &[u8],
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(), OrthoImportError> {
        if let Some(token) = cancel_token {
            if token.is_cancelled() {
                return Err(OrthoImportError::Dibatalkan);
            }
        }

        let channels = self.channel_type.channels();
        let expected_len = self.src_width as usize * channels;
        if row_data.len() < expected_len {
            return Err(OrthoImportError::FileKorup(format!(
                "Baris {} memiliki panjang data tidak lengkap ({} < {})",
                y_in,
                row_data.len(),
                expected_len
            )));
        }

        self.process_row_generic(y_in, row_data, |val| *val as f64)
    }

    /// Memasukkan satu baris sampel `u16` (panjang data harus `src_width * channels`).
    /// Menerima parameter `(lo, hi)` hasil analisis persentil deterministik p0,5 - p99,5.
    /// Melewati stretch jika data sudah full-range (lo <= 50 && hi >= 65400).
    pub fn push_row_u16(
        &mut self,
        y_in: u32,
        row_data: &[u16],
        lo: f64,
        hi: f64,
        cancel_token: Option<&CancellationToken>,
    ) -> Result<(), OrthoImportError> {
        if let Some(token) = cancel_token {
            if token.is_cancelled() {
                return Err(OrthoImportError::Dibatalkan);
            }
        }

        let channels = self.channel_type.channels();
        let expected_len = self.src_width as usize * channels;
        if row_data.len() < expected_len {
            return Err(OrthoImportError::FileKorup(format!(
                "Baris {} memiliki panjang data u16 tidak lengkap ({} < {})",
                y_in,
                row_data.len(),
                expected_len
            )));
        }

        let is_full_range = lo <= 50.0 && hi >= 65400.0;
        let diff = (hi - lo).max(1.0);

        self.process_row_generic(y_in, row_data, move |val| {
            if is_full_range {
                // Lewati peregangan jika data sudah full-range
                (*val as f64) * 255.0 / 65535.0
            } else {
                let v = *val as f64;
                let clamped = v.clamp(lo, hi);
                ((clamped - lo) * 255.0) / diff
            }
        })
    }

    /// Generically processes an input row of type `T` using the conversion function `to_f64`.
    fn process_row_generic<T, F>(
        &mut self,
        y_in: u32,
        row_data: &[T],
        to_f64: F,
    ) -> Result<(), OrthoImportError>
    where
        F: Fn(&T) -> f64,
    {
        let channels = self.channel_type.channels();
        let dst_w = self.dst_width as usize;

        let row_top = y_in as f64;
        let row_bottom = (y_in + 1) as f64;

        // Rentang baris output y_out yang bersinggungan dengan row Y input ini
        let y_out_start = (row_top / self.scale_y).floor() as u32;
        let y_out_end = ((row_bottom / self.scale_y).ceil() as u32).min(self.dst_height);

        // Pastikan accumulator aktif untuk rentang [y_out_start..y_out_end] sudah ada
        for y_out in y_out_start..y_out_end {
            if !self.active_rows.iter().any(|r| r.y_out == y_out) {
                self.active_rows
                    .push_back(ActiveRowAccumulator::new(y_out, dst_w, channels));
            }
        }

        // Akumulasikan kontribusi untuk setiap baris output aktif
        for y_out in y_out_start..y_out_end {
            let out_top = y_out as f64 * self.scale_y;
            let out_bottom = (y_out + 1) as f64 * self.scale_y;

            let overlap_top = row_top.max(out_top);
            let overlap_bottom = row_bottom.min(out_bottom);
            let weight_y = (overlap_bottom - overlap_top).max(0.0);

            if weight_y <= 0.0 {
                continue;
            }

            // Temukan accumulator untuk y_out
            if let Some(acc) = self.active_rows.iter_mut().find(|r| r.y_out == y_out) {
                for (x_out, mapping) in self.horiz_mappings.iter().enumerate() {
                    let mut col_weight_sum = 0.0;
                    for contrib in &mapping.contributions {
                        let w = contrib.weight * weight_y;
                        col_weight_sum += w;
                        let src_idx = contrib.in_x * channels;
                        let dst_idx = x_out * channels;

                        for c in 0..channels {
                            let sample_val = to_f64(&row_data[src_idx + c]);
                            acc.channel_sums[dst_idx + c] += sample_val * w;
                        }
                    }
                    acc.weight_sums[x_out] += col_weight_sum;
                }
            }
        }

        self.next_expected_y_in = y_in + 1;

        // Finalisasi dan keluarkan baris yang sudah lengkap (sudah melewati row_bottom >= out_bottom)
        while let Some(front) = self.active_rows.front() {
            let out_bottom = (front.y_out + 1) as f64 * self.scale_y;
            // Baris output selesai jika input row berikutnya sudah berada di luar batas bawah out_bottom
            // atau jika ini adalah baris input terakhir
            let is_completed =
                row_bottom >= out_bottom || self.next_expected_y_in >= self.src_height;

            if is_completed {
                let acc = self.active_rows.pop_front().unwrap();
                self.write_finished_row(&acc);
            } else {
                break;
            }
        }

        Ok(())
    }

    /// Writes an accumulator's normalized pixel values into the finished destination buffer.
    fn write_finished_row(&mut self, acc: &ActiveRowAccumulator) {
        let channels = self.channel_type.channels();
        let dst_w = self.dst_width as usize;
        let row_offset = acc.y_out as usize * dst_w * channels;

        for x_out in 0..dst_w {
            let weight = acc.weight_sums[x_out];
            let dst_px_idx = row_offset + x_out * channels;
            let src_px_idx = x_out * channels;

            if weight > 0.0 {
                if channels == 4 {
                    let alpha_sum = acc.channel_sums[src_px_idx + 3];
                    let alpha_weight = alpha_sum / 255.0;

                    if alpha_weight > 0.001 {
                        for c in 0..3 {
                            let avg = acc.channel_sums[src_px_idx + c] / alpha_weight;
                            self.final_output[dst_px_idx + c] = avg.round().clamp(0.0, 255.0) as u8;
                        }
                        let avg_a = alpha_sum / weight;
                        self.final_output[dst_px_idx + 3] = avg_a.round().clamp(0.0, 255.0) as u8;
                    } else {
                        self.final_output[dst_px_idx] = 0;
                        self.final_output[dst_px_idx + 1] = 0;
                        self.final_output[dst_px_idx + 2] = 0;
                        self.final_output[dst_px_idx + 3] = 0;
                    }
                } else {
                    for c in 0..channels {
                        let avg = acc.channel_sums[src_px_idx + c] / weight;
                        self.final_output[dst_px_idx + c] = avg.round().clamp(0.0, 255.0) as u8;
                    }
                }
            } else {
                // Fallback jika tidak ada bobot (edge case pembulatan numerik)
                for c in 0..channels {
                    self.final_output[dst_px_idx + c] = 0;
                }
            }
        }
    }

    /// Menyelesaikan proses resampling dan mengembalikan buffer citra hasil.
    pub fn finish(mut self) -> Result<ResampledImage, OrthoImportError> {
        // Keluarkan baris akumulator yang tersisa (jika ada sisa di akhir)
        while let Some(acc) = self.active_rows.pop_front() {
            self.write_finished_row(&acc);
        }

        Ok(ResampledImage {
            width: self.dst_width,
            height: self.dst_height,
            data: self.final_output,
        })
    }
}
