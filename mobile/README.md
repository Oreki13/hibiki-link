# Hibiki Link untuk Android

Aplikasi Flutter dan Kotlin ini mendukung pairing Wi-Fi dengan Hibiki Link untuk Windows.

## Menjalankan

Gunakan Flutter stable (diuji dengan 3.50.3, Dart 3.14.3), Android SDK Platform 37 dan NDK 30.0.16248370. Modul Android memakai Kotlin dan ID aplikasi `dev.gunzho.hibiki`. Pastikan emulator atau HP Android tersedia di `flutter devices`.

Dari folder `mobile/`, jalankan

```sh
flutter pub get
flutter run
```

Untuk memeriksa kode dan membuat APK debug, jalankan

```sh
flutter analyze
flutter test
flutter build apk --debug
```

APK tersimpan di `build/app/outputs/flutter-apk/app-debug.apk`.

## Pairing Wi-Fi

1. Hubungkan PC dan HP ke jaringan lokal yang sama. Buka **Tambah perangkat** di dashboard Windows. Bila ada beberapa alamat IP, pilih alamat yang sesuai dengan jaringan HP.
2. Pilih **Pindai QR → Buka kamera** di HP dan izinkan kamera. Pindai QR sebelum 120 detik.
3. Jika enam digit sama, pilih **Kode cocok** di kedua perangkat. Tunggu status **Terhubung**.
4. Pilih **Putuskan** untuk mengakhiri sesi dan **Hubungkan** untuk menggunakan kembali identitas tersimpan. Untuk lebih dari satu desktop, pilih PC di **Pengaturan**. Jika IP PC berubah, pindai QR baru.
5. **Lupakan** menghapus desktop dari HP dan meminta pencabutan bila sesi sedang aktif. Saat offline, cabut juga akses HP di PC.

## Meneruskan notifikasi

1. Pada **Status**, pilih **Buka akses notifikasi** dan izinkan Hibiki Link di pengaturan Android. Izin ini memungkinkan aplikasi membaca notifikasi HP. Pairing tidak memerlukan izin ini. Jika **Menyambungkan** muncul, izinnya sudah ada tetapi Android belum menyambungkan layanan, misalnya setelah APK dipasang ulang. Pada Android 14+ aplikasi meminta sambungan ulang saat dibuka. Jika tidak berubah, matikan lalu nyalakan lagi aksesnya.
2. Saat PC terhubung, buka **Pilih aplikasi**. Centang aplikasi yang boleh diteruskan ke PC tersebut lalu pilih **Simpan**. Daftar awal kosong. Jika diminta, izinkan tampilan notifikasi Hibiki Link agar tindakan **Putuskan** tersedia di HP.
3. Secara default hanya nama aplikasi dan penanda bahwa isi disembunyikan yang ditampilkan. PC tetap memunculkan popup untuk pesan chat baru, tanpa isinya. Aktifkan **Sertakan isi pesan** hanya jika isi boleh terlihat pada PC tersebut. Filter kode sensitif bersifat heuristik dan bisa melewatkan pola tertentu.
4. Kosongkan pilihan untuk menghentikan penerusan ke PC itu. Cabut akses Android untuk menghentikan penerusan ke semua PC. **Putuskan** juga menghentikan layanan koneksi dan percobaan ulang.
5. Jika koneksi terputus, HP terus mencoba menyambung dan mencatat notifikasi baru di memori. Setelah tersambung, notifikasi yang masih ada di HP muncul di daftar PC. PC memunculkan satu popup untuk yang terbaru jika usianya kurang dari lima menit. Catatan ini hilang jika Android menghentikan aplikasi atau kamu memilih **Putuskan**.

Kotlin menangani WSS, Android Keystore, listener dan layanan koneksi. Flutter mengelola navigasi dan pemindai. Jika Android menghentikan proses atau HP dimulai ulang, buka aplikasi dan pilih **Hubungkan**. IP manual dan penemuan perangkat dengan mDNS belum aktif.

## Notifikasi dari jaringan lain

Jika [relay aktif di PC](../desktop/README.md#notifikasi-saat-hp-di-jaringan-lain), sambungkan HP sekali lewat Wi-Fi yang sama atau kabel USB. Setelah itu HP tetap meneruskan notifikasi dari data seluler atau Wi-Fi lain. Status menampilkan **Internet lewat relay**. HP selalu mencoba kabel dan Wi-Fi lebih dulu, jadi perpindahan ke relay memerlukan beberapa detik. Pilihan aplikasi dan **Sertakan isi pesan** sama untuk semua jalur. Mirror tidak tersedia lewat relay.

HP mempertahankan koneksi ke relay selama layanan berjalan, sehingga baterai dan kuota terpakai lebih banyak daripada di Wi-Fi rumah. Pilih **Putuskan** jika tidak diperlukan. Jika HP kembali ke rumah tetapi masih memakai relay, pilih **Putuskan** lalu **Hubungkan**.

## Kabel USB

Aktifkan **Opsi pengembang → USB debugging**, sambungkan kabel data ke PC yang menjalankan Hibiki Link dan setujui sidik jari RSA PC. Setelah desktop menampilkan **Kabel USB siap**, pilih **Hubungkan** atau pindai QR. Aplikasi mencoba kabel lebih dulu, lalu Wi-Fi. Status menampilkan **Kabel USB · ADB reverse** saat tersambung lewat kabel. Wi-Fi dan data seluler boleh mati. Mirror memakai encoder H.264 HP. Audio dan kendali meminta izin yang sama seperti Wi-Fi. Mencabut kabel memutus sesi dan aplikasi mencoba menyambung kembali lewat Wi-Fi.

## Berbagi layar ke PC

Jika HP Android 11+ sudah terhubung ke Hibiki Link dan [ADB pada PC yang sama](../desktop/README.md#mirror-langsung-dengan-adb) melalui USB atau Wireless debugging, **Buka Jendela Mirror** langsung membagikan layar dan audio saat HP tidak terkunci. Hibiki Link di HP boleh berada di latar belakang. Audio dialihkan ke PC tanpa meminta izin mikrofon. Ketuk **Hentikan mirror** di aplikasi atau notifikasi jika tersedia. Matikan **Langsung buka izin Android** untuk selalu meninjau permintaan di aplikasi. Akses debugging PC dapat dicabut secara terpisah di Opsi pengembang.

Jika ADB tidak tersedia, buka Hibiki Link di HP dan periksa nama PC. Untuk sesi pertama dengan izin Android, pilih **Bagikan layar** bila diminta lalu setujui permintaan Android. Hibiki meminta seluruh layar untuk semua mode. PC dapat melihat notifikasi dan informasi pribadi. Konten yang dilindungi Android dapat tampil hitam.

Setelah mirror berhasil, permintaan berikutnya dari PC yang sama langsung membuka dialog izin Android saat Hibiki Link ada di depan. Jika aplikasi di latar belakang, buka Hibiki Link di HP. Android tetap meminta konfirmasi untuk setiap sesi baru. **Lupakan** menghapus preferensi ini bersama data PC.

Di Android 10+, **Sertakan audio HP** aktif secara default jika PC mendukung audio, termasuk untuk PC yang pernah memakai mirror versi lama. Matikan sebelum memilih **Bagikan layar** jika hanya ingin berbagi video. Hibiki Link mengingat pilihan ini per PC untuk Wi-Fi dan USB.

Pada jalur MediaProjection, Android meminta izin mikrofon karena API audio internal memerlukan `RECORD_AUDIO`. Hibiki Link hanya mengambil audio pemutaran lewat proyeksi layar. Jika izin ditolak dan layar tetap dibagikan, audio akan dimatikan untuk PC ini. Untuk mengaktifkannya kembali, buka **Pengaturan → Privasi & Mirror → Sertakan audio HP** saat PC terhubung.

Suara aplikasi lain dalam profil yang sama juga bisa terdengar. Panggilan dan aplikasi yang melarang capture tidak ikut terdengar. Tombol speaker di PC hanya mengatur pemutaran di PC.

Saat audio tersambung, Hibiki Link membisukan media HP tanpa mengubah angka volumenya. Tekan volume naik di HP jika ingin mendengar suara di kedua perangkat. Saat mirror berakhir atau koneksi terputus, Hibiki Link hanya membatalkan mute yang dibuatnya sendiri. Jika HP sudah senyap sejak awal, status itu tetap dipertahankan. Pada perangkat dengan volume tetap atau kebijakan yang membatasi perubahan volume, suara masih bisa terdengar di HP.

Pilih **Tolak** untuk membatalkan. Saat aktif, ketuk **Hentikan mirror** di aplikasi atau di notifikasi layanan capture. Mematikan layar HP juga menghentikan capture. Setelah Wi-Fi pulih, mirror tidak dimulai otomatis.

## Kendali dari PC

Jika PC memilih **Mirror + Remote Control**, kartu mirror menampilkan **PC meminta kendali HP** setelah layar dibagikan. Periksa nama PC lalu pilih **Izinkan kendali**. Dengan ADB, sentuhan dan tombol memakai scrcpy. Jika Android menolak input ADB, Hibiki beralih ke Aksesibilitas. Jika diminta, pilih **Buka Aksesibilitas**, aktifkan **Kendali Hibiki Link**, lalu kembali dan setujui kendali. Pada APK yang dipasang langsung, Android 13+ dapat menandai layanan ini sebagai setelan terbatas. Buka **Info aplikasi → ⋮ → Izinkan setelan terbatas** lalu coba lagi.

Pada Android 13+ dengan Aksesibilitas aktif saat persetujuan, PC juga dapat mengetik ke kolom aktif selama kendali disetujui. Hibiki Link memakai InputMethod dari layanan Aksesibilitas tanpa mengganti keyboard bawaan atau membaca isi kolom. Kolom yang ditandai sebagai sandi di Android ditolak. Pada Android lebih lama, gestur dan tombol navigasi tetap tersedia. Dalam mode kendali, Android hanya menawarkan berbagi seluruh layar. Pilih **Cabut kendali** untuk kembali ke mode pantau atau **Hentikan mirror** untuk mengakhiri keduanya. Setiap mirror baru meminta persetujuan kendali lagi.

## Uji lintas aplikasi

Gunakan emulator Android Studio sementara yang bersih. Jalankan perintah pertama di `desktop/src-tauri`. Setelah berkas QR muncul, jalankan perintah kedua di `mobile` dalam waktu 120 detik. Ganti ID emulator sesuai `flutter devices`.

```sh
cargo test emulator_pairing -- --ignored
flutter test -d emulator-5582 --dart-define-from-file=../desktop/src-tauri/target/emulator-qr.json integration_test/wifi_test.dart
```

Server uji memakai identitas sementara di loopback dan menyetujui permintaan uji secara otomatis. Emulator membaca gambar QR dengan library pemindai Android. Uji memeriksa penolakan fingerprint salah, pairing, koneksi ulang, pencabutan dan penolakan QR lama. Bangun ulang APK aplikasi setelah menjalankan tes integrasi.

Untuk menguji notifikasi, jalankan server uji dengan `$env:HIBIKI_TEST_NOTIFICATIONS = '1'` lalu perintah Flutter yang sama. Berkas `target/notification-checkpoint.txt` mencatat tahap yang sudah selesai. Jalankan setiap perintah saat berkas berisi angka di komentarnya. Tahap 6 sampai 10 memerlukan emulator Android 15+ dengan Google Messages sebagai aplikasi SMS.

```sh
# start, setelah aplikasi terpasang
adb shell cmd notification allow_listener dev.gunzho.hibiki/dev.gunzho.hibiki.PhoneNotifications
# 1, 2, lalu 3
adb shell cmd notification post -t Uji chat HibikiFirst
adb shell cmd notification post -t Uji chat HibikiEdited
adb shell cmd notification post -t Uji chat "'OTP 123456'"
# 4, notifikasi yang masuk selama HP tanpa jaringan
adb shell cmd connectivity airplane-mode enable
adb shell cmd notification post -t Uji missed HibikiMissed
adb shell cmd connectivity airplane-mode disable
# 6 lalu 7, pesan chat berteks sama saat isi disembunyikan
adb emu sms send 5551234 HibikiChat
adb emu sms send 5551234 HibikiChat
# 8, pesan yang isinya disamarkan oleh Android
adb emu sms send 5555678 "Your verification code is 123456"
# 9, putus sekali lagi tanpa notifikasi baru
adb shell cmd connectivity airplane-mode enable
sleep 5
adb shell cmd connectivity airplane-mode disable
# 10, pesan chat selama HP tanpa jaringan. Mode pesawat juga menahan SMS.
adb shell "svc wifi disable; svc data disable"
sleep 3
adb emu sms send 5551234 HibikiChat
sleep 4
adb shell "svc wifi enable; svc data enable"
# 11
adb shell cmd notification disallow_listener dev.gunzho.hibiki/dev.gunzho.hibiki.PhoneNotifications
```

Untuk menguji relay, tambahkan `$env:HIBIKI_TEST_RELAY = '1'`. Server uji menjalankan relay sendiri di port 8787. Dua detik setelah pairing, port Wi-Fi ditutup dan semua sesi berikutnya harus lewat relay, termasuk pencabutan akses. Bisa digabung dengan uji notifikasi. Emulator memakai `ws://10.0.2.2:8787`, yang hanya diizinkan di build debug.

Untuk menguji video, bangun frontend desktop dengan `npm.cmd run build` di `desktop`. Jalankan server uji dari `desktop/src-tauri` seperti di bawah ini, lalu jalankan perintah Flutter yang sama. Sesuaikan IP dengan adaptor Windows. Emulator mengakses WSS lewat alias loopback 10.0.2.2, sedangkan WebRTC memakai IP adaptor Windows yang dapat dijangkau emulator.

```powershell
$env:HIBIKI_TEST_MIRROR = '1'
$env:HIBIKI_TEST_ICE_IP = '192.168.1.8'
cargo test --features custom-protocol emulator_pairing -- --ignored --nocapture
```

Untuk menguji scrcpy, atur juga `$env:HIBIKI_TEST_ADB = '1'` sebelum menjalankan server uji. Gunakan emulator Android 11+ yang layarnya terbuka. Tes mengharapkan audio PCM dan video tanpa memberikan izin MediaProjection. Tanpa variabel ini, setujui berbagi seluruh layar di emulator kosong. Uji memeriksa frame yang didekode WebView2, perubahan kualitas ke 480p, dan penghentian mirror tanpa memutus WSS. Untuk uji rotasi dan penghentian oleh Android, atur juga `$env:HIBIKI_TEST_ROTATION = '1'` dan ikuti petunjuk rotasi serta pemadaman layar di terminal Rust. Variabel ini hanya digunakan pada build pengujian.

Untuk memaksa jalur ADB jaringan pada emulator yang juga muncul sebagai perangkat kabel, tambahkan `$env:HIBIKI_TEST_ADB_NETWORK = '1'` dan pastikan emulator memiliki koneksi ADB TCP. Tes memeriksa label ADB Wi-Fi dan penerimaan sampel PCM di WebView2. Hapus kedua variabel ADB sebelum menguji MediaProjection.

Untuk menguji audio MediaProjection, atur juga `$env:HIBIKI_TEST_AUDIO = '1'` dan putar nada uji melalui pemutar media yang mengizinkan capture di emulator Android 10+. Izinkan akses audio saat diminta. Sebelum memutar nada, periksa bagian `STREAM_MUSIC` pada `adb shell dumpsys audio`. Untuk volume awal di atas nol, pastikan `Muted: true` saat tersambung dan WebView2 menerima sinyal Opus dengan energi di atas nol. Uji tombol speaker di PC. Setelah mirror berhenti, pastikan status mute dan indeks volume HP kembali seperti semula. Ulangi dengan media HP yang sudah senyap, lalu dengan perubahan volume manual selama mirror.

Untuk menguji jalur kabel USB, atur juga `$env:HIBIKI_TEST_USB = '1'`. Server uji memasang ADB reverse ke emulator dan mengharapkan sesi lewat USB, lalu menjalankan pemeriksaan video, audio PCM dan kendali yang sama dengan Wi-Fi. `HIBIKI_TEST_ICE_IP` tidak diperlukan. Logika ADB reverse, yaitu kedua port atau tidak sama sekali dan tidak menimpa pemetaan alat lain, diuji terpisah di `desktop/src-tauri` dengan perangkat apa pun di ADB:

```powershell
$env:HIBIKI_TEST_SERIAL = 'emulator-5582'
cargo test reverse_takes -- --ignored
```

Untuk menguji penolakan izin, jalankan ulang tanpa `HIBIKI_TEST_AUDIO` dan tambahkan `--dart-define=AUDIO_DENIED_TEST=true` pada perintah Flutter. Tolak izin audio lalu setujui layar. Tes mengharapkan video tetap aktif tanpa track audio.

Untuk menguji kendali, atur juga `$env:HIBIKI_TEST_CONTROL = '1'`. Setelah dialog berbagi layar disetujui, aktifkan layanan dengan perintah di bawah ini. Gunakan emulator Android 13+ untuk memeriksa posisi ketukan, gerakan geser, tombol Back, pengetikan Unicode, pengeditan dan perubahan fokus ke kolom sandi. Jalankan `adb` setelah dialog tertutup karena `uiautomator` menonaktifkan sementara layanan Accessibility. Pada emulator kosong, hapus setelan uji segera setelah mirror berhenti agar status Aksesibilitas kembali seperti semula sebelum Flutter menyelesaikan tes.

```sh
adb shell settings put secure enabled_accessibility_services dev.gunzho.hibiki/dev.gunzho.hibiki.RemoteControl
# Hanya pada emulator kosong yang awalnya tidak memiliki layanan aktif, setelah mirror berhenti
adb shell settings delete secure enabled_accessibility_services
```
