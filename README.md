# Hibiki Link

Hibiki Link menghubungkan HP Android dengan PC Windows lewat Wi-Fi lokal atau kabel USB. Dari PC, kamu bisa membaca notifikasi dari aplikasi pilihan, melihat layar HP, dan mengendalikan HP dengan mouse serta keyboard.

**Status** — Dalam pengembangan. Panduan ini menggunakan build lokal untuk mencoba kedua aplikasi.

## Fitur

- **Notifikasi** — Pilih aplikasi di HP yang boleh meneruskan notifikasi. Isi pesan disembunyikan secara default.
- **Berbagi layar** — Buka jendela terpisah untuk setiap HP dan atur kualitas video. Pada Android 11+, ADB yang sudah diotorisasi dapat meneruskan layar dan audio langsung melalui USB atau Wireless Debugging. Jika ADB tidak tersedia, Hibiki Link meminta izin berbagi layar Android. Audio pada jalur ini tersedia mulai Android 10 untuk aplikasi yang mengizinkannya.
- **Kendali jarak jauh** — Gunakan mouse untuk mengetuk, menggeser, dan menggulir setelah memberi izin di HP. Input teks dari keyboard PC tersedia pada Android 13+.
- **Koneksi lokal** — Pasangkan perangkat dengan kode QR. Untuk koneksi USB, gunakan kabel data dan aktifkan USB debugging.
- **Beda jaringan** — Terima notifikasi saat HP memakai data seluler atau Wi-Fi lain, lewat relay yang kamu jalankan sendiri. Tanpa akun, dan relay tidak bisa membaca isinya. Mirror belum tersedia di jalur ini.

## Struktur monorepo

| Direktori | Isi |
| --- | --- |
| [desktop/](desktop/README.md) | Aplikasi Windows dengan Tauri 2, Rust, dan TypeScript |
| [mobile/](mobile/README.md) | Aplikasi Android dengan Flutter, Dart, dan Kotlin |
| [relay/](relay/README.md) | Server relay opsional dengan Rust |
| [docs/](docs/README.md) | Arsitektur, rancangan antarmuka, dan protokol bersama |

## Menjalankan dari kode sumber

Buka dua terminal PowerShell dari root repositori. Biarkan kedua aplikasi berjalan saat memasangkan perangkat.

### 1. Windows

Siapkan Windows x64, Node.js 22.12+ dengan npm, Rust stable MSVC, Visual Studio Build Tools dengan *Desktop development with C++* dan Windows SDK, serta WebView2 Runtime.

```powershell
cd desktop
npm ci
npm run tauri dev
```

Aplikasi mulai di *system tray*. Klik ikon **Hibiki Link** di area notifikasi Windows untuk membuka dashboard.

### 2. Android

Siapkan Flutter stable dengan Dart 3.14+, Android SDK Platform 37, dan NDK 30.0.16248370. Pastikan HP atau emulator muncul di `flutter devices`.

```powershell
cd mobile
flutter pub get
flutter run
```

### 3. Pasangkan perangkat

1. Hubungkan HP dan PC ke jaringan Wi-Fi lokal yang sama. Untuk USB, pasang Android SDK Platform Tools, sambungkan kabel data, lalu setujui permintaan USB debugging di HP.
2. Di dashboard Windows, pilih **Tambah perangkat** dan buat kode QR. Untuk Wi-Fi, pilih alamat IP PC yang satu jaringan dengan HP.
3. Di HP, pilih **Pindai QR** dan pindai kode dalam 120 detik.
4. Bandingkan enam digit di kedua layar. Pilih **Kode cocok** pada kedua perangkat hanya jika angkanya sama.
5. Setelah terhubung, pilih aplikasi yang boleh meneruskan notifikasi dari HP atau pilih **Buka mirror** di PC untuk meminta akses layar.

> Berbagi layar dapat memperlihatkan informasi pribadi. Percayai hanya PC milikmu. Setelah PC mendapat akses debugging dan terhubung ke Hibiki Link, tombol mirror dapat langsung membagikan layar dan audio tanpa dialog di HP. Setiap sesi kendali memerlukan persetujuan di HP. Saat tersedia, scrcpy menangani sentuhan dan tombol lewat ADB. Aksesibilitas diperlukan untuk keyboard dan kendali cadangan.

## Pengembangan dan pengujian

Jalankan pemeriksaan berikut dari direktori masing-masing aplikasi.

| Direktori | Perintah |
| --- | --- |
| `desktop/` | `npm run build` dan `cargo test --locked --manifest-path src-tauri/Cargo.toml` |
| `mobile/` | `flutter analyze` dan `flutter test` |
| `relay/` | `cargo test --locked` |

[GitHub Actions](.github/workflows/ci.yml) menjalankan pemeriksaan yang sama dan build APK debug pada setiap pull request. Uji dengan HP, emulator, atau popup Windows tetap dijalankan manual.

Jika format pesan berubah, perbarui [protokol bersama](docs/04-protokol-bersama.md) dan kedua implementasi dalam perubahan yang sama. Ikuti [panduan uji lintas aplikasi](mobile/README.md#uji-lintas-aplikasi) untuk memeriksa pairing dengan emulator.

Sebelum mengirim perubahan, tinjau `git diff --cached`. Jangan sertakan kunci penandatanganan, data pairing, kode QR aktif, atau isi notifikasi pribadi dalam commit, tangkapan layar, maupun laporan masalah.

## Lisensi

Kode sumber Hibiki Link untuk Windows dan Android, termasuk implementasi protokol, dilisensikan di bawah [Mozilla Public License 2.0 (MPL-2.0)](LICENSE). [Server scrcpy yang disertakan](desktop/src-tauri/vendor/scrcpy/README.md) menggunakan Apache License 2.0.
