//! Helper iterasi grid 2D berurutan *row-major*.

use std::ops::Range;

/// Produk Kartesius dua rentang: menghasilkan `(row, col)` baris demi baris.
///
/// Menggantikan pola `(rows).flat_map(|r| (cols).map(move |c| (r, c)))`
/// yang sebelumnya ditulis ulang di `georef`, `zonation`, dan `panel_view`.
///
/// # Arguments
/// * `rows` - Rentang indeks baris (sumbu `y`).
/// * `cols` - Rentang indeks kolom (sumbu `x`).
///
/// # Returns
/// Iterator pasangan `(row, col)` sepanjang `rows.len() * cols.len()`.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::cartesian;
///
/// let cells: Vec<(usize, usize)> = cartesian(0..2, 0..3).collect();
/// assert_eq!(cells, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]);
/// assert_eq!(cartesian(0u32..0, 0..5).count(), 0);
/// ```
pub fn cartesian<T: Copy>(rows: Range<T>, cols: Range<T>) -> impl Iterator<Item = (T, T)>
where
    Range<T>: Iterator<Item = T> + Clone,
{
    rows.flat_map(move |r| cols.clone().map(move |c| (r, c)))
}
