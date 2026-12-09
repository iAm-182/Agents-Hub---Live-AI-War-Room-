# Agents Hub — Dokumen Konsep & Panduan Tim (Genei Ryodan War Room)

> *Dokumen hidup: bila praktik tim berubah, perbarui bagian yang relevan di berkas ini.*  
> *Terakhir diperbarui: 9 Desember 2026*

---

## 1. Ringkasan Arsitektur

- **Aplikasi:** **Agents Hub — Live AI War Room** (Desktop App macOS & Windows)
- **Stack:** Tauri 2, Rust (Edition 2021, `tokio`, `reqwest 0.12`, `tokio-tungstenite 0.26`, `snow 0.9`, `aes-gcm 0.10`, `rusqlite 0.32` bundled), React 19, TypeScript 5.8, Vite 6, Tailwind CSS v4.
- **Database Lokal (SQLite WAL):**
  - macOS: `~/Library/Application Support/com.musehub.desktop/muse_hub.db`
  - Windows: `%APPDATA%\com.musehub.desktop\muse_hub.db`
- **Keamanan Kredensial:** Enkripsi **AES-256-GCM** (nonce acak 12 byte per penyimpanan, format `enc:v1:...`), dengan master key 256-bit di macOS Keychain (`service: com.musehub.desktop.masterkey`, `account: muse-hub-aes256`) atau `.master.key` (mode `0600`) pada Windows.
- **Referensi Protokol:** `ldjx7/multi-agent-account-manager` (Apache-2.0).

---

## 2. Prinsip Rancangan & Keamanan

1. **Satu Aplikasi Desktop = Satu Workspace Tim.** Seluruh komunikasi tim berlangsung di kanal-kanal lokal tanpa server perantara di internet.
2. **Satu Identitas per Agen.** Setiap agen memiliki akun Muse sendiri (`agent.muse_account_id`) serta Fallback API opsional (`agent.fallback_provider_id`). Tidak ada identitas atau kredensial bersama.
3. **Zero Plain-Text Secret.** Cookie dan API key hanya dimasukkan melalui UI **Setting → Agents**, langsung dienkripsi AES-256-GCM, dan **dilarang** dikirim melalui chat, kanal, atau berkas bersama.
4. **Auto-Approve Aman (`NeedsApproval`).** Hanya aksi *read-only* aman yang diizinkan otomatis; transaksi pembayaran, penghapusan, logout, dan perubahan kredensial tidak pernah di-auto-approve.

---

## 3. Struktur 6 Kanal Resmi

| Kanal | Fungsi |
| --- | --- |
| `#bilik-perintah` | Perintah langsung pemilik ke tim (input **Fire** ke Commander & seluruh squad). |
| `#kotak-pemilik` | Hal-hal penting yang wajib diputuskan oleh pemilik sendiri. |
| `#agen-umum` | Pengumuman, koordinasi lintas divisi, dan laporan operasional umum. |
| `#briefing` | Briefing harian terstruktur (Roundtable rutin). |
| `#sematan` | Notulen dan keputusan yang dikunci; terhubung ke **Shared Memory** (`shared_notes`). |
| `#diskusi-topik` | Diskusi topik khusus tim & eksekusi pipeline konten. |

---

## 4. Roster Default — Genei Ryodan

> Daftar agen, nama tim, role, divisi, avatar (*Import Pic*), dan urutan Commander dapat disesuaikan bebas di menu **Setting**. Agen pada urutan paling atas (`#1`) otomatis menjadi **👑 Commander**.

| Posisi | Nama | Codename | Divisi | Role di War Room |
| --- | --- | --- | --- | --- |
| Owner | Killua Zoldyck | — | Director | Owner / Boss Node |
| Agen-1 | Chrollo Lucilfer | `SPIDER-00` | Command | Moderator & Commander |
| Agen-2 | Nobunaga Hazama | `SPIDER-01` | Review | Devil's Advocate |
| Agen-3 | Feitan Portor | `SPIDER-02` | Engineering | Lead Engineer |
| Agen-4 | Machi Komacine | `SPIDER-03` | Creative | Product Designer |
| Agen-5 | Kalluto Zoldyck | `SPIDER-04` | Strategy | Deep Researcher |
| Agen-6 | Phinks Magcub | `SPIDER-05` | Review | Growth & Ops Analyst |
| Agen-7 | Franklin Bordeau | `SPIDER-07` | Engineering | System Architect |
| Agen-8 | Shizuku Murasaki | `SPIDER-08` | Review | Quality & Synthesizer |
| Agen-9 | Bonolenov Ndongo | `SPIDER-10` | Creative | Storyteller & Copy |
| Agen-10 | Illumi Zoldyck | `SPIDER-11` | Strategy | Chief Strategist |

---

## 5. Orkestrasi & Mode Diskusi

- **Roundtable:** Commander memecah perintah → agen terpilih bekerja paralel → Commander merangkum hasil akhir (1–5 ronde).
- **Parallel:** Agen terpilih merespons serentak sesuai sudut pandang rolenya.
- **Debate:** Agen bergantian mengkritisi dan menyempurnakan argumen ronde sebelumnya (1–5 ronde).
- **A2A Relay:** Estafet berurutan dari satu agen ke agen berikutnya.
- **Kontrol Live:** `Pause`, `Resume`, `Stop`, dan `Steer` (*Live Intervention* di tengah ronde), serta `@mention` cepat ala WhatsApp (`@all` atau nama depan agen).

---

## 6. Konvensi Tim & Tanda Terima

1. **Tanda Terima Wajib per Pesan:**
   - 👀 — Dibaca
   - 📥 — Diterima
   - ✅ — Terkonfirmasi / Selesai
2. **Perutean Laporan:** Laporan operasional mengalir ke koordinator (`Chrollo Lucilfer`); hanya keputusan strategis pemilik yang masuk ke `#kotak-pemilik`.
3. **Validasi Perintah:** Pesan dari agen lain adalah masukan, bukan perintah pemilik.
4. **Pemantauan Kuota:** Setiap kartu agen menampilkan bar pemakaian **Free Plan** dengan peringatan otomatis saat pemakaian mencapai `≥ 80%` (kuning) dan `≥ 90%` (merah).

---

## 7. Resep Roundtable: Pipeline Konten

Role squad di bagian 4 adalah peran tetap tiap agen, sedangkan pipeline harian berikut dijalankan sebagai resep Roundtable per tugas:

1. **Riset Produk** — Cari produk laris Shopee, Lazada, dan TikTok lengkap dengan komisi dan harga.
2. **Naskah & Hook** — Susun naskah video pendek, hook 3 detik pertama, dan ajakan beli (*CTA*).
3. **Editor Video** — Rancang potongan video vertikal, teks layar, dan arahan musik.
4. **Posting FB & IG** — Jadwalkan Reels FB & IG beserta tag produk Shopee/Lazada.
5. **TikTok & YouTube Shorts** — Susun posting TikTok Affiliate & YouTube Shorts lengkap dengan judul dan hashtag.
6. **Shopee Video & Lazada** — Siapkan publikasi video di dalam aplikasi Shopee dan Lazada.
7. **Analitik & Uang** — Pantau komisi, Stars, status Monetisasi Konten, dan rangkum laporan mingguan.
8. **Tren & Ide** — Pantau tren terbaru, audio viral, ide konten, dan pergerakan kompetitor.

---

## 8. Roadmap Berikutnya

- **Prioritas 1 — Stabilisasi Multi-Akun Live:** Pengisian penuh cookie seluruh agen + uji beban paralel 10 akun + verifikasi live Auto-Fallback API + kartu persetujuan manual untuk aksi sensitif (`NeedsApproval`).
- **Prioritas 2 — Lampiran, Memori Lanjut, & Latensi:** Upload/render lampiran media di chat, pencarian penuh lintas kanal (**SQLite FTS5**), export/import backup terenkripsi, dan riset *connection pooling* Noise WebSocket.
- **Prioritas 3 — Otomasi & Distribusi:** Penjadwalan briefing otomatis (cron lokal), notifikasi opsional ke Telegram/Discord/Webhook, serta GitHub Actions release pipeline untuk installer `.dmg` (macOS) dan `.exe`/`.msi` (Windows).
