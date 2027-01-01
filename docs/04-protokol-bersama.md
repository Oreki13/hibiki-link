# Hibiki Link · Protokol bersama

## Identitas, koneksi dan sesi

Kontrak Hibiki Link versi 1 untuk Android dan Windows. Nama pesan, satuan, aturan pemulihan dan format video dipelihara di sini. Skema final, profil sertifikat dan pengujian interoperabilitas perlu diselesaikan pada fase 0 sebelum rilis.

### Endpoint dan autentikasi

| Endpoint | Aturan kedua pihak |
|---|---|
| Wi-Fi | Windows mengiklankan `_hibiki-link._tcp.local.` dengan port kontrol dan versi. Android mencari tipe layanan yang sama. Jangan cantumkan token atau informasi pengguna. QR atau IP manual tetap tersedia. |
| USB | Android menghubungi `127.0.0.1:27183` untuk kontrol dan `127.0.0.1:27184` untuk video. Windows memasang ADB reverse pada perangkat USB terpilih. |
| Relay | Opsional. Kedua pihak menghubungi server relay milik pengguna lewat WSS. Sesi kontrol yang sama berjalan di dalamnya. Lihat [Jalur relay](#jalur-relay). |
| Kontrol | WSS, satu objek JSON UTF-8 per pesan. Batas awal 256 KiB per pesan. Tolak format tidak valid, versi mayor berbeda dan payload berlebih. |
| Video | Wi-Fi menggunakan WebRTC. USB menggunakan TCP dengan TLS dan identitas peer yang sama dengan kanal kontrol. |

**Revisi v1.2** · Sesuaikan nama layanan mDNS di kedua aplikasi secara bersamaan agar prototipe lama tetap dapat menemukan pasangannya setelah diperbarui. Port USB dan format pesan tetap sama.

### Pairing pertama dan koneksi berikutnya

1. Windows membuat QR berisi versi, identitas desktop, fingerprint kunci publik server, pilihan alamat dan token acak sekali pakai yang kedaluwarsa setelah 120 detik. QR juga bisa dipindai saat jaringan mati.
2. Android memverifikasi kunci server sesuai QR sebelum mengirim token dan identitas klien. Gunakan pustaka TLS yang memverifikasi peer. Jangan menonaktifkan validasi sertifikat untuk loopback atau LAN.
3. Pada endpoint pairing terbatas, verifikasi kepemilikan kunci klien melalui TLS klien. Kedua layar menampilkan kode konfirmasi untuk transaksi yang sama. Simpan kepercayaan hanya setelah kedua pihak menyetujui. Batalkan token saat dipakai, ditolak atau kedaluwarsa.
4. Gunakan TLS dua arah dengan identitas tersimpan untuk sesi normal. Cocokkan `device_id` dengan peer terautentikasi. Perubahan kunci memerlukan pairing ulang. Pencabutan lokal segera memutus kanal dan menghapus kepercayaan perangkat tersebut.

> **Batas sesi** · Android mengirim `hello` berisi versi yang didukung dan ID perangkat. Windows mengembalikan `session.ready` dengan versi pilihan, ID sesi baru dan jalur yang diverifikasi. Aktivasi sesi baru membatalkan input dan video lama. Jangan kirim konten pengguna sebelum autentikasi selesai.

Rujukan · [ADB reverse](https://developer.android.com/develop/ui/views/layout/webapps/access-local-server) · [Android NSD](https://developer.android.com/reference/android/net/nsd/NsdManager)

### Profil pairing Wi-Fi yang diimplementasikan

Profil awal memakai satu alamat IPv4 privat pilihan pengguna dan WSS pada port 8443. Pemindaian QR menggantikan pencarian layanan untuk alur ini. Android menggunakan jalur `/v1`. Setiap objek JSON memuat `v: 1`. QR dan pesan disimpan dalam memori selama transaksi, tanpa riwayat token.

| Tahap | Isi dan batas |
|---|---|
| QR | `desktop_id` adalah 32 karakter pertama dari `pin` (SHA-256 SPKI dalam heksadesimal). `addresses` berisi satu IP, `port` bernilai 8443, `token` acak 128 bit dan `expires_at_ms` berupa waktu Unix milidetik. Desktop memeriksa batas 120 detik termasuk waktu konfirmasi. |
| TLS | Android memeriksa pin dari QR atau penyimpanan lokal, sertifikat server dan IP. Sertifikat klien bertanda tangan sendiri membuktikan kepemilikan kunci lewat TLS. `device_id` adalah SHA-256 DER sertifikat klien dalam heksadesimal. Koneksi TLS saja belum memberikan akses sesi. |
| Pairing | HP mengirim `pair.start` dengan `device_id`, `name` dan `token`. Desktop menghabiskan token dan mengirim `pair.code` berisi `request_id`, `name` dan `code` enam digit berupa string. HP membalas `pair.confirm` dengan `request_id` yang sama dan `approve: true`. Penolakan atau penutupan kanal membatalkan transaksi. |
| Penyimpanan | Setelah kedua persetujuan, desktop menyimpan identitas HP dengan DPAPI lalu mengirim `pair.ok` dengan `request_id`. HP menyimpan pin, nama dan IP desktop. Kunci privat HP tetap di Android Keystore. |
| Sesi | Kirim `hello` dengan `device_id` pada kanal tadi atau kanal mTLS baru. Hanya perangkat tepercaya yang menerima `session.ready` berisi `session_id` baru dan `transport: "wifi"`. Perintah `pair.revoke` berisi ID sesi aktif. Pemutusan biasa mempertahankan kepercayaan. |

Jika desktop menyertakan `battery: true` pada `session.ready`, Android mengirim `session.battery` saat tersambung dan ketika pembacaan berubah. Pesan membawa persen `level` berupa bilangan bulat 0–100 dan `charging` berupa boolean pada sesi yang sama. Desktop menyimpan nilai di sesi aktif saja. HP versi lama tetap bisa tersambung.

Desktop menerima satu sesi aktif per identitas HP. HP lain dapat memasangkan dan menyambung sementara sesi yang sudah ada tetap aktif. Sambungan ulang dengan identitas yang sama mengganti sesi lama HP itu saja. Desktop merutekan notifikasi, baterai, mirror, serta socket video USB menggunakan identitas HP dan ID sesi yang sesuai.

### Jalur relay

Jalur ini dipakai saat HP dan PC tidak berada di jaringan yang sama. PC dan HP sama-sama membuka koneksi keluar ke [relay](../relay/README.md), lalu relay meneruskan byte di antara keduanya. TLS dua arah dan WSS yang sama dengan Wi-Fi berjalan utuh di dalamnya. Relay hanya melihat byte terenkripsi, alamat IP, waktu dan ukuran data.

Pengguna mengisi alamat relay di PC. PC membuat dua jenis kode acak 256 bit, ditulis sebagai 64 karakter heksadesimal dan disimpan dengan DPAPI.

| Kode | Pemegang | Kegunaan |
|---|---|---|
| `secret` | PC, dikirim ke relay | Membuka ruang PC. |
| `room` | PC dan HP | SHA-256 dari byte `secret`. Alamat ruang. |
| `dial` | PC dan satu HP | Izin memanggil ruang. Relay menerima SHA-256-nya dari PC. Dibuat saat HP pertama kali tersambung dengan relay aktif dan dihapus saat akses HP dicabut. |

**Membagikan kode** · `session.ready` memuat `relay` berisi `url`, `room` dan `dial`. Pesan ini hanya dikirim ke HP tepercaya di dalam sesi terenkripsi, lewat jalur apa pun, sehingga HP yang sudah dipasangkan tidak perlu memindai QR lagi. `relay: null` berarti relay dimatikan dan HP menghapus kode lama. Tanpa kolom itu HP mempertahankan kode yang ada. Alamat baru selalu memakai kode baru. Jika pengaturan berubah, PC menutup sesi dengan kode 1011 agar HP menyambung lagi dan menerima perubahan.

| Pesan ke relay, teks pertama di setiap WebSocket | Hasil |
|---|---|
| PC: `{"v":1,"type":"listen","secret":…,"dials":[…]}` | Relay membalas `listening` dan menahan ruang selama koneksi hidup. Koneksi baru dengan `secret` yang sama mengganti yang lama. PC mengirim pesan yang sama lagi saat daftar HP berubah, dan ping setiap 30 detik. |
| HP: `{"v":1,"type":"dial","room":…,"dial":…}` | Jika kode cocok, relay mengirim `{"v":1,"type":"dial","ticket":…}` ke PC. HP boleh langsung mengirim byte TLS. |
| PC: `{"v":1,"type":"accept","ticket":…}` pada koneksi baru | Relay menyambungkan kedua koneksi. Setelah itu hanya frame biner yang diteruskan, maksimal 64 KiB. Tiket berlaku sekali selama 7 detik. |

Relay menutup koneksi dengan 4403 jika kode HP tidak terdaftar, 4404 jika PC tidak ada, 4408 jika PC tidak menjawab, 4409 jika ruang diambil alih koneksi baru dari PC yang sama, dan 4429 jika batas tercapai.

- `session.ready` memuat `transport: "relay"` dan `mirror: false`. Mirror, audio dan kendali tidak tersedia di jalur ini. `pair.start` ditolak, sehingga pairing tetap memerlukan jaringan lokal atau kabel.
- Android mencoba USB, Wi-Fi, lalu relay. Sebuah percobaan yang gagal atau belum selesai dalam lima detik dilanjutkan ke jalur berikutnya. Percobaan ulang selalu mulai lagi dari USB. Sesi relay juga disambungkan ulang dari awal saat Android beralih ke jaringan baru, karena PC mungkin sudah terjangkau langsung.
- Android menyambungkan TLS melalui port loopback sementara, sehingga sertifikat desktop memakai alamat 127.0.0.1 seperti pada USB. Pin dan sertifikat klien diperiksa seperti biasa.
- Alamat relay memakai `wss://` dengan sertifikat publik. Build debug juga menerima `ws://` untuk uji emulator.

> **Uji R-01** · Pasangkan HP lewat Wi-Fi dengan relay aktif, lalu pindahkan HP ke data seluler. HP tersambung lagi dengan label internet dan notifikasi baru memunculkan popup di PC. Kembalikan HP ke Wi-Fi yang sama. Sesi berpindah ke Wi-Fi tanpa popup berulang.

## Pengiriman dan sinkronisasi notifikasi

Setiap pesan setelah handshake membawa `v`, `session_id` dan `type`. ID sesi berubah setiap koneksi. `request_id` memasangkan perintah dan respons. Waktu kalender dalam milidetik Unix, ukuran dalam byte dan laju data dalam bit per detik.

~~~json
{
  "v": 1, "session_id": "s7", "type": "notification.upsert",
  "epoch": "e2", "sequence": 42, "event_id": "ev42",
  "notification_key": "example.chat|123",
  "app": "Contoh", "chat": true,
  "package": "example.chat", "title": "Percakapan",
  "body": "Pesan uji", "posted_at_ms": 1797688443000
}
~~~

### Aturan pengiriman

| Pesan | Perilaku penerima |
|---|---|
| `notification.upsert` | Buat atau perbarui record berdasarkan perangkat dan notification_key. Event yang sama hanya diproses sekali. |
| `notification.remove` | Hapus record beserta toast bila ada. Penghapusan kedua aman diabaikan. |
| `notification.ack` | Windows mengonfirmasi epoch dan sequence tertinggi yang diproses berurutan. Notifikasi yang belum dikonfirmasi dianggap belum diterima PC. |
| `session.resume` | Windows mengirim epoch dan posisi terakhir. Android menganggap posisi itu sebagai konfirmasi jika epoch cocok, lalu mengirim snapshot. |
| `notification.snapshot` | Kirim daftar aktif pada batas sequence tertentu. Pecah menjadi bagian bernomor mulai 0 dengan snapshot_id dan jumlah bagian. Daftar kosong tetap dikirim. |

### Profil notifikasi Wi-Fi yang diimplementasikan

- Sesudah `session.ready`, Windows meminta `session.resume` dengan `epoch` dan `sequence`. Desktop baru memakai string kosong dan 0. Android selalu membalas dengan snapshot dan tidak mengirim ulang event satu per satu. Desktop tetap menerima event `historical: true` dari HP versi lama tanpa memunculkan popup.
- Selama koneksi terputus dan mencoba ulang, Android tetap mencatat perubahan di RAM. Notifikasi baru dan item chat yang berubah dihitung sebagai peringatan. Perubahan lain, misalnya progres unduhan, tidak. Satu item snapshot memuat `missed: true`, yaitu peringatan terbaru yang belum dikonfirmasi PC dan terjadi kurang dari lima menit lalu menurut jam HP. Desktop memunculkan popup untuk item itu hanya pada snapshot pertama setiap sesi. Item lainnya hanya masuk ke daftar. Notifikasi yang sudah dihapus di HP tidak dikirim. Versi lama mengabaikan kolom ini.
- Android mengirim ulang daftar aktif setelah resume, perubahan pilihan aplikasi, atau perubahan akses. Tiap `notification.snapshot` memuat `epoch`, `sequence`, `snapshot_id`, `part` (berawal dari 0), `parts`, `items`, `access` (listener siap) dan `enabled` (ada aplikasi terpilih). Satu antrean Kotlin menyelesaikan seluruh bagian sebelum perubahan berikutnya. Daftar kosong memakai satu bagian. Batas saat ini 512 notifikasi aktif dan 12 per bagian.
- Setiap item memuat `notification_key`, `package`, `app` (label), `chat` (kategori pesan), `title`, `body` dan `posted_at_ms`. Upsert menambahkan `event_id`, `epoch` dan `sequence`. Remove memakai tiga kolom itu dan `notification_key`. ACK mengembalikan `epoch` dan `sequence` setelah perubahan atau bagian terakhir snapshot diterima. Celah urutan memicu resume.
- Item chat dianggap berubah jika kolom yang terlihat berubah atau ada pesan masuk baru, termasuk saat isinya disamarkan. Android mengenali pesan baru dari waktu dan teks pesan masuk terakhir, atau dari judul dan isi asli jika aplikasi tidak menyertakan daftar pesan. Data pembanding ini hanya ada di RAM HP. Jika isi disamarkan, desktop hanya menerima `posted_at_ms` baru dan memunculkan popup. Notifikasi yang dipasang ulang tanpa pesan masuk baru, misalnya setelah pengguna membalas, tidak menghasilkan event. Ada dua pengecualian yang tetap memunculkan popup: pengirim menghapus pesan terakhirnya, dan aplikasi memasang ulang pesan sensitif yang disamarkan oleh Android 15+ dengan waktu tampilan (`when`) berbeda atau kosong. Sebaliknya, pesan sensitif berikutnya di percakapan yang sama terlewat jika aplikasi tidak memperbarui waktu itu.
- Pilihan paket dan izin mengirim isi disimpan di HP per desktop. Secara default daftar izin kosong dan isi disamarkan. HP mengabaikan notifikasi Hibiki Link, profil lain, ringkasan grup dan notifikasi berstatus rahasia. Penyaringan pola kode sensitif tidak menjamin semua rahasia terdeteksi. Toast Windows tetap tanpa isi dan hanya tercatat senyap di Action Center. Popup Hibiki Link boleh menampilkan isi yang dikirim HP karena jendelanya hanya hidup di memori aplikasi dan tidak tampil di layar kunci. Popup mengikuti pilihan **Tampilkan isi pesan** di dashboard, ditutup saat Windows terkunci atau tidur, dan tidak muncul selama layar penuh, presentasi, saat Windows terkunci, atau bila notifikasi Hibiki Link dimatikan di Pengaturan Windows. Dashboard dan popup tidak menyimpan riwayat ke disk.

### Ketika koneksi putus

Android membuat epoch baru jika penghitung direset. Gunakan sequence berurutan per perangkat dan epoch. Sequence tetap bertambah saat koneksi terputus. Bila ada celah, minta `session.resume` untuk mendapat snapshot. Ganti daftar hanya setelah semua bagian tiba, lalu terapkan perubahan sesudah batas snapshot. Buang snapshot parsial dari sesi lama.

**Deteksi koneksi** · Mulai uji dengan ping setelah 30 detik tanpa trafik, tandai putus setelah tiga kegagalan. Coba ulang dengan jeda 1, 2, 4 hingga 30 detik disertai jitter. Jeda kembali ke awal setelah PC mengirim `notification.ack` pertama dalam sesi. Saat Android beralih ke jaringan baru, percobaan baru langsung dijalankan dengan jeda awal dan menggantikan percobaan yang masih menunggu. Ukur dampak terhadap baterai.

**Kapan berhenti mencoba** · Setelah sesi pernah tersambung, Android terus mencoba walau verifikasi TLS gagal, waktu habis atau desktop menutup sesi karena gangguan. Perangkat lain di jaringan berbeda bisa memakai alamat IP yang sama dengan PC, dan pin tetap menolaknya sebelum ada data yang dikirim. Desktop menutup sesi yang gagal dengan kode 1011. Penutupan tanpa kode berarti sesi sengaja diakhiri lewat **Putuskan**, pencabutan akses atau sesi pengganti, sehingga Android berhenti. Android juga berhenti saat pengguna memilih **Putuskan**, saat menerima `error`, dan saat pesan tidak sesuai protokol. Kegagalan pada percobaan pertama langsung ditampilkan tanpa percobaan ulang.

> **Uji P-01** · Kirim A, perbarui A, kirim ulang event kedua, putuskan koneksi, lalu hapus A di HP. Setelah tersambung kembali tidak ada A di Windows dan tidak muncul toast duplikat.

> **Uji P-02** · Putuskan jaringan HP selama dua menit, kirim B lalu C, dan sambungkan kembali. Windows menampilkan B dan C di daftar dan satu popup untuk C. Putuskan lalu sambungkan sekali lagi tanpa notifikasi baru. Tidak ada popup yang muncul.

> **Uji P-03** · Samarkan isi, lalu kirim dua pesan berteks sama di satu percakapan dan satu kode OTP dari pengirim lain. Windows memunculkan satu popup untuk setiap pesan. Putuskan lalu sambungkan jaringan HP tanpa pesan baru. Tidak ada popup yang muncul. Putuskan lagi, kirim satu pesan, lalu sambungkan. Hanya pesan itu yang memunculkan popup, dan teksnya tidak pernah sampai ke Windows.

## Kontrak kualitas video

Windows menyimpan preferensi per perangkat dan jalur. Android memeriksa kemampuan encoder, ukuran sumber dan batas perangkat sebelum menerapkan permintaan. UI membedakan nilai yang diminta, konfigurasi terapan dan hasil pengukuran.

| Preset awal | Sisi pendek maks. | FPS maks. | Bitrate acuan |
|---|---:|---:|---:|
| Hemat daya | 480 px | 15 | 1 Mbps |
| Rendah | 720 px | 30 | 2 Mbps |
| Seimbang · Wi-Fi | 1080 px | 30 | 4 Mbps |
| Tinggi · USB | 1080 px | 60 | 8 Mbps |
| Ultra | 1440 px | 60 | 16 Mbps |
| Native | Sesuai sumber | Hingga 60 | 20-30 Mbps |

**Satuan** · 1 Mbps = 1.000.000 bps. Pertahankan rasio aspek, hindari upscaling dan sesuaikan alignment encoder. Sumber 1080 × 2400 dengan batas 720 menghasilkan sekitar 720 × 1600. Saat landscape, dimensi bertukar. Semua preset tunduk pada hasil negosiasi.

~~~json
{
  "v": 1, "session_id": "s7", "type": "mirror.configure",
  "request_id": "r9", "stream_id": "m3",
  "quality": {
    "mode": "manual", "codec": "h264",
    "max_short_edge": 720, "max_fps": 30,
    "bitrate_bps": 3000000
  }
}
~~~

### Urutan pesan

1. **Android** mengirim `mirror.capabilities` berisi kombinasi codec, dimensi, fps dan rentang bitrate yang didukung. Untuk Native, gunakan `max_short_edge: null`.
2. **Windows** mengirim `mirror.start` dengan objek quality seperti di atas, tanpa stream_id. Android meminta persetujuan dan mengembalikan `mirror.configured` berisi request_id, stream_id, geometri dan nilai terapan.
3. **Windows** mengirim `mirror.configure` saat pengguna mengubah kualitas. Android membalas dengan konfigurasi terapan atau error. Usulkan preset lebih rendah bila opsi tidak didukung.
4. **Android** mengirim `mirror.stats` selama mirror, misalnya tiap detik. Laporkan ukuran terkini, fps, bitrate terukur dan frame yang dibuang. Windows mengukur tambahan frame yang gagal ditampilkan.
   - Untuk melacak jeda, Wi-Fi v1 juga mengirim rata-rata detik terakhir:
     - `encode_ms`: waktu encode per frame.
     - `send_delay_ms`: lama paket menunggu di antrian kirim WebRTC.
   - Android juga mengirim:
     - `encoder`: nama encoder.
     - `limit`: alasan WebRTC menurunkan kualitas (`none`, `bandwidth` atau `cpu`).
     - `estimate_bps`: estimasi bandwidth keluar.
   - Windows menambahkan RTT, waktu buffer, dan waktu decode per frame dari statistik penerima.
   - Windows juga mengukur jeda ujung ke ujung per frame, dari metadata frame video:
     - Dari waktu capture di Android (yang dikonversi WebRTC ke jam PC) sampai paket terakhir frame itu diterima.
     - Dari diterima sampai frame ditampilkan.
     - WebView2 bisa tidak mengisi waktu capture; kalau begitu, bagian pertama ditampilkan "?".
   - Untuk melacak video yang patah-patah, Windows juga menampilkan total sejak stream dimulai:
     - Paket hilang.
     - NACK dan PLI.
     - Keyframe yang di-decode.
     - Frame yang dibuang sebelum decode.
     - Jumlah dan lama video macet.

**Makna bitrate** · Wi-Fi memakai batas maksimum WebRTC, termasuk saat mode manual. Mode adaptif dapat menurunkan resolusi atau fps. USB memakai target encoder manual. Bitrate aktual dapat berubah mengikuti konten. H.264 adalah codec awal.

## Video, input dan pemulihan

Satu stream aktif per sesi. Setelah alokasi, setiap pesan terkait stream menyertakan stream_id. Ketika sesi berganti, buang antrean input, hentikan capture, tutup kanal video dan kembali ke notifikasi saja.

### Mirror ADB dengan scrcpy 5.1

1. Android 11+ menawarkan `adb: true` pada `mirror.capabilities`. Desktop dengan WebCodecs boleh mengirim `mirror.adb` dengan `request_id` acak 128 bit dalam heksadesimal, `quality`, `audio` dan `control`. Versi yang belum mendukung ADB tetap memakai `mirror.start`.
2. Saat HP terbuka dan pintasan diizinkan, aplikasi mendengarkan di soket Android `localabstract:hibiki_<request_id>`. Balasan WSS `mirror.adb.ready` berisi `stream_id` yang sama dengan `request_id`, ukuran layar, pilihan audio efektif dan `proof` berupa UUID acak baru. PC membandingkannya dengan 36 byte dari soket itu sebelum mengirim server. Coba hanya transport ADB berstatus `device`, USB lebih dahulu lalu jaringan. Jangan menebak HP dari model atau urutan perangkat.
3. Media melewati transport ADB yang cocok. Server scrcpy mengirim H.264 dan PCM stereo 16-bit 48 kHz. Jika desktop meminta kendali dan HP menawarkan `native: true` di `mirror.adb.ready`, buka soket kendali setelah soket media. Matikan sinkronisasi clipboard dan penyalaan layar otomatis. Klien Rust mengubah paket untuk WebCodecs dengan format IPC USB dan bit 2 tambahan untuk stereo. Setelah menerima keyframe dan header audio bila diminta, PC mengirim `mirror.adb.active` dengan `stream_id`. HP membalas `mirror.configured`, memperbarui status dan mengirim `mirror.geometry` saat rotasi. Pergantian kualitas hanya memulai ulang encoder scrcpy setelah memeriksa kembali identitas.
4. Jika persiapan gagal, gunakan `mirror.stop` lalu `mirror.start` dengan permintaan baru untuk MediaProjection. Jangan mencoba ADB berulang kali pada permintaan yang sama. Saat HP menghentikan mirror, layar mati, jendela ditutup atau koneksi utama berakhir, batalkan tugas ADB dan tutup soket. Kendali tetap memerlukan persetujuan terpisah lewat Hibiki Link.
5. Desktop menandai `control.request` dengan `native: true` saat soket siap. Hanya setelah HP membalas `control.granted` dengan tanda yang sama untuk stream aktif, Rust bisa mengirim sentuhan, gulir dan tombol ke scrcpy. Koordinat mengikuti ukuran frame video. Desktop membatalkan sentuhan saat geometri berubah atau kendali dicabut.
6. Jika Android menolak injeksi atau penulisan soket gagal, desktop mematikan jalur native untuk sesi itu dan mengirim `control.fallback` lewat WSS. HP membalas dengan tipe yang sama dan `pending: true` jika perlu mengaktifkan Aksesibilitas dan menyetujui lagi. Jika layanan sudah aktif, izin tetap berlaku. Jangan mengulang input yang gagal secara otomatis.

### Implementasi mirror Wi-Fi v1

- Desktop menandai dukungan dengan `mirror: true` pada `session.ready`. Android membalas `mirror.capabilities` dengan ukuran sumber, daftar `profiles` dan `codecs`. Preset Wi-Fi saat ini meliputi 1080p30, 720p60, 720p30 dan 480p15. Preferensi H.264 diikuti VP8 bila tersedia. Codec aktual mengikuti hasil SDP.
- `mirror.start` menunggu persetujuan di HP maksimal 90 detik. `mirror.stop` memakai request_id awal untuk membatalkan sebelum stream dialokasikan. Sesudah alokasi, sertakan juga stream_id. Identitas sesi dan stream membatasi penerimaan sinyal. Penutupan atau pergantian sesi mengakhiri video.
- `rtc.offer` dan `rtc.answer` membawa string `sdp`. `rtc.ice` membawa objek `candidate` dengan candidate, sdpMid dan sdpMLineIndex. ICE lokal tanpa STUN atau TURN. Jika WebView2 menyamarkan host dengan nama .local, desktop mengirim IP antarmuka lokal dari soket WSS yang terautentikasi. Video dan audio dikirim melalui DTLS-SRTP langsung antarperangkat.
- Android menerapkan batas resolusi di sumber, membatasi fps dan bitrate lewat sender, dan mengirim `mirror.geometry` saat ukuran berubah. WebView2 mengukur dimensi video, codec, fps, frame yang terlewat, dan RTT jaringan. Statistik video hanya menggunakan baris RTP video.
- `audio: true` pada `mirror.start` menyatakan desktop mendukung audio. Persetujuan tetap diberikan di HP per sesi. Jika aktif, offer menyertakan track Opus send-only pada stream `display` yang sama dengan video. Tanpa dukungan, izin atau sumber, offer hanya berisi video. Bila sumber audio berhenti di tengah sesi, HP mengirim `mirror.audio` dengan `active: false` dan `stream_id`. Tombol speaker hanya membisukan pemutaran lokal.

### Video melalui USB

Setelah `mirror.configured`, Windows menyiapkan port lalu mengirim `mirror.video_ready` dengan token baru lewat WSS. Android kemudian membuka kanal TLS video. Windows memverifikasi identitas yang sama dengan kanal kontrol. Pesan pertama berupa panjang JSON uint32 big-endian lalu JSON berisi session_id, stream_id dan token sekali pakai dari kanal kontrol. Tolak header pembuka di atas 4 KiB atau token yang tidak cocok.

| Urutan dalam setiap frame | Format v1 |
|---|---|
| 1 · Panjang payload | uint32 big-endian. Hanya ukuran payload, 1 byte hingga 8 MiB. Tolak ukuran berlebih sebelum alokasi. |
| 2 · Timestamp | uint64 big-endian. PTS dalam mikrodetik relatif terhadap awal stream. |
| 3 · Flags | uint8. Bit 0 menandai keyframe. Bit 1 menandai audio PCM. Bit lainnya bernilai nol. |
| 4 · Payload | Satu access unit H.264 Annex B. Sertakan SPS dan PPS pada keyframe IDR. Mulai stream dan konfigurasi baru dengan keyframe. |

Untuk perubahan ukuran USB, hentikan koneksi video lama dan buat stream_id beserta token baru. Pertahankan WSS dan proyeksi yang masih valid. Minta persetujuan kendali baru sebelum mengaktifkan input. Decoder menunggu keyframe. Jika sinkronisasi hilang, kirim `mirror.keyframe`. Di Wi-Fi, Android mengirim `rtc.offer`, Windows membalas `rtc.answer`, lalu keduanya bertukar `rtc.ice` lewat WSS.

### Implementasi USB v1

Profil ini menyederhanakan rancangan di atas. Pesan kontrol, input, keyboard, kendali dan notifikasi sama dengan Wi-Fi.

- **Jalur** · Windows memasang reverse `norebind` untuk 27184 lalu 27183 pada setiap HP USB yang berstatus `device`. Windows memakai protokol server ADB di port 5037 secara langsung, sehingga server ADB versi lain milik alat lain tidak dimatikan. `adb start-server` hanya dijalankan jika belum ada server. Serial `ip:port`, nama mDNS dan emulator (kecuali build debug) diabaikan. Pemetaan yang sama dari proses sebelumnya dipakai ulang. Pemetaan milik alat lain tidak ditimpa. Pemetaan dibuat untuk kedua port atau tidak sama sekali. Pemetaan yang gagal dicoba lagi tiap 5 detik, begitu pula pencarian ADB dan port PC yang sedang dipakai. Saat keluar, Windows hanya menghapus pemetaan miliknya, dengan batas waktu.
- **Koneksi** · Setiap `connect`, `scan` dan percobaan ulang, Android mencoba `wss://127.0.0.1:27183/v1` lebih dulu. Jika gagal sebelum terbuka, termasuk kunci desktop lain di kabel, atau belum terbuka setelah 5 detik, Android mencoba alamat Wi-Fi. Sertifikat server USB memuat SAN `127.0.0.1` dengan kunci yang sama, sehingga pin dan pairing tetap berlaku. `session.ready` memuat `transport: "usb"`. Sesi baru dari HP yang sama menggantikan sesi lama, tanpa perpindahan otomatis di tengah sesi.
- **Token video** · Pada sesi USB, `mirror.start` dari desktop memuat `video_token` (128 bit, sekali pakai) sebagai ganti `mirror.video_ready`. Setelah persetujuan capture, HP membuka 27184 dengan TLS dua arah dan header `{v, session_id, stream_id, token}`. Desktop menerima header sebelum `mirror.configured` tiba. Penghentian mirror, permintaan baru atau akhir sesi menutup soket itu.
- **Encoder** · MediaCodec H.264 dengan input Surface, ukuran kelipatan 8 yang diperkecil sampai encoder menerima ukuran dan fps profil, keyframe tiap 10 detik dan frame terakhir diulang setelah 100 ms layar diam. SPS dan PPS disertakan di depan setiap keyframe. Perubahan ukuran, rotasi atau kualitas membuat encoder baru pada soket dan stream_id yang sama. Display pindah ke Surface baru sebelum encoder lama dihentikan, dan sisa frame encoder lama dibuang. Lalu `mirror.geometry` atau `mirror.configured` dikirim seperti Wi-Fi.
- **Audio** · Bila disetujui, PCM 16-bit mono 48 kHz dari AudioPlaybackCapture dikirim per 20 ms dengan bit 1. `mirror.configured` memuat `audio` agar desktop tahu ada track audio. Mute media HP dan `mirror.audio` mengikuti aturan Wi-Fi.
- **Desktop** · Rust meneruskan byte setelah panjang frame ke jendela mirror lewat kanal IPC biner yang sama dengan sinyal JSON. WebCodecs mendekode H.264 dan `MediaStreamTrackGenerator` mengisi elemen `<video>` yang sama dengan Wi-Fi. Jika antrean decode lebih dari 6 frame, desktop melewati frame sampai keyframe dan mengirim `mirror.keyframe`, diulang tiap detik selama keyframe belum tiba.
- **Statistik** · Android mengirim `mirror.stats` tiap detik berisi `width`, `height`, `fps`, `bitrate_bps` dan `encoder` dari keluaran encoder. Preset tambahan 1080p60 8 Mbps hanya tersedia lewat USB.

### Input dan penghentian

- **Persetujuan** · `control.request` memicu persetujuan di HP. Hanya `control.granted` pada stream yang berlaku mengizinkan input. Cabut hak saat `control.revoke`, lock, putus atau stop.
- **Geometri** · `mirror.geometry` mengirim ukuran, rotasi dan geometry_id. `input.tap` dan `input.swipe` memakai koordinat 0-1 relatif pada gambar aktif yang sudah berorientasi benar. Tolak geometri lama, koordinat di luar area dan input tanpa izin. Jangan memutar koordinat dua kali.
- **Aksi** · `input.scroll`, `input.text` dan `input.global` hanya untuk aksi yang didukung. Jangan log teks atau mengulang input setelah reconnect. Salah satu pihak dapat mengirim `mirror.stop`.
- **Kegagalan** · Respons `error` memuat request_id jika tersedia, code dan retryable. Gunakan kode seperti `permission_denied`, `unsupported_quality`, `stale_geometry` dan `decoder_unavailable`. Pertahankan notifikasi bila hanya video yang gagal.

### Implementasi kendali Wi-Fi v1

- **Seluruh layar** · HP meminta seluruh layar untuk semua mode. Desktop menambahkan `control: true` pada `mirror.start` bila pengguna memilih Mirror + Remote Control. Di Android 14+, HP tetap menjawab `control.request` dengan `control.revoke` jika tanda ini tidak ada. Kendali perlu persetujuan terpisah.
- **Permintaan** · Pada mode tersebut, desktop mengirim `control.request` dengan stream_id setelah `rtc.answer`. Android menampilkan persetujuan di aplikasi dan mewajibkan layanan Accessibility *Kendali Hibiki Link* aktif untuk jalur tanpa kendali native. Persetujuan menghasilkan `control.granted`. Penolakan, pencabutan dari HP, layanan Accessibility yang dimatikan, atau mirror tanpa `control: true` menghasilkan `control.revoke`. Jika `control.granted` tiba setelah desktop beralih ke pantau saja, desktop membalas `control.revoke`. Desktop mengirim `control.revoke` saat mode diganti ke pantau saja. Penghentian mirror, putus koneksi, dan layar mati mengakhiri kendali.
- **Sentuhan** · `input.tap` membawa `x`, `y` dan `duration_ms`. `input.swipe` menambahkan `x2` dan `y2`. Koordinat bernilai 0-1 pada gambar aktif dan disertai `geometry_id` terakhir dari `mirror.configured` atau `mirror.geometry`. Android memetakan koordinat ke ukuran layar penuh dan membatasi durasi 1-10.000 ms. Klik yang ditahan menjadi tekan lama.
- **Penolakan** · Android mengabaikan input tanpa grant aktif, dengan geometri lama, atau di luar 0-1. Kegagalan menjalankan input juga diabaikan. Tidak ada respons `error` agar video tetap berjalan. Desktop juga menahan input selama rasio frame dan geometri berbeda, misalnya saat rotasi.
- **Roda mouse dan tombol** · Desktop mengumpulkan delta roda selama 300 ms lalu mengirim satu `input.swipe` 200 ms agar gesture berikutnya tidak membatalkan gesture yang sedang berjalan. Titik awal dijaga 10% dari tepi agar tidak memicu gesture navigasi Android. `input.global` membawa `action` berisi `back`, `home`, `recents`, `volume_up` atau `volume_down`. Volume mengubah stream media. `input.scroll` belum diimplementasikan. Android meneruskan semua tipe `mirror.`, `rtc.`, `control.` dan `input.` ke pengelola mirror yang mengabaikan tipe tak dikenal tanpa memutus sesi.
- **Keyboard PC** · `control.granted` memuat `keyboard: true` pada Android 13+ jika Aksesibilitas aktif. Keyboard selalu memakai jalur ini. Selama kendali aktif, `control.editor` mengirim `editor_id` sementara saat ada kolom yang didukung. Pesan tanpa ID membatalkan tujuan saat ini. Isi dan nama kolom tidak ikut dikirim. Kolom yang ditandai Android sebagai sandi, termasuk sandi angka, ditolak.
- **Input keyboard** · Kirim `input.text` dengan `text` 1–4096 unit UTF-16 atau `input.key` dengan `key` berupa `backspace`, `delete`, `enter`, `left`, `right`, `up` atau `down`. Wajib menyertakan `session_id`, `stream_id`, `geometry_id` dan `editor_id` yang masih aktif. Enter mengikuti aksi editor Android. Shift+Enter mengirim karakter baris baru. Abaikan input yang tidak valid tanpa menghentikan mirror. Tidak ada pencatatan isi ketikan, sinkronisasi clipboard, atau pengiriman ulang.

Rujukan · [H.264 di WebCodecs](https://www.w3.org/TR/webcodecs-avc-codec-registration/) · [Parameter WebRTC Android](https://webrtc.googlesource.com/src/+/refs/heads/main/sdk/android/api/org/webrtc/RtpParameters.java)
