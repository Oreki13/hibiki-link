# Hibiki Link

Revisi 1.2 · 19 Desember 2026 · Rancangan sebelum uji perangkat · Protokol v1

Hibiki Link menghubungkan Android dan Windows melalui USB atau Wi-Fi lokal untuk meneruskan notifikasi, menampilkan layar HP dan menerima input dari desktop.

## Penamaan produk

Gunakan **Hibiki Link** di jendela aplikasi, tray, installer, halaman pairing dan daftar aplikasi Android. Pertahankan nama perangkat sebagai informasi terpisah agar pengguna dapat membedakan dua PC.

| Komponen | Nama | Status |
|---|---|---|
| Produk | Hibiki Link | Disepakati |
| Monorepo | `hibiki-link` | Usulan |
| Rust core | `hibiki-core` | Usulan |
| Executable Windows | `hibiki.exe` | Usulan |
| Application ID Android | `dev.gunzho.hibiki` | Usulan, verifikasi namespace sebelum rilis |
| Kontrak lintas platform | `hibiki-protocol` | Usulan |

## Riwayat revisi

- **v1.2** menetapkan nama Hibiki Link dan memperbarui nama layanan mDNS di [protokol bersama](04-protokol-bersama.md). Jika ada prototipe v1.1, perbarui pencarian Android dan iklan Windows bersama-sama. Versi protokol tetap 1.
- **v1.1** memisahkan spesifikasi per platform dan menetapkan USB debugging wajib untuk koneksi kabel.
- **v1.0** memuat rancangan awal arsitektur dan roadmap.

## Urutan baca

1. [Arsitektur dan roadmap](01-arsitektur-roadmap.md) memuat lingkup, perubahan dari v1.0 dan urutan pengujian.
2. [Desktop Windows](02-desktop-windows.md) memuat lifecycle tray, pengelolaan ADB dan target performa.
3. [Mobile Android](03-mobile-android.md) memuat izin, service Kotlin, penerusan notifikasi dan capture.
4. [Protokol bersama](04-protokol-bersama.md) memuat sesi dan format pesan yang harus disepakati kedua aplikasi.

## Keputusan utama

USB debugging wajib pada jalur kabel. Wi-Fi dapat bekerja tanpa USB debugging. Di mode otomatis, notifikasi boleh berpindah setelah autentikasi jalur baru. Untuk rilis awal, perpindahan jalur menghentikan mirror dan kendali. Pengguna dapat memulai sesi baru.

## Pemeliharaan

Gunakan empat file Markdown sebagai sumber untuk repo. PDF adalah salinan baca pada tanggal revisi. Ubah kontrak bersama lebih dahulu jika satu fitur mengubah pesan lintas aplikasi. Sertakan contoh valid dan tidak valid ketika skema diimplementasikan. Nomor dokumen dan versi protokol dikelola terpisah.

## Bukti uji

Catat ID uji, build, perangkat, versi OS, mode, langkah, nilai aktual, hasil dan temuan. Target RAM, CPU dan latensi belum diukur. Jangan masukkan isi notifikasi pribadi dalam bukti pengujian.
