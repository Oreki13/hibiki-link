---
name: "Sambung"
description: "Sistem desain gelap yang ringkas dan teknis untuk aplikasi penghubung Android dan Desktop via Wi-Fi lokal atau kabel USB."
---

## Overview

Sambung dirancang sebagai utilitas harian yang tenang, jelas, dan dapat dipercaya untuk menghubungkan HP Android dengan komputer desktop. Antarmuka menggunakan mode gelap dengan latar arang hangat untuk mengurangi silau saat berjalan di latar belakang desktop maupun saat mengatur izin di HP. Gaya visualnya memadukan **Minimalism** dan struktur **Corporate / Modern** yang lugas: tanpa dekorasi berlebihan, tanpa efek neon, dan menonjolkan status koneksi serta isi notifikasi secara langsung.

## Colors

Palet warna menggunakan permukaan arang hangat (`#141311`) sebagai dasar agar teks terang tetap nyaman dibaca tanpa efek halasi. Hijau zamrud (`#5AF0B3` / `#34D399`) menandakan koneksi aktif dan aksi utama, sedangkan kuning amber (`#FFD16D`) dipakai khusus untuk status kabel USB, peringatan izin, atau kondisi menunggu tindakan pengguna.

- **Primary:** Menandai status terhubung, tombol aksi utama seperti mulai mirror atau pindai QR, serta elemen aktif.
- **Tertiary (Amber):** Menandai jalur kabel USB, izin yang belum aktif, atau status menunggu.
- **Surface Tiers:** Membedakan panel navigasi, kartu perangkat, dan baris notifikasi lewat tingkat kecerahan arang yang halus.

```yaml
colors:
  primary: "#5AF0B3"
  on-primary: "#003825"
  primary-container: "#34D399"
  on-primary-container: "#00563B"
  secondary: "#9DD2B6"
  on-secondary: "#003825"
  secondary-container: "#1C503A"
  on-secondary-container: "#8CC1A5"
  tertiary: "#FFD16D"
  on-tertiary: "#402D00"
  tertiary-container: "#ECB210"
  on-tertiary-container: "#614700"
  error: "#FFB4AB"
  on-error: "#690005"
  error-container: "#93000A"
  on-error-container: "#FFDAD6"
  background: "#141311"
  on-background: "#E6E2DE"
  surface: "#141311"
  surface-dim: "#141311"
  surface-bright: "#3B3936"
  surface-container-lowest: "#0F0E0C"
  surface-container-low: "#1D1B19"
  surface-container: "#211F1D"
  surface-container-high: "#2B2A27"
  surface-container-highest: "#363432"
  on-surface: "#E6E2DE"
  surface-variant: "#3C4A42"
  on-surface-variant: "#BBCAC0"
  outline: "#85948B"
  outline-variant: "#3C4A42"
  inverse-surface: "#E6E2DE"
  inverse-on-surface: "#32302E"
  inverse-primary: "#006C4B"
```

## Typography

Sistem tipografi memadukan **Outfit** untuk judul yang geometris dan tegas, **DM Sans** untuk teks antarmuka dan isi notifikasi yang mudah dipindai, serta **Fira Code** untuk data teknis seperti kode verifikasi, alamat IP lokal, dan angka latensi.

```yaml
typography:
  display-lg:
    fontFamily: "Outfit"
    fontSize: 36px
    fontWeight: 600
    lineHeight: 42px
    letterSpacing: -0.5px
  display-lg-mobile:
    fontFamily: "Outfit"
    fontSize: 28px
    fontWeight: 600
    lineHeight: 34px
    letterSpacing: -0.25px
  headline-lg:
    fontFamily: "Outfit"
    fontSize: 24px
    fontWeight: 600
    lineHeight: 30px
    letterSpacing: -0.2px
  headline-md:
    fontFamily: "Outfit"
    fontSize: 18px
    fontWeight: 600
    lineHeight: 24px
    letterSpacing: 0px
  title-md:
    fontFamily: "Outfit"
    fontSize: 16px
    fontWeight: 500
    lineHeight: 22px
    letterSpacing: 0px
  body-lg:
    fontFamily: "DM Sans"
    fontSize: 15px
    fontWeight: 400
    lineHeight: 22px
    letterSpacing: 0px
  body-md:
    fontFamily: "DM Sans"
    fontSize: 14px
    fontWeight: 400
    lineHeight: 20px
    letterSpacing: 0px
  body-sm:
    fontFamily: "DM Sans"
    fontSize: 12px
    fontWeight: 400
    lineHeight: 18px
    letterSpacing: 0px
  label-lg:
    fontFamily: "DM Sans"
    fontSize: 14px
    fontWeight: 500
    lineHeight: 20px
    letterSpacing: 0px
  label-sm:
    fontFamily: "DM Sans"
    fontSize: 12px
    fontWeight: 500
    lineHeight: 16px
    letterSpacing: 0.2px
  mono-md:
    fontFamily: "Fira Code"
    fontSize: 13px
    fontWeight: 500
    lineHeight: 18px
    letterSpacing: 0px
```

## Layout & Spacing

Desktop menggunakan tata letak **2-kolom tetap** (sidebar status perangkat dan transport di kiri selebar `300px`, area utama daftar notifikasi dan kontrol cepat di kanan) agar status koneksi selalu terlihat tanpa membuka tab lain. Mobile menggunakan **grid 1-kolom fleksibel** dengan padding samping `16px` dan jarak antar kartu `12px` hingga `16px` berbasis kelipatan `4px`.

```yaml
spacing:
  gutter-xs: 4px
  gutter-sm: 8px
  gutter-md: 16px
  gutter-lg: 24px
  gutter-xl: 32px
  section: 40px
  page-margin: 24px
```

## Elevation & Depth

Hierarki visual dibangun melalui **Tonal Layers** dan **Low-contrast Outlines** (`1px` solid `outline-variant`) tanpa bayangan (drop shadow). Lapisan dasar menggunakan `surface` (`#141311`), sidebar dan kartu utama menggunakan `surface-container-low` (`#1D1B19`), sedangkan elemen interaktif yang ditinggikan atau hover menggunakan `surface-container` (`#211F1D`) dan `surface-container-high` (`#2B2A27`).

## Shapes

Bentuk elemen menggunakan sudut tajam-teknikal yang rapi: `6px` untuk kartu dan panel kontainer, `4px` untuk tombol, input, dan chip aksi, serta `9999px` hanya untuk indikator titik status dan badge kecil.

```yaml
rounded:
  sm: 4px
  DEFAULT: 6px
  md: 6px
  lg: 8px
  xl: 12px
  full: 9999px
```

## Motion & Micro-interaction

Transisi bersifat cepat dan fungsional tanpa animasi dekoratif yang berulang. Perubahan status hover dan fokus selesai dalam `100ms`, sedangkan panel atau laci masuk dalam `200ms`.

```yaml
motion:
  state-change:
    duration: 100ms
    delay: 0ms
    timingFunction: ease-out
  surface-enter:
    duration: 200ms
    delay: 0ms
    timingFunction: cubic-bezier(0.2, 0, 0, 1)
  surface-exit:
    duration: 150ms
    delay: 0ms
    timingFunction: cubic-bezier(0.3, 0, 1, 1)
```

## Voice & Content Strategy

- **Nada bicara:** Ramah, jujur, dan jelas untuk pengguna non-teknis. Jelaskan *mengapa* sebuah izin dibutuhkan (misalnya "Agar notifikasi HP bisa muncul di komputer") tanpa istilah teknis yang membingungkan.
- **Kapitalisasi:** Gunakan *sentence case* untuk semua judul, tombol, label, dan menu.
- **Label tombol:** Gunakan kata kerja yang langsung menjelaskan hasil (contoh: `Buka Mirror`, `Aktifkan Izin`, `Putuskan Koneksi`), bukan `OK` atau `Lanjut`.
- **Format angka & waktu:** Gunakan angka tabular (`tabular-nums`) untuk latensi (`12 ms`), FPS (`30 fps`), dan waktu notifikasi (`14:22`).

## Components

Component implementations live as individual HTML sticker sheet files in
`components/`. Each file contains the canonical, styled HTML components with
`<!-- COMPONENT: name -->` comment markers. Read each file before use.

- **Badge** → `@components/badge.html` — `badge-numeric`, `badge-dot`
- **Button** → `@components/button.html` — `button-primary`, `button-icon`, `button-with-icon`
- **Card** → `@components/card.html` — `card-elevated`, `card-action`, `card-interactive`, `card-interactive-2`
- **Typography** → `@components/typography.html` — `typography-display`, `typography-body`, `typography-label`
