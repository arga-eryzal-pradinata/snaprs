# SnapRS

Aplikasi tangkap layar ringan untuk Windows, ditulis 100% dengan **Rust**.
Aplikasi tinggal di system tray, siap dipanggil kapan saja lewat hotkey.

## Fitur

- **Tangkap layar penuh satu monitor** lewat hotkey global `Ctrl+Shift+S`.
- **Anotasi langsung** pada gambar: kotak, panah, teks, dan pixelate.
- **Salin ke clipboard** (`Enter` atau tombol Copy di toolbar) atau **simpan PNG**.
- **Pin layar** (`Ctrl+P`): jendela melayang tanpa bingkai, selalu di atas,
  bisa digeser dengan menyeret gambarnya; `Esc` untuk menutup.
- **System tray**: klik kiri = tangkap layar, klik kanan = menu
  Capture / Pin / Quit.
- **Hemat CPU**: jendela utama hanya 1x1 piksel dan transparan; aplikasi hanya
  bangun saat hotkey atau klik tray.

## Cara pakai

| Aksi | Cara |
| --- | --- |
| Tangkap layar | `Ctrl+Shift+S` atau klik kiri ikon tray |
| Pilih area | Seret kiri mouse di layar |
| Batalkan | `Esc` |
| Salin hasil | `Enter` atau tombol Copy di toolbar |
| Pin gambar | `Ctrl+P` atau menu tray → Pin |
| Keluar | Menu tray → Quit |

Ikon tray ada di area ikon tersembunyi (tombol `^` di dekat jam) bila
tidak tampil langsung di taskbar. Buka Windows Settings → Personalization →
Taskbar → Other system tray icons untuk menampilkannya permanen.

## Unduh dan instal

1. Buka halaman **Releases** di GitHub.
2. Unduh `SnapRS.exe` dari rilis terbaru.
3. Jalankan `SnapRS.exe`. Tidak perlu installer.
   (Windows SmartScreen bisa menampilkan peringatan karena exe belum
   ditandatangani; pilih *More info* → *Run anyway*.)

## Build dari sumber

Prasyarat: Windows dan toolchain Rust stabil (rustup).

```sh
cargo build --release
# hasil: target/release/snaprs.exe
```

Tes dan cek kualitas:

```sh
cargo check --release --all-targets
cargo test
```

## Versi

Versi mengikuti [Semantic Versioning](https://semver.org/lang/id/):
`MAJOR.MINOR.PATCH`.

- Versi sumber tunggal ada di `Cargo.toml` (`version = "0.1.0"`).
- Aplikasi membaca versi itu saat kompilasi dan menampilkannya di tooltip
  tray serta menu tray (`SnapRS v0.1.0`).
- Setiap rilis: ubah `version`, perbarui `CHANGELOG.md`, commit, lalu
  buat tag `vX.Y.Z` dan push tag. Workflow GitHub Actions akan otomatis
  membangun `SnapRS.exe` dan menempelkannya ke rilis GitHub.

## Teknologi

- Bahasa: Rust (edition 2021)
- GUI: `eframe`/`egui` 0.38
- Tangkap layar: `xcap` 0.10
- Gambar: `image` 0.25, clipboard: `arboard` 3.7
- Hotkey global: `global-hotkey` 0.11
- Tray: `tray-icon` 0.28, dialog simpan: `rfd` 0.18

## Lisensi

MIT — lihat [LICENSE](LICENSE).
