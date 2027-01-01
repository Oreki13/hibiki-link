# Hibiki Link untuk Windows

Proyek awal [fase 0A](../docs/01-arsitektur-roadmap.md) menggunakan Rust, Tauri 2 dan TypeScript. Saat pertama dijalankan, aplikasi hanya membuat ikon tray. WebView2 dibuat saat dashboard dibuka dan dilepas saat jendelanya ditutup.

## Menjalankan aplikasi

Siapkan Windows x64, Rust stable MSVC, Visual Studio Build Tools dengan *Desktop development with C++* dan Windows SDK, WebView2 Runtime, serta Node.js 22.12+ dengan npm.

Dari root proyek di PowerShell, jalankan

```powershell
cd desktop
npm ci
npm run tauri dev
```

- Cari ikon **Hibiki Link** di tray Windows, termasuk di daftar ikon tersembunyi.
- Klik kiri ikon atau pilih **Buka Hibiki Link** melalui klik kanan. Menjalankan executable lagi juga membuka dashboard yang sama.
- Klik kanan untuk melihat HP yang terhubung, jalur USB atau Wi-Fi dan baterai jika tersedia. Pilih baris HP untuk membuka Mirror. Menu membaca ulang status setiap kali dibuka, tanpa membuat WebView2.
- **Jangan Ganggu** menutup popup yang tampil dan membisukan popup berikutnya sampai dinonaktifkan atau aplikasi dimulai ulang. Dashboard dan Action Center tetap menerima notifikasi.
- **Pairing Perangkat Baru** dan **Pengaturan** membuka halaman terkait di dashboard.
- Klik **×** atau buka **Pengaturan aplikasi** lalu pilih **Tutup dashboard** untuk kembali ke tray.
- Klik kanan ikon lalu pilih **Keluar dari Hibiki Link** untuk menghentikan aplikasi.

Untuk membuat executable lokal tanpa installer, jalankan dari folder `desktop`

```powershell
npm run tauri build -- --no-bundle
.\src-tauri\target\release\hibiki.exe
```

## Pemeriksaan

```powershell
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
```

Untuk popup notifikasi, jalankan `cargo test --manifest-path src-tauri/Cargo.toml --features custom-protocol popup_shows -- --ignored` sesudah `npm run build`. Tes ini menampilkan popup di layar, memutar suara notifikasi dan mengklik **Tutup** dengan mouse. Jangan sentuh mouse selama sekitar dua detik.

Untuk bagian tray dari [uji W-01](../docs/02-desktop-windows.md), gunakan build rilis. Periksa bahwa hanya ada satu proses `hibiki.exe` tanpa dashboard saat mulai. Buka dan tutup dashboard 20 kali. Pastikan ikon tray tetap merespons, proses WebView2 milik aplikasi berhenti setelah jendela ditutup, dan **Keluar** menghentikan proses. Catat CPU dan memori sesuai metode di dokumen desktop.

## Dashboard

Dashboard mengikuti [design system](../docs/hibiki_link_design_system.md) dan layar Stitch untuk hub, daftar perangkat, pairing, dan pengaturan. **Daftar Perangkat** menampilkan semua HP aktif dan perangkat tepercaya yang offline. Untuk menambah HP, buat QR baru dan selesaikan pairing satu per satu. HP yang sudah terhubung tetap aktif. Kartu aktif menampilkan baterai dan status pengisian dari aplikasi Android yang mendukungnya. **Putuskan** hanya mengakhiri sesi HP yang dipilih dan mempertahankan pairing.

Pilih sumber HP dan jenis notifikasi untuk menyaring daftar. Klik kartu untuk membuka detail. **Bersihkan** menyembunyikan entri pada filter saat ini tanpa mengubah HP. **Tampilkan kembali** memulihkannya. Ikon roda gigi membuka **Pengaturan Desktop**. Pilihan pratinjau tersimpan di PC.

### Perangkat & pairing

Buka **Tambah perangkat** dari dashboard. Pilih IP adaptor yang terhubung ke jaringan HP. QR berlaku sekali selama 120 detik. Di Android, pilih **Pindai QR → Buka kamera**, lalu cocokkan enam digit dan pilih **Kode cocok** pada kedua perangkat. Jika ditolak atau kedaluwarsa, pilih **Buat ulang QR**. Menutup dashboard membatalkan permintaan yang belum selesai.

Server WSS mendengarkan TCP 8443 hanya pada alamat IPv4 privat yang dipilih. Jika Windows meminta izin firewall, gunakan jaringan privat tepercaya. Aplikasi tidak mengubah aturan firewall. Bila perangkat tepercaya sudah tersimpan, server mencoba alamat terakhir saat dimulai ulang. Jika alamat berubah, buat QR baru.

**Cabut akses** memutus sesi HP dan menghapus kepercayaan lokal. Identitas dan daftar perangkat disimpan dengan DPAPI di direktori data lokal aplikasi. Lihat [kontrak protokol](../docs/04-protokol-bersama.md) dan [uji lintas aplikasi](../mobile/README.md).

### Notifikasi lewat Wi-Fi

Sesudah pairing, aktifkan akses notifikasi dan pilih aplikasi di HP. Rust menyimpan daftar aktif dalam memori dan menampilkan popup Hibiki Link di pojok kanan bawah layar utama, juga saat dashboard ditutup. Popup memuat pengirim, aplikasi dan isi sesuai pilihan **Tampilkan isi pesan di dashboard dan popup**. Popup tidak mengambil fokus, tertutup sendiri sesuai durasi notifikasi Windows (jeda saat kursor di atasnya), dan menyediakan **Buka Mirror** atau **Buka Hibiki Link**. Notifikasi baru menggantikan popup yang sedang tampil. Pembaruan notifikasi chat memunculkan popup lagi, sedangkan pembaruan lain hanya mengubah popup yang sedang tampil. Toast Windows tetap tercatat senyap di Action Center tanpa isi. Daftar disinkronkan kembali setelah koneksi pulih. Pesan yang sudah hilang dari HP saat offline tidak direkam.

Aktifkan **Pengaturan Desktop → Senyapkan popup saat mirror aktif** untuk menyembunyikan popup dan membisukan bunyinya hanya dari HP yang sedang menampilkan video mirror. HP lain tetap bisa menampilkan popup. Notifikasi tetap masuk ke dashboard dan Action Center. Saat mirror berhenti, popup kembali untuk notifikasi baru. Pilihan ini tersimpan di PC dan awalnya nonaktif.

Popup tidak muncul saat aplikasi layar penuh, presentasi, saat Windows terkunci, atau bila notifikasi Hibiki Link dimatikan di **Pengaturan → Sistem → Notifikasi**. Popup ditutup ketika Windows terkunci atau tidur, dan belum tentu mengikuti mode Jangan Ganggu Windows 11. Popup pertama setelah semua jendela Hibiki Link tertutup perlu menyalakan WebView2, sekitar 0,5 detik pada build debug. Pencarian perangkat lewat mDNS belum tersedia.

### Notifikasi saat HP di jaringan lain

1. Jalankan [relay](../relay/README.md) di server yang bisa dijangkau dari internet.
2. Buka **Pengaturan → Koneksi Beda Jaringan**, isi alamatnya, misalnya `wss://relay.contoh.com`, lalu pilih **Simpan**. Tunggu status **Terhubung ke relay**.
3. Sambungkan setiap HP sekali lewat Wi-Fi yang sama atau kabel USB. HP menyimpan alamat dan kode relay dari sesi itu. Tidak perlu memindai QR lagi.

Setelah itu HP memakai relay hanya jika PC tidak terjangkau lewat USB atau Wi-Fi. Kartu HP menampilkan **Internet lewat relay**. Notifikasi berjalan seperti biasa, sedangkan mirror dan pairing tetap memerlukan jaringan lokal atau kabel. PC tidak perlu membuka port di router.

Menyimpan atau mematikan relay menyambungkan ulang semua HP dan menghentikan mirror yang sedang berjalan. Mengganti alamat relay membuat kode baru, jadi ulangi langkah 3. **Matikan** menghapus alamat dan kodenya. Mencabut akses HP juga mencabut izinnya di relay.

### Kabel USB

Pasang Android SDK Platform Tools. Hibiki Link memakai server ADB yang sedang berjalan, misalnya milik Android Studio atau scrcpy. Jika belum ada, Hibiki Link menjalankan `adb.exe` dari PATH, lalu `ANDROID_HOME`, `ANDROID_SDK_ROOT` atau `%LOCALAPPDATA%\Android\Sdk\platform-tools`. Aktifkan USB debugging di HP, sambungkan kabel data, dan setujui PC ini. Status ADB tampil di **Perangkat & pairing**. Desktop memasang ADB reverse untuk port 27183 dan 27184 secara otomatis dan menghapusnya saat **Keluar**.

Di HP, pilih **Hubungkan**. Aplikasi mencoba kabel lebih dulu lalu Wi-Fi. Pairing QR juga berjalan lewat kabel. Notifikasi, mirror, audio, kendali dan keyboard berfungsi sama seperti Wi-Fi. Kartu HP dan jendela mirror menampilkan **Kabel USB**. Jika HP sudah tersambung lewat Wi-Fi saat kabel dipasang, pilih **Putuskan** lalu **Hubungkan** untuk berpindah.

### Mirror langsung dengan ADB

Perbarui Hibiki Link di kedua perangkat. Windows menyertakan [scrcpy-server 5.1](src-tauri/vendor/scrcpy/README.md). Cukup pasang Android SDK Platform Tools di PC. Gunakan Android 11+ dengan layar terbuka dan sesi Hibiki Link yang terhubung.

- **USB** — Aktifkan USB debugging, pasang kabel data, lalu setujui kunci PC pribadi di HP. Otorisasi dapat diminta kembali jika dicabut atau kedaluwarsa.
- **Wi-Fi** — Aktifkan Wireless debugging di Opsi pengembang. Pilih pemasangan dengan kode, lalu jalankan `adb pair IP:PORT_PAIRING` dan masukkan kode di terminal. Jika perangkat belum terlihat sebagai `device` di `adb devices -l`, jalankan `adb connect IP:PORT_KONEKSI` memakai port di halaman utama Wireless debugging. Gunakan jaringan tepercaya. Pemasangan ADB ini terpisah dari QR Hibiki Link.

Pilih **Buka Jendela Mirror**. Hibiki memeriksa perangkat ADB yang sudah online, mengutamakan kabel, dan hanya menjalankan scrcpy pada HP yang cocok dengan sesi. Jendela Hibiki menampilkan H.264 dan memutar audio stereo. Kendali tetap melalui izin Hibiki di HP. Untuk menghentikan, tutup jendela, ketuk **Hentikan mirror** di HP atau matikan layar HP.

Jika ADB tidak tersedia, audio yang diminta gagal dimulai, atau HP menggunakan versi lama Hibiki, aplikasi beralih ke MediaProjection. Mematikan **Langsung buka izin Android** di HP juga memilih jalur ini. Memutus koneksi utama mengakhiri sesi.

### Mirror dengan izin Android

Pilih **Buka mirror** di kartu HP, pilih batas kualitas, lalu **Buka Jendela Mirror**. Buka Hibiki Link di HP, ketuk **Bagikan layar** jika diminta dan setujui dialog Android untuk seluruh layar. Media dikirim langsung tanpa disimpan.

Setelah mirror pertama berhasil, Hibiki Link langsung membuka dialog izin Android untuk PC yang sama. Di Android 10+, audio aktif secara default. HP mengingat pilihan audio per PC untuk Wi-Fi dan USB. Ubah pilihan ini di **Pengaturan → Privasi & Mirror → Sertakan audio HP** pada HP sebelum meminta mirror lagi.

Untuk memantau beberapa HP, ulangi langkah tersebut dari kartu masing-masing. Setiap HP memberi izin capture sendiri dan tampil di jendela terpisah. Membuka mirror lagi untuk sesi yang sama memfokuskan jendela yang sudah ada. Menutup satu jendela hanya menghentikan mirror HP tersebut. Kualitas dan mode kendali dipilih per HP.

Untuk mendengar media dan game, aktifkan **Sertakan audio HP** sebelum berbagi layar pada Android 10+. Saat audio tersambung, Hibiki Link membisukan media HP jika perangkat mendukungnya. Gunakan **Volume PC** untuk mengatur audio mirroring dari 0 hingga 100%. Level dan status mute disimpan di PC dan dipakai lagi saat mirroring berikutnya lewat Wi-Fi atau USB. Klik speaker untuk membisukan atau mengembalikan level suara terakhir. Jika pemutaran otomatis diblokir, klik speaker untuk memulai suara. Tombol volume di bawah mengatur HP saat kendali aktif. Aplikasi yang memblokir capture dan suara panggilan tidak diteruskan.

Kualitas Wi-Fi disimpan per HP. Ubah preset dari dashboard saat streaming. Angka pada jendela mirror merupakan hasil pengukuran dan bisa lebih rendah dari batas yang dipilih, terutama saat layar diam. Latensi adalah waktu pulang pergi jaringan WebRTC. Tekan **Hentikan** atau tutup jendela untuk kembali ke notifikasi saja. Dashboard boleh ditutup saat mirror berjalan.

### Remote control

Pilih **Mirror + Remote Control** di **Mode kendali** sebelum membuka jendela mirror. Mode ini meminta Android 14+ membagikan seluruh layar, karena kendali tidak tersedia untuk berbagi satu aplikasi. Pilihan disimpan per HP. Beralih ke **View-Only** saat streaming langsung mencabut kendali. Sesi tetap dimulai dalam mode pantau. Setelah video tersambung, status jendela mirror menampilkan **Setujui kendali di HP**. Di HP, aktifkan **Kendali Hibiki Link** di pengaturan Aksesibilitas bila diminta, lalu pilih **Izinkan kendali**.

Saat ADB tersedia, scrcpy meneruskan sentuhan selama mouse bergerak, roda mouse dan tombol navigasi atau volume. Jika Android menolak injeksi input, Hibiki memakai Aksesibilitas. Jika layanan itu belum aktif, ikuti petunjuk di HP dan setujui lagi. Ulangi gerakan yang ditolak.

**Xiaomi, Redmi dan POCO**. Jika jendela mirror menampilkan **Android menolak input ADB** saat sentuhan pertama, periksa **Opsi pengembang → USB debugging (Security Settings)**. Izin simulasi input ini terpisah dari USB debugging biasa. Aktifkan hanya untuk PC tepercaya, mulai ulang HP, lalu buka sesi **Mirror + Remote Control** baru dan setujui lagi di HP. Lihat [panduan scrcpy](https://github.com/Genymobile/scrcpy#prerequisites).

Saat kendali aktif, klik untuk mengetuk, tahan untuk tekan lama, seret untuk menggeser, dan gunakan roda mouse untuk menggulir. Bilah bawah menyediakan Back, Home, Recents, serta volume media. Klik di area hitam di luar gambar diabaikan. Input ditahan sebentar saat HP berputar. Jika HP menolak atau mencabut kendali, status menampilkan **Kendali tidak diizinkan HP**. Pilih **View-Only** lalu **Mirror + Remote Control** untuk meminta lagi. Pencabutan dari HP atau mode **View-Only** mengembalikan jendela ke mode pantau tanpa menghentikan video.

Pada Android 13+ dengan Aksesibilitas aktif saat izin diberikan, klik kolom chat di tampilan HP lalu ketik saat jendela mirror memiliki fokus. Ikon keyboard di bilah atas menyalakan atau menjeda penerusan ketikan untuk sesi itu. Latar ikon menyala ketika kolom siap. Gunakan tombol panah, Backspace, Delete, Ctrl+V untuk menempelkan teks (maksimal 4.096 unit UTF-16 sekali tempel), dan Shift+Enter untuk baris baru. Enter mengikuti aksi aplikasi dan dapat langsung mengirim pesan. Input IME Windows diteruskan setelah komposisi selesai. Jika fokus berpindah ke tombol jendela, klik lagi kolom di layar HP. Kolom yang ditandai sebagai sandi dan editor yang tidak menyediakan koneksi input Android tidak didukung.

Jika video tidak tersambung, pastikan kedua perangkat dapat berkomunikasi langsung lewat UDP di LAN. Periksa isolasi klien di router serta izin jaringan privat WebView2 di Windows. Putus koneksi dan kunci layar mengakhiri mirror. Memulai ulang perlu persetujuan baru di HP.
