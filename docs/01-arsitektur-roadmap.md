# Hibiki Link · Arsitektur dan roadmap

## Hibiki Link

Hibiki Link meneruskan notifikasi Android ke Windows. Pengguna bisa menampilkan layar HP dan mengendalikannya dari desktop. Kedua perangkat terhubung langsung tanpa akun atau server cloud. Untuk notifikasi di jaringan berbeda, pengguna dapat menjalankan [relay](../relay/README.md) sendiri. Relay hanya meneruskan byte terenkripsi.

> **Koneksi USB** · USB debugging wajib untuk mode kabel. Gunakan ADB reverse melalui USB fisik. Dengan Wi-Fi dan data seluler dimatikan, pengguna tetap bisa melakukan pairing, menerima notifikasi, membuka mirror, dan mengendalikan HP setelah memberikan izin. Mode Wi-Fi tidak memerlukan ADB.

### Keputusan arsitektur

| Area | Keputusan | Dampak implementasi |
|---|---|---|
| Jalur kabel | ADB reverse melalui USB fisik | Video dan kontrol memakai dua koneksi TCP terpisah. |
| Kualitas | Preset dan pengaturan manual per jalur | Android melaporkan konfigurasi yang diterima dan hasil aktual. |
| Memori | Rust berjalan di tray tanpa jendela | Buat WebView hanya saat dibutuhkan. Bebaskan decoder saat selesai. |
| Notifikasi | Identitas record terpisah dari ID event | Pembaruan isi tetap masuk. Sinkronisasi ulang tidak memicu rentetan toast. |
| Kendali | Izin kendali terpisah dari izin capture | Sesi selalu dimulai dalam mode lihat saja. |

### Pembagian tanggung jawab dokumen

| Dokumen | Keputusan yang dipelihara di dalamnya |
|---|---|
| 01 · Arsitektur dan roadmap | Lingkup, pilihan teknologi, risiko dan urutan pengujian. |
| 02 · Desktop Windows | Rust, Tauri, ADB, tray, renderer, batas memori dan uji Windows. |
| 03 · Aplikasi Android | Flutter, service Kotlin, izin, baterai, capture dan uji perangkat. |
| 04 · Protokol bersama | Autentikasi, pesan, satuan, perilaku saat putus dan aturan video. |

### Lingkup rilis pertama

Distribusi terbatas melalui APK dan installer Windows. Desktop menerima beberapa HP aktif sekaligus dengan satu sesi dan satu jendela mirror per HP yang sedang berbagi. macOS menyusul setelah pengujian WKWebView. Mirror Wi-Fi dapat menyertakan audio media dan game dengan persetujuan per sesi di Android 10+. Akses internet jarak jauh, transfer file, clipboard, balas cepat dan kendali tanpa kehadiran pengguna berada di luar rilis ini.

**Revisi v1.2** · Nama produk ditetapkan sebagai Hibiki Link. Nama layanan mDNS diselaraskan di dokumen 04. Protokol tetap versi 1. Rancangan ini menunggu pengujian fase 0.

## Dua jalur untuk satu identitas

Android selalu memulai koneksi. Windows menyediakan endpoint dan memverifikasi identitas aplikasi Android. Identitas yang sudah dipasangkan berlaku saat berpindah jalur.

### Jalur data

| Fungsi | Wi-Fi lokal | Kabel USB |
|---|---|---|
| Menemukan desktop | Windows mengiklankan mDNS. Android mencari lewat NSD, QR atau alamat manual. | Windows memilih perangkat USB, memasang ADB reverse. Android membuka loopback. |
| Kendali dan notifikasi | WebSocket melalui TLS (WSS) ke alamat LAN desktop. | WSS ke port kontrol yang diteruskan lewat ADB. |
| Video | WebRTC dengan ICE lokal dan DTLS-SRTP. Signaling lewat WSS. | H.264 Annex B melalui koneksi TCP dengan TLS tersendiri. |
| Encoder Android | WebRTC mengelola encoder. Prioritaskan hardware jika tersedia. | Kotlin mengelola MediaCodec dan Surface secara langsung. |
| Tampilan Windows | WebRTC di WebView2. | Rust meneruskan data biner ke WebCodecs di WebView2. |

### Kebijakan pemilihan jalur

1. **Otomatis** mengutamakan USB setelah perangkat terotorisasi, terautentikasi dan sesi baru siap. Pertahankan Wi-Fi selama pemeriksaan USB berlangsung.
2. **USB saja** tidak membuka jalur LAN untuk sesi tersebut. Ketika kabel dicabut atau debugging nonaktif, tampilkan status putus. Tunggu pengguna memasang kabel kembali.
3. **Wi-Fi saja** berjalan tanpa ADB. Jangan memulai pemantau USB atau mengalihkan video melalui kabel.
4. **Saat pindah jalur** pulihkan notifikasi dan hentikan input lama. Untuk v1, hentikan mirror dengan pemberitahuan dan tawarkan tombol mulai kembali. Izin capture baru diminta di HP.

### Isolasi dan privasi

Pisahkan antrean notifikasi, input dan video. Ketika decoder tertinggal, buang data video yang sudah tidak relevan dan tunggu keyframe. Pertahankan pemrosesan notifikasi. Simpan riwayat isi pesan hanya jika pengguna mengaktifkannya. Hindari isi pesan, token, ketikan dan frame pada log.

> **Batas kepercayaan** · Persetujuan ADB mengizinkan komputer menjalankan operasi di luar aplikasi. Aktifkan hanya pada PC tepercaya. Mencabut pairing aplikasi dan mencabut otorisasi USB debugging di Android merupakan dua tindakan terpisah.

## Roadmap dan kriteria kelulusan

Mulai dengan eksperimen kecil di Windows dan HP fisik. Jika pengujian gagal, catat perangkat, versi OS, konfigurasi, hasil aktual dan keputusan yang harus ditinjau kembali.

| Fase | Hasil yang diharapkan | Bukti sebelum lanjut |
|---|---|---|
| 0A · Tray | Rust dan Tauri hidup tanpa jendela. | Ukur baseline RAM dan CPU, termasuk setelah 20 siklus buka-tutup UI. |
| 0B · Notifikasi | Listener Kotlin bekerja tanpa UI Flutter. | Uji layar mati, Doze, izin dicabut dan pemulihan listener pada HyperOS serta satu merek lain. |
| 0C · Koneksi | Pairing aplikasi dan WSS berfungsi di dua jalur. | Uji USB tanpa jaringan, Wi-Fi tanpa debugging, ADB ditolak dan dua HP terpasang. |
| 0D · Video | Satu contoh stream per jalur. | Buktikan decode H.264, rotasi, ubah bitrate dan resolusi saat streaming. |
| 1 · MVP | Tray, filter, toast, reconnect dan pemulihan state. | Gunakan tujuh hari, termasuk sleep, reboot dan putus jaringan. Catat waktu pulih dan duplikasi. |
| 2 · Mirror | Kualitas per jalur dan statistik aktual. | Uji dua jam per jalur. Ulangi perubahan kualitas dan kunci layar. |
| 3 · Kendali | Tap, swipe, scroll, tombol global dan teks yang didukung. | Verifikasi rotasi, bingkai hitam, penolakan izin dan penghentian sesi. |
| 4 · Optimasi | Profil memori, CPU, baterai dan latensi. | Bandingkan dengan target dokumen 02 dan 03. Selidiki kenaikan memori berulang. |
| 5 · Distribusi | APK, installer Windows, panduan izin dan pembaruan. | Uji instalasi bersih, tanda tangan paket, rollback, pencabutan akses dan sumber ADB. |

### Struktur repositori yang diusulkan untuk hibiki-link

| Lokasi | Isi dan aturan perubahan |
|---|---|
| `desktop/` | UI TypeScript dan `src-tauri/` untuk Rust. Uji terhadap kontrak yang sama dengan Android. |
| `android/` | Flutter di `lib/` dan service Kotlin di modul aplikasi Android. |
| `protocol/` | Skema pesan dan contoh uji lintas bahasa. Ubah sebelum mengubah kedua aplikasi. |
| `docs/` | Empat dokumen ini. Catat perubahan perilaku, kompatibilitas dan hasil pengujian per versi. |

**Urutan keputusan** · Selesaikan eksperimen USB dan decoder sebelum membangun UI mirror lengkap. Jika WebCodecs gagal, evaluasi Media Foundation di Windows. Pertahankan kontrak video USB dan syarat operasi tanpa jaringan.
