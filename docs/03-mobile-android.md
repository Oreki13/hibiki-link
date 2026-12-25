# Hibiki Link · Spesifikasi aplikasi Android

## Izin dan service Kotlin

Flutter menampilkan nama Hibiki Link, halaman pairing, daftar izin dan status koneksi. Kotlin memegang state sesi, menangani panggilan sistem dan mengirim data meskipun Flutter engine sedang tidak berjalan.

### Komponen dan batas akses

| Komponen | Tanggung jawab dan syarat |
|---|---|
| Flutter dan Activity | Pindai QR, minta izin kamera saat diperlukan, tampilkan status tiap izin dari Kotlin. Tampilkan perangkat tepercaya dan opsi untuk mencabut pairing. |
| NotificationListenerService | Tunggu `onListenerConnected()`. Ambil notifikasi yang diizinkan, proses perubahan dan penghapusan di luar thread utama. Hentikan pengiriman bila akses hilang. |
| ConnectionService | Mulai dari tindakan pengguna yang terlihat. Evaluasi foreground service tipe `connectedDevice` untuk interaksi dengan PC. Penuhi izin tipe dan setidaknya satu prasyarat yang sesuai. Sediakan aksi Putuskan. |
| CaptureService | Gunakan foreground service tipe `mediaProjection` dan izin yang disyaratkan. Mulai hanya setelah persetujuan capture. Hentikan saat sesi berakhir. |
| AccessibilityService | Opsional. Aktifkan manual untuk keyboard dan kendali jika input ADB tidak tersedia. Periksa sesi, persetujuan kendali dan geometri sebelum setiap aksi. |

### Pertama kali terhubung

1. Pengguna memilih Wi-Fi, USB saja atau otomatis. Jelaskan izin sesuai fitur, termasuk cakupan kepercayaan ADB. Untuk APK yang dipasang langsung, uji apakah OS membatasi akses ke pengaturan khusus.
2. **USB** · Pengguna mengaktifkan USB debugging dan menyetujui komputer. Setelah Windows siap, Android membuka WSS di loopback. Sediakan tombol Hubungkan USB dan percobaan ulang terbatas saat koneksi aktif.
3. **Wi-Fi** · Cari desktop lewat NSD atau gunakan alamat QR atau IP manual. Untuk akses LAN luas di Android 17 dengan target SDK 37+, tangani izin `ACCESS_LOCAL_NETWORK`. Jika ditolak, tetap tawarkan USB.
4. Verifikasi kode pairing di kedua perangkat. Simpan kunci privat di Android Keystore. Tampilkan status koneksi dan akses notifikasi secara terpisah. Bedakan izin yang diberikan pengguna dari listener yang sedang tersambung.

> **Uji A-01** · Tanpa izin Accessibility dan tanpa capture, pengguna tetap bisa menerima notifikasi. Cabut akses notifikasi, pastikan penerusan segera berhenti dan UI menunjukkan izin yang harus dipulihkan.

Rujukan · [Tipe foreground service](https://developer.android.com/develop/background-work/services/fgs/service-types) · [Akses LAN](https://developer.android.com/privacy-and-security/local-network-permission) · [Android Keystore](https://developer.android.com/privacy-and-security/keystore)

## Notifikasi saat layar mati

Tujuan utama adalah menjaga daftar notifikasi Windows selaras dengan HP tanpa polling berulang. Android dapat menunda jaringan saat Doze. Ukur keterlambatan saat idle dan kemampuan pulih setelah perangkat aktif kembali.

### Alur notifikasi

1. Filter paket di HP sebelum mengirim apa pun. Abaikan notifikasi koneksi milik aplikasi sendiri. Sembunyikan konten sensitif secara default dan hormati konten yang disamarkan Android, termasuk OTP tertentu.
2. Ambil `StatusBarNotification.key` sebagai identitas record. Gunakan ID event baru untuk setiap perubahan isi. Kirim ikon terpisah hanya bila dibutuhkan. Hindari pengiriman bitmap berulang.
3. Saat listener atau koneksi kembali, panggil `getActiveNotifications()` setelah listener siap. Kirim daftar yang telah difilter sesuai prosedur snapshot pada dokumen 04.
4. Perbarui daftar tanpa mengulang toast lama. Notifikasi yang sudah muncul dan hilang selama offline dapat terlewat. Riwayat offline lengkap berada di luar MVP.

### Pemulihan dan baterai

Jangan mengandalkan service `dataSync` sepanjang hari. Pada Android 15 untuk aplikasi yang menargetkan API 35 atau lebih tinggi, durasi background tipe tersebut dibatasi enam jam per 24 jam. Hentikan percobaan ulang jika pengguna memilih Putuskan. Setelah reboot ikuti batasan mulai service dari background dan sediakan tindakan sambung kembali bila perlu.

| ID | Skenario perangkat fisik | Hasil yang diperiksa |
|---|---|---|
| A-02 | Layar mati 30 menit, lalu 8 jam tanpa charger di Wi-Fi. Ulangi saat penghemat baterai aktif. | Ukur keterlambatan, waktu pulih dan konsumsi baterai dibanding baseline. Catat penundaan Doze. |
| A-03 | Tutup UI Flutter, cabut izin listener, aktifkan kembali, pasang ulang APK tanpa menghapus aplikasi, lalu reboot HP. | Tidak ada isi pesan keluar selama izin dicabut. Setelah pasang ulang, UI tidak menampilkan **Perlu izin**. Sinkronisasi kembali setelah akses tersedia. |
| A-04 | Ubah notifikasi yang sama, hapus saat offline, lalu sambungkan ulang. | Record lama hilang. Tidak ada toast duplikat atau isi sensitif di log. |
| A-05 | Uji POCO dengan HyperOS dan perangkat merek lain selama tujuh hari. | Catat versi OS, opsi autostart, kondisi saat service berhenti dan langkah pemulihan minimum. |

**Panduan pengguna** · Tawarkan pengaturan baterai per merek hanya jika ada gejala. Jelaskan dampaknya terhadap konsumsi daya. Pisahkan hasil pengukuran Wi-Fi dari USB yang dapat ikut mengisi baterai.

Rujukan · [Listener](https://developer.android.com/reference/android/service/notification/NotificationListenerService) · [Doze](https://developer.android.com/training/monitoring-device-state/doze-standby) · [Batas durasi](https://developer.android.com/develop/background-work/services/fgs/timeout) · [Konten sensitif](https://developer.android.com/about/versions/15/behavior-changes-all)

## Capture dan perubahan kualitas

Hibiki meminta seluruh layar untuk setiap mode mirror. Di Android 14+, gunakan `MediaProjectionConfig.createConfigForDefaultDisplay()`. Setelah capture pertama berhasil, simpan preferensi **Langsung buka izin Android** per PC. Permintaan berikutnya langsung membuka dialog sistem saat aplikasi aktif. Di latar belakang, tunggu pengguna membuka aplikasi lalu periksa apakah permintaan masih berlaku. Jangan simpan atau gunakan ulang izin proyeksi. Hapus preferensi saat PC dilupakan.

### Mirror langsung lewat ADB

Pada Android 11+, tangani [permintaan ADB](04-protokol-bersama.md#mirror-adb-dengan-scrcpy-51) hanya dari sesi Hibiki yang terhubung. Periksa status layar dan pilihan pintasan per PC. Selama pemeriksaan perangkat ADB, jangan memicu dialog MediaProjection. Setelah aktif, tampilkan status di aplikasi dan notifikasi dengan tindakan berhenti. Pertahankan kebijakan Aksesibilitas dan hentikan saat layar mati. Jangan simpan bukti pencocokan antarpermintaan.

### Memulai dan menghentikan mirror dengan MediaProjection

1. Minta persetujuan sistem melalui Activity. Jika disetujui, mulai foreground service capture, peroleh `MediaProjection`, daftarkan callback `onStop()`, lalu buat satu `VirtualDisplay` untuk sesi itu.
2. Pilih satu jalur encoding. Pada Wi-Fi, integrasikan sumber frame dengan WebRTC dan biarkan WebRTC mengatur encoder. Pada USB, gunakan Surface input MediaCodec dengan output H.264. Pastikan hanya satu komponen yang memiliki proyeksi.
3. Saat pengguna berhenti, izin dicabut, desktop terputus atau `onStop()` dipanggil, blokir input, lepaskan encoder, Surface, display dan proyeksi. Hentikan hanya service capture. Pada Android 15 QPR1+, layar terkunci otomatis menghentikan proyeksi.

### Audio saat mirror Wi-Fi dan USB

Di Android 10+ jika desktop mendukung audio, gunakan preferensi **Sertakan audio HP** per PC untuk alur manual dan pintasan. Nilai awalnya aktif, termasuk untuk PC lama yang belum punya preferensi audio. Jika aktif dan izin belum diberikan, minta `RECORD_AUDIO` sebelum dialog layar. Saat proyeksi berhasil dimulai, simpan pilihan audio untuk PC tersebut. Simpan nonaktif bila izin audio ditolak. Sesi tanpa dukungan audio tidak mengubah pilihan. Hapus kedua preferensi saat PC dilupakan.

Gunakan [AudioPlaybackCapture](https://developer.android.com/media/platform/av-capture) dengan proyeksi yang sama untuk media dan game yang mengizinkan capture dalam profil pengguna yang sama.

Nonaktifkan perekam mikrofon bawaan WebRTC. Masukkan PCM mono 48 kHz langsung dari AudioRecord ke WebRTC. Jika izin ditolak atau sumber tidak tersedia, lanjutkan video saja. Lepaskan audio bersama proyeksi.

Setelah WebRTC tersambung dan track audio dinegosiasikan untuk pengiriman, gunakan [AudioManager](https://developer.android.com/reference/android/media/AudioManager#adjustStreamVolume(int,int,int)) untuk membisukan `STREAM_MUSIC` sekali per sesi. Gunakan `ADJUST_MUTE` agar indeks volume tetap tersimpan di Android. Lewati volume tetap, nol atau yang sudah dibisukan. Saat audio berhenti, batalkan mute hanya jika Hibiki Link yang membisukan dan media masih senyap. Jangan menulis ulang volume atau membisukan lagi saat koneksi pulih.

### Tanggung jawab StreamQualityManager

| Perubahan | Tindakan Android |
|---|---|
| Bitrate USB | Kirim `PARAMETER_KEY_VIDEO_BITRATE` lewat `setParameters()` dalam bit per detik. Pantau byte keluaran aktual. Laporkan jika permintaan ditolak atau hasil tidak terverifikasi. |
| Kualitas Wi-Fi | Atur `maxBitrateBps`, `maxFramerate` dan skala pada RtpSender sesuai implementasi. Periksa nilai balik dan statistik. Set target rata-rata waktu antre pacer WebRTC ke 200 ms lewat field trial `WebRTC-ProbingScreenshareBwe` pada `PeerConnectionFactory.Builder`, karena bawaan mode berbagi layar 2875 ms membuat lonjakan detail menjadi lag beberapa detik. |
| Resolusi atau rotasi | Pertahankan rasio aspek dan alignment encoder. Sesuaikan sumber atau encoder. Bila Surface berubah, gunakan `resize()` dan `setSurface()` pada display yang sama. |
| FPS | Batasi laju frame di sumber atau encoder sesuai dukungan perangkat. Ukur frame per detik yang benar-benar dikirim. |
| Kendali | Batasi kendali v1 pada capture seluruh layar. Jika pengguna membagikan satu aplikasi, izinkan tampilan saja. Jangan mencoba melewati proteksi konten. |

> **Uji A-06** · Ubah 1080p ke 720p dan kembali, putar HP, ubah bitrate, lalu kunci layar. Pastikan notifikasi tetap berjalan, frame lama tidak menerima input dan sesi berikutnya meminta persetujuan baru. Pada target API 34+, jangan gunakan ulang token atau membuat display kedua pada proyeksi yang sama.

Rujukan · [MediaProjection](https://developer.android.com/media/grow/media-projection) · [Aturan Android 14](https://developer.android.com/about/versions/14/behavior-changes-14) · [MediaCodec](https://developer.android.com/reference/android/media/MediaCodec) · [AccessibilityService](https://developer.android.com/reference/android/accessibilityservice/AccessibilityService)
