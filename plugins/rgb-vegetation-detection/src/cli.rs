//! Pembacaan argumen yang dipakai kedua biner.

/// Meminjam nilai setelah flag dari daftar argumen.
pub fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}
