<div align="center">

<img src="./public/logo.png" alt="Agents Hub Logo" width="112" />

# Agents Hub — Live AI War Room

**Desktop multi-agent AI command center built with Tauri 2, Rust, React 19, and local SQLite.**  
Orkestrasi diskusi tim AI multi-agen secara paralel dan real-time melalui protokol native **Meta Muse** (cookie + Noise WebSocket + Protobuf) dengan **Auto-Fallback API** (Gemini, Claude/OpenRouter, OpenAI-compatible, DeepSeek, Ollama) — ringan, cepat, dan 100% lokal di perangkatmu.

![Platform](https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-0ea5e9?style=flat-square)
![Tauri](https://img.shields.io/badge/Tauri-2.x-24c8db?style=flat-square&logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Backend-Rust%202021-f97316?style=flat-square&logo=rust&logoColor=white)
![React](https://img.shields.io/badge/Frontend-React%2019%20%2B%20TS-38bdf8?style=flat-square&logo=react&logoColor=white)
![Storage](https://img.shields.io/badge/Storage-SQLite%20WAL%20%2B%20AES--256--GCM-10b981?style=flat-square)

</div>

---

## Ringkasan

**Agents Hub** mengubah kumpulan akun AI independen menjadi satu **War Room visual interaktif** bergaya *command center* di desktop:

- **1 Agen = 1 Identitas & Kredensial Sendiri** — tidak berbagi akun, dilengkapi isolasi cookie Muse, proxy opsional per akun (HTTP/SOCKS5), dan fallback provider masing-masing.
- **Orkestrasi Real-Time di Rust** — menjalankan diskusi **Roundtable**, **Parallel**, **Debate**, dan **A2A Relay** dengan kontrol paralelisme, jeda *stagger*, *live intervention* (`Pause / Resume / Stop / Steer`), serta *streaming* respons langsung ke UI.
- **Ringan & Lokal Sepenuhnya** — tanpa server eksternal atau biaya database cloud. Semua riwayat, memori bersama (*Shared Memory*), dan kredensial terenkripsi disimpan di **SQLite WAL** lokal + kunci **AES-256-GCM** di Keychain sistem (`< 1% CPU` & `~32 MB RAM` saat *idle*).

---

## Fitur Utama

### 1. Interactive War Room Canvas
- **Hierarki Visual Real-Time:** Owner/Director → Commander → Division Hubs → Agent Cards dengan ukuran kartu seragam (1 baris nama utuh), badge level (`Lv.X`), sumber provider (`Muse`, `Gemini`, `Claude`, `OpenAI`, `DeepSeek`, `OpenRouter`, `Ollama`), dan bar pemakaian kuota **Free Plan** (peringatan otomatis kuning `≥ 80%` & merah `≥ 90%`).
- **Auto-Fit & Pinch-to-Zoom:** Posisi awal otomatis menyesuaikan seluruh peta agen di tengah layar, mendukung *pinch-to-zoom* trackpad dan tombol **Reset / Refresh / Open Discussion** yang selalu menempel di kanan atas.
- **Fire Strike & Multi-Color Neon VFX:** Menekan tombol **Fire** memicu serangan energi dari Owner ke Commander (`⚡ ドン! COMMAND HIT`) dan menyalakan jalur koneksi neon warna-warni ke seluruh divisi & agen yang terlibat (hanya aktif saat diskusi berlangsung, 0% beban saat *idle*).
- **Pinned Squad Dock:** Deretan avatar seluruh agen di kiri bawah yang tetap terlihat saat di-scroll, lengkap dengan *hover popup* nama/role dan klik cepat untuk `@mention`.

### 2. Discussion Drawer & Shared Memory
- **Multi-Channel Workspace:** 6 kanal bawaan (`#bilik-perintah`, `#kotak-pemilik`, `#agen-umum`, `#briefing`, `#sematan`, `#diskusi-topik`) + buat kanal kustom kapan saja.
- **4 Mode Diskusi:**
  | Mode | Cara Kerja |
  | --- | --- |
  | **Roundtable** | Commander memecah tugas → agen bekerja paralel sesuai role → Commander merangkum hasil akhir (1–5 ronde). |
  | **Parallel** | Semua agen terpilih menjawab serentak dari sudut pandang rolenya masing-masing. |
  | **Debate** | Agen berbicara bergantian untuk mengkritisi, menguji kelemahan, dan melengkapi argumen sebelumnya (1–5 ronde). |
  | **A2A Relay** | Estafet berurutan — keluaran agen pertama otomatis diteruskan menjadi input agen berikutnya. |
- **WhatsApp-Style `@Mention`:** Ketik `@` di kotak chat untuk memunculkan daftar pilih cepat (`@all` atau nama agen) dengan navigasi panah + `Enter`.
- **Tanda Terima Pesan:** Penanda status interaktif per pesan (`👀` Dibaca, `📥` Diterima, `✅` Terkonfirmasi/Selesai).
- **Shared Team Memory:** Simpan keputusan penting (atau klik *bookmark* pada pesan mana pun) agar otomatis disuntikkan ke konteks prompt seluruh agen pada ronde berikutnya.

### 3. Fleet Manager & Settings
- **Jumlah Agen Dinamis:** Tambah, edit, aktif/nonaktifkan, atau hapus agen (dengan konfirmasi) tanpa batas jumlah.
- **Drag-and-Drop Reorder & Auto-Commander:** Tarik kartu agen naik/turun untuk mengatur urutan; agen di posisi paling atas (`#1`) otomatis menjadi **👑 Commander**.
- **Custom Avatar (`Import Pic`):** Unggah gambar lokal untuk Owner dan setiap agen (otomatis di-resize rapi di sisi klien).
- **Manajemen Role & Divisi:** Tambah/hapus daftar Role dan Divisi kustom di tab **Settings** yang langsung tersedia di dropdown kustom seluruh aplikasi.
- **Koneksi Muse & Auto-Fallback API:**
  - Tempel cookie `muse.ai` (mendukung Netscape `cookies.txt`, JSON array, atau header `Cookie:` mentah), opsi proxy per akun, tombol **Test**, dan sinkronisasi kuota otomatis.
  - Konfigurasi **Fallback API** (Gemini Native, OpenRouter/Claude, OpenAI, DeepSeek, Ollama) yang mengambil alih otomatis ketika akun Muse terkena limit, kedaluwarsa, atau belum diisi cookie.
  - **Sandbox Demo Mode** untuk menguji alur diskusi & animasi tanpa memerlukan cookie atau API key.

---

## Arsitektur Sistem

```mermaid
flowchart TD
    UI["React 19 + Tailwind CSS v4 (WarRoomCanvas, DiscussionDrawer, FleetManager)"]
    IPC["Tauri 2 IPC Commands & warroom:event Stream"]
    ORCH["Rust Orchestrator (orchestrator.rs) — Roundtable / Parallel / Debate / Relay"]
    MUSE["Native Meta Muse Client (protocol_muse.rs) — GraphQL + Noise XX WS + Protobuf"]
    PROXY["Optional Per-Account Proxy Bridge (HTTP / SOCKS5)"]
    FB["Fallback LLM Client (providers.rs) — Gemini Native & OpenAI-Compatible SSE"]
    DB["Local SQLite WAL (storage.rs) — 7 Tables"]
    KEY["AES-256-GCM Crypto (crypto.rs) + macOS Keychain / .master.key"]

    UI <--> IPC
    IPC <--> ORCH
    ORCH --> MUSE
    MUSE -.-> PROXY
    ORCH --> FB
    ORCH <--> DB
    DB <--> KEY
```

### Penyimpanan & Keamanan Lokal

| Komponen | Lokasi / Mekanisme |
| --- | --- |
| **Database SQLite (WAL)** | macOS: `~/Library/Application Support/com.musehub.desktop/muse_hub.db`<br>Windows: `%APPDATA%\com.musehub.desktop\muse_hub.db` |
| **Tabel SQLite (7 Tabel)** | `muse_accounts`, `fallback_providers`, `agents`, `rooms`, `messages`, `shared_notes`, `settings` |
| **Enkripsi Kredensial** | **AES-256-GCM** dengan nonce acak 12 byte per penyimpanan (`enc:v1:...`) — tidak ada cookie atau API key *plain-text* di SQLite |
| **Master Key 256-bit** | macOS Keychain (`com.musehub.desktop.masterkey` / `muse-hub-aes256`) atau file `.master.key` (mode `0600`) sebagai fallback lintas OS |

---

## Struktur Proyek

```text
.
├── docs/
│   ├── CONCEPT.md                 # Dokumen konsep hidup & panduan operasional tim
│   └── killua-zoldyck.jpg         # Avatar referensi Owner/Director
├── public/
│   └── logo.png                   # Logo aplikasi Agents Hub
├── src/                           # Frontend React 19 + TypeScript + Tailwind v4
│   ├── App.tsx                    # State global, event listener Tauri, Fire Strike controller
│   ├── api.ts                     # Wrapper Tauri invoke & event subscription
│   ├── types.ts                   # Definisi tipe TypeScript
│   ├── styles.css                 # Styling War Room, GPU ECG wave, & anime VFX
│   └── components/
│       ├── TopMissionBar.tsx      # Status LIVE, telemetri, Round, ECG Pulse, & Setting
│       ├── WarRoomCanvas.tsx      # Kanvas org-chart, SVG neon lines, VFX, & Squad Dock
│       ├── DiscussionDrawer.tsx   # Drawer chat, @mention, mode, tanda terima, & Memory
│       ├── FleetManagerModal.tsx  # Pengelola Agents, Muse Cookie, Fallback API, & Settings
│       ├── CustomSelect.tsx       # Dropdown kustom seragam tanpa <select> native
│       ├── AgentAvatar.tsx        # Renderer avatar gambar/inisial
│       ├── ProviderBadge.tsx      # Lencana sumber provider (Muse, Gemini, Claude, dll.)
│       └── BottomTicker.tsx       # Live activity marquee di bagian bawah
└── src-tauri/                     # Backend Rust + Tauri 2
    ├── Cargo.toml
    ├── tauri.conf.json
    ├── icons/                     # Ikon macOS (.icns), Windows (.ico), & PNG
    └── src/
        ├── main.rs                # Entrypoint aplikasi desktop
        ├── lib.rs                 # Registrasi 21 Tauri IPC commands
        ├── orchestrator.rs        # Mesin diskusi 4 mode, concurrency, & auto-fallback
        ├── protocol_muse.rs       # Protokol native Meta Muse (GraphQL + Noise WS + Protobuf)
        ├── protocol_client.rs     # HTTP/TLS client builder & konfigurasi jaringan
        ├── proxy_bridge.rs        # Jembatan proxy HTTP/SOCKS5 per akun
        ├── providers.rs           # Streaming client OpenAI-compatible SSE & Gemini Native
        ├── storage.rs             # Skema SQLite WAL, migrasi, & CRUD
        └── crypto.rs              # Enkripsi AES-256-GCM & integrasi Keychain
```

---

## Cara Menjalankan (Development & Build)

### Prasyarat
- **Node.js** `>= 20` & **npm**
- **Rust Toolchain** (`rustup`, `cargo`, `rustc` stable)
- **macOS:** Xcode Command Line Tools (`xcode-select --install`)
- **Windows:** Microsoft C++ Build Tools + WebView2 Runtime

### 1. Install Dependensi
```bash
npm install
```

### 2. Jalankan Mode Development (Desktop App)
```bash
npm run tauri dev
```

### 3. Verifikasi TypeScript, Frontend Build, & Unit Test Rust
```bash
# Cek TypeScript & build Vite
npm run build

# Jalankan unit test backend Rust
cd src-tauri && cargo test --lib
```

### 4. Build Installer Produksi (`.dmg` / `.exe` / `.msi`)
```bash
npm run tauri build
```
Hasil installer berada di `src-tauri/target/release/bundle/`.

---

## Dokumentasi Lanjutan

- Lihat [docs/CONCEPT.md](./docs/CONCEPT.md) untuk panduan operasional tim **Genei Ryodan War Room**, struktur 6 kanal resmi, konvensi tanda terima, alur penyerahan kredensial yang aman, serta resep Roundtable pipeline konten.

---

## Atribusi & Catatan

- Adaptasi protokol native Meta Muse (GraphQL + Noise XX WebSocket + Protobuf) mengacu pada referensi terbuka [`ldjx7/multi-agent-account-manager`](https://github.com/ldjx7/multi-agent-account-manager) (lisensi Apache-2.0).
- Kredensial akun (`cookie` & `API key`) **tidak pernah** disimpan di dalam repositori ini; seluruh data rahasia hanya tersimpan secara lokal dan terenkripsi di perangkat masing-masing pengguna.
