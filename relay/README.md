# Relay Hibiki Link

Relay mempertemukan HP dan PC yang berada di jaringan berbeda. Keduanya menghubungi relay, lalu relay meneruskan byte di antara mereka. Sesi TLS dua arah dari HP ke PC berjalan utuh di dalamnya, jadi relay tidak bisa membaca atau memalsukan notifikasi. Relay tetap mengetahui alamat IP, waktu, dan ukuran data. Tidak ada akun. Lihat [kontrak protokol](../docs/04-protokol-bersama.md#jalur-relay).

Relay tidak menyimpan apa pun ke disk. Setelah dimulai ulang, PC membuka ruangnya lagi secara otomatis.

## Menjalankan

Siapkan Rust stable. Dari folder `relay/`, jalankan

```sh
cargo run --release
```

Relay mendengarkan `127.0.0.1:8787`. Untuk alamat lain, atur `HIBIKI_RELAY_LISTEN`, misalnya `0.0.0.0:8787`.

Relay sendiri tidak memakai TLS. Letakkan penyedia TLS di depannya, karena aplikasi rilis hanya menerima alamat `wss://`. Jangan membuka port 8787 langsung ke internet.

## Memasang di server Linux

Contoh untuk satu container Debian atau Ubuntu, misalnya LXC di Proxmox. Buka hanya relay ini ke internet, bukan halaman admin server.

1. Bangun program dan salin ke `/usr/local/bin`.

   ```sh
   cargo build --release --locked
   sudo install -m 755 target/release/hibiki-relay /usr/local/bin/
   ```

2. Salin [hibiki-relay.service](hibiki-relay.service) ke `/etc/systemd/system/`, lalu jalankan.

   ```sh
   sudo systemctl daemon-reload
   sudo systemctl enable --now hibiki-relay
   ```

3. Beri alamat publik dengan TLS. Pilih salah satu.

   | Cara | Syarat | Tujuan yang diisi |
   |---|---|---|
   | [Cloudflare Tunnel](https://developers.cloudflare.com/tunnel/) | Domain yang terhubung ke Cloudflare | `http://127.0.0.1:8787` |
   | [Tailscale Funnel](https://tailscale.com/docs/features/tailscale-funnel) | Akun Tailscale di server | `tailscale funnel --bg 8787` |
   | Reverse proxy seperti Caddy | IP publik dan port 443 terbuka | `reverse_proxy 127.0.0.1:8787` |

4. Di Windows, buka **Pengaturan → Koneksi Beda Jaringan**, isi alamatnya, lalu pilih **Simpan**. Setelah status menjadi **Terhubung ke relay**, sambungkan HP sekali lewat Wi-Fi yang sama atau kabel USB.

## Batas

Relay menerima 512 koneksi, 64 ruang, 64 HP per ruang, dan 4 HP yang menunggu di satu ruang. Siapa pun yang mengetahui alamatnya bisa membuka ruang sendiri dan memakai bandwidth server, tetapi tidak bisa masuk ke ruang orang lain. Jangan sebarkan alamatnya.

## Pemeriksaan

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```
