# Hibiki Link · Spesifikasi desktop Windows

## Rust di tray, UI sesuai kebutuhan

Tauri 2 menjalankan Hibiki Link saat login jika autostart aktif. Rust mengelola koneksi dan toast meskipun pengguna belum membuka jendela apa pun. TypeScript menangani tampilan saat jendela dibuka.

### Siklus hidup aplikasi

| Kondisi | Komponen yang aktif | Tindakan saat keluar |
|---|---|---|
| Tray | Tokio, sesi, popup notifikasi, toast native senyap, menu tray, mDNS atau pemantau ADB sesuai mode. | Perintah Keluar menghentikan tugas, menutup koneksi dan membersihkan pemetaan port milik aplikasi. |
| Dashboard | WebView2 untuk pairing, status, filter, riwayat opsional dan pengaturan. | Hancurkan jendela. Cegah keluar otomatis saat jendela terakhir ditutup kecuali ada perintah Keluar. |
| Mirror | WebView2 terpisah, renderer, pemetaan input dan statistik. | Kirim `mirror.stop`, tutup peer atau decoder, lepaskan frame dan hancurkan jendela. Tray terus berjalan. |
| Sleep atau terkunci | Hentikan kendali dan mirror. Tutup popup notifikasi dan jangan munculkan popup baru saat Windows terkunci. Toast native tidak pernah memuat isi. | Saat resume, validasi ulang koneksi, jalankan sinkronisasi dan tunggu permintaan mirror baru. |

### Modul Rust di src-tauri

- **session** mengelola satu sesi aktif per HP. Gunakan antrean terbatas, batalkan tugas sesi lama, dan pisahkan antrean video dari kontrol.
- **server dan discovery** membatasi listener LAN pada antarmuka yang dipilih. Gunakan aturan firewall seperlunya. Iklankan layanan hanya saat Wi-Fi diizinkan.
- **pairing** membuat QR sekali pakai, memeriksa identitas kedua pihak dan melindungi kunci melalui DPAPI untuk pengguna Windows saat ini.
- **notify dan tray** memproses filter, menampilkan popup notifikasi, serta mengubah atau menghapus toast senyap dan popup sesuai record Android. Tampilkan nama Hibiki Link di tray dan installer. Sediakan status jalur, dashboard, mirror, jeda dan keluar.
- **renderer** memakai WebRTC untuk Wi-Fi. Untuk USB, teruskan data H.264 melalui IPC biner Tauri ke WebCodecs. Hindari konversi Base64 dan JSON untuk frame.

> **Uji W-01** · Login dengan autostart, terima notifikasi, buka dan tutup dashboard 20 kali. Pastikan tray tetap merespons, sesi HP tetap tersambung, dan jendela yang sudah ditutup melepaskan decoder.

> **Uji W-04** · Pasangkan dua HP tanpa memutus HP pertama. Periksa baterai dan sumber notifikasi masing-masing, lalu buka kedua jendela mirror. Hentikan mirror atau putuskan salah satu HP dan pastikan sesi, notifikasi, serta video HP lain tetap aktif.

Rujukan · [Proses WebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model) · [Siklus jendela Tauri](https://v2.tauri.app/reference/javascript/api/namespacewebviewwindow/) · [IPC biner](https://v2.tauri.app/reference/javascript/api/namespacecore/) · [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)

## USB debugging dan ADB reverse

Mode kabel membutuhkan kabel data, driver Windows yang sesuai, ADB, USB debugging aktif dan persetujuan komputer di Android. Wireless debugging tidak memenuhi syarat mode kabel.

### Langkah implementasi

1. Temukan ADB dari sumber tepercaya dan periksa versinya. Jika tidak ditemukan, tampilkan panduan Platform Tools. Tinjau lisensi binary dan dependensi sebelum membundel ADB.
2. Pantau perubahan lewat layanan ADB `host:track-devices`. Periksa transport USB fisik. Kecualikan emulator dan ADB jaringan. Jika beberapa HP tersedia, minta pengguna memilih perangkat.
3. Buka listener loopback Windows sebelum memasang pemetaan. Gunakan argumen proses terpisah untuk serial perangkat. Contoh berikut memakai port yang ditetapkan di dokumen 04.

~~~bash
adb -s <serial> reverse --list
adb -s <serial> reverse --no-rebind tcp:27183 tcp:27183
adb -s <serial> reverse --no-rebind tcp:27184 tcp:27184
~~~

4. Aktifkan port video hanya saat mirror diperlukan. Tunggu autentikasi aplikasi di kanal kontrol sebelum menampilkan status terhubung. Saat selesai, hapus hanya pemetaan yang dibuat oleh sesi ini dengan `reverse --remove tcp:PORT`.
5. Pasang ulang pemetaan setelah perangkat kembali. Hindari `kill-server` dan `--remove-all` karena ADB dapat dipakai Android Studio atau alat lain.

### Status yang harus terlihat

| Kondisi | Respons desktop |
|---|---|
| Perangkat tidak terlihat | Periksa kabel data, driver dan USB debugging. Jangan klaim penyebab pasti. |
| `unauthorized` | Minta pengguna membuka kunci HP dan memverifikasi prompt RSA untuk PC ini. |
| `offline` | Tunggu perubahan status, beri opsi coba lagi. Hindari polling cepat. |
| Port sudah dipakai | Jangan menimpa pemetaan asing. Tunjukkan port yang konflik dan tawarkan coba lagi. |
| Identitas berbeda | Tolak sesi. Tawarkan pairing baru secara eksplisit. |

> **Uji W-02** · Nonaktifkan semua koneksi jaringan. Pasangkan HP lewat QR, kirim notifikasi uji lokal dan buka mirror. Cabut lalu pasang kabel. Pastikan hanya perangkat terpilih yang tersambung dan input lama tidak dijalankan.

Rujukan · [Panduan ADB](https://developer.android.com/tools/adb) · [Perintah reverse](https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/master/docs/user/adb.1.md) · [Persyaratan SDK](https://developer.android.com/studio/terms)

## Renderer dan anggaran sumber daya

Utamakan [scrcpy lewat ADB](04-protokol-bersama.md#mirror-adb-dengan-scrcpy-51) dengan perangkat yang cocok pada USB atau Wireless Debugging. Jendela Hibiki tetap memakai WebCodecs. Jika ADB tidak tersedia, lanjutkan lewat MediaProjection menggunakan jalur di bawah ini.

Rust menerima data video USB yang sudah terautentikasi. Dashboard tidak perlu menerima frame. Renderer mengirim statistik ke jendela mirror dengan frekuensi terbatas agar pembaruan UI tidak membebani CPU.

### Kriteria renderer

- **USB** · Periksa secure context, keberadaan `VideoDecoder` dan `isConfigSupported()` dengan codec aktual. Uji decode sebuah keyframe. Jika gagal, laporkan alasan dan biarkan notifikasi tetap berjalan.
- **Wi-Fi** · Gunakan `RTCPeerConnection` di WebView2. Tukarkan SDP dan kandidat ICE melalui sesi WSS yang sudah terautentikasi. Gabungkan track video dan audio opsional dalam satu MediaStream. Tampilkan tombol speaker hanya jika audio tersedia. Jika WebView2 memblokir putar otomatis dengan suara, mulai tanpa suara dan tunggu klik pengguna. Tutup peer ketika mirror berhenti.
- **Antrean** · Batasi byte dan usia frame pada antrean Rust dan jumlah frame yang sedang diproses frontend. Saat tertinggal, lewati frame sampai titik pemulihan dan minta keyframe. Panggil `VideoFrame.close()` sesudah render.
- **Input** · Hitung area gambar aktif setelah scaling. Abaikan klik pada margin hitam. Sertakan versi geometri yang diterima dari HP dan blokir input selama perubahan rotasi.

### Target pengujian awal

| Skenario | Target sementara | Cara mengukur |
|---|---|---|
| Tray tanpa koneksi | RAM < 20 MB, CPU < 0,2% | Setelah stabil 5 menit, amati 10 menit. |
| Tray terhubung | RAM < 35 MB, CPU < 0,5% | Uji tiap jalur tanpa mirror. Pantau tren 24 jam. |
| Dashboard | RAM < 150 MB | Buka riwayat dan pengaturan, lalu tutup. |
| Mirror 1080p | RAM < 250 MB pada 30 fps dan < 350 MB pada 60 fps | Uji dua jam per jalur dan ukur sisa memori setelah berhenti. |
| Latensi layar | USB < 80 ms, Wi-Fi < 150 ms | Ukur p95 dari perubahan di HP hingga terlihat di monitor memakai rekaman kedua layar. |
| Notifikasi dan pemulihan | Popup < 500 ms, USB < 3 dtk, Wi-Fi < 10 dtk | Ukur p95 saat jalur siap dan izin tersedia. Laporkan Doze terpisah. |

**Metode** · Gunakan build rilis. Jumlahkan private working set proses aplikasi dan proses WebView2 terkait. Catat kontribusi ADB secara terpisah dan laporkan total dengan ADB. Normalisasi CPU terhadap kapasitas mesin. Catat versi Windows, GPU, WebView2 dan beban lain. Semua angka masih perlu divalidasi.

Rujukan · [Dukungan VideoDecoder](https://developer.mozilla.org/en-US/docs/Web/API/VideoDecoder/isConfigSupported_static) · [Performa WebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/performance)
