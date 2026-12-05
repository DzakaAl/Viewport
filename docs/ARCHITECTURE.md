# Viewport: Phase 1, Riset & Arsitektur (Rust edition)

> Status: **disetujui dan diimplementasikan**. Lihat bagian "Catatan implementasi" di akhir untuk keputusan yang berubah saat dibangun.
> Keputusan pengguna: **host aplikasi ditulis dalam Rust**, dengan seluruh fitur tetap ada dan pemakaian RAM/CPU seoptimal mungkin.
> Lingkungan: Linux x86_64 (sesi **Wayland**), Node 24, RAM 16 GB, 12 core. Rust toolchain **belum terpasang**.

---

## 1. Analisis Kebutuhan

| Kebutuhan inti | Implikasi teknis |
|---|---|
| Rendering browser sungguhan dan interaktif | Setiap viewport harus berupa browser Chromium native, bukan screenshot atau iframe |
| Viewport independen | Satu request context (cookie, storage, cache) per viewport |
| Ukuran CSS ≠ ukuran visual | Emulasi device metrics terpisah dari ukuran jendela view |
| Fitur MCP lengkap (emulasi, DOM, CSS, a11y, console, network) | Wajib ada **Chrome DevTools Protocol (CDP)** |
| Hemat RAM/CPU | Satu runtime Chromium untuk semua, host native Rust, lifecycle agresif |

## 2. Keputusan Teknologi: Rust + CEF

### Kenapa bukan Tauri biasa
Tauri memakai webview sistem. Di Linux itu WebKitGTK, yang **tidak punya CDP** dan bukan Chromium, sehingga emulasi DPR, touch, user-agent, computed style, a11y, console, dan network tidak bisa dipenuhi. Karena syaratnya "semua fitur tetap ada", Tauri biasa gugur.

### Pilihan: Rust host + **CEF (Chromium Embedded Framework)** via crate `cef`
- Crate `cef` (repo `tauri-apps/cef-rs`, dikelola tim Tauri). Versi saat ini **158.0.0 → Chromium 158**, update 27 Nov 2026.
- CEF menanam Chromium **sungguhan** di aplikasi Rust, dengan engine yang sama di Linux, Windows, dan macOS.
- CDP tersedia **tanpa port** lewat `BrowserHost::send_dev_tools_message` dan `DevToolsMessageObserver`.
- Isolasi: setiap viewport mendapat `RequestContext` sendiri (in-memory secara default), setara Playwright BrowserContext.
- MCP: crate resmi **`rmcp` 3.12** (`modelcontextprotocol/rust-sdk`), dengan transport stdio dan Streamable HTTP.

### UI aplikasi
Tetap **React + TypeScript + Vite + Tailwind + Lucide** sesuai permintaan. UI ini dirender oleh **satu browser CEF "shell"** yang memuat aset dari custom scheme `app://`, jadi tidak ada server HTTP untuk UI. Semua logika berat (manajemen viewport, CDP, screenshot, diff, inspeksi, MCP, storage) berjalan di **Rust**. JavaScript hanya menggambar UI.

Komunikasi UI ↔ Rust memakai CEF process message (pola *message router* `window.viewport.invoke(cmd, payload)`), di-serialisasi JSON dan divalidasi serde di sisi Rust. Halaman yang diuji **tidak** mendapat binding ini sama sekali.

---

## 3. Mekanisme Rendering

- Jendela utama = jendela native, berisi browser **shell** (UI React) dan **N browser viewport** sebagai *child window* di atasnya.
- React merender placeholder `<div data-viewport-slot>`. `ResizeObserver` mengirim rect ke Rust, lalu Rust memindahkan child window viewport ke rect tersebut.
- **Skala visual:** `Emulation.setDeviceMetricsOverride({width, height, deviceScaleFactor, mobile, scale})`. Halaman tetap ber-layout pada ukuran CSS preset, sedangkan hasil render diperkecil sesuai slot. Zoom halaman tidak dipakai karena zoom mengubah CSS viewport.
- Touch, UA, dan orientasi diatur lewat CDP `Emulation.*` / `Network.setUserAgentOverride`.

### Isu Wayland (penting untuk mesin ini)
CEF windowed di Linux memakai **X11**, sehingga di Wayland ia berjalan lewat **XWayland**. Ini bekerja di GNOME dan KDE, tapi menjadi risiko utama. Ada dua mode yang akan diuji di spike:

| Mode | Cara kerja | Plus | Minus |
|---|---|---|---|
| **A. Windowed child (utama)** | Chromium menggambar langsung ke child window X11 | Input native, GPU penuh, CPU paling hemat | Wajib XWayland. Overlay UI tidak bisa menutupi view |
| **B. Off-screen rendering (cadangan)** | Chromium merender frame GPU (shared texture), Rust mengomposit, input diteruskan | Bekerja di Wayland murni, overlay UI bebas | CPU/GPU sedikit lebih tinggi, perlu kode input forwarding |

Keduanya tetap engine Chromium sungguhan yang interaktif (bukan screenshot statis). Mode A diprioritaskan.

---

## 4. Diagram Arsitektur

```
┌──────────────────────────── viewport (satu binary Rust) ────────────────────────────┐
│                                                                                      │
│  CEF browser "shell"  (React UI dari app://, tanpa akses sistem kecuali invoke())    │
│  ┌──────────┬─────────────────────────────────────────┬──────────────┐               │
│  │ Sidebar  │ grid placeholder slots                  │ Inspector /  │               │
│  │ Devices  │                                         │ AI Activity  │               │
│  └──────────┴──────────────────┬──────────────────────┴──────────────┘               │
│                                │ process message (JSON, serde-validated)             │
│  Rust core (tokio) ────────────▼─────────────────────────────────────────            │
│  ┌──────────────┐  ┌──────────────────┐   ┌────────────────────────────┐             │
│  │ command bus  │─▶│ ViewportManager  │──▶│ CEF Browser ×N (child win) │◀── input    │
│  └──────────────┘  │ lifecycle/layout │   │ RequestContext terisolasi  │   pengguna  │
│  ┌──────────────┐  └────────┬─────────┘   └──────────┬─────────────────┘             │
│  │ DevicePresets│  ┌────────▼─────────┐              │ send_dev_tools_message (CDP)  │
│  │ Workspace    │  │ CdpClient (per   │◀─────────────┘                               │
│  │ (rusqlite)   │  │ viewport, async) │                                              │
│  └──────────────┘  └────────┬─────────┘                                              │
│  ┌──────────────┐  ┌────────▼─────────┐   ┌────────────────────┐                     │
│  │ Screenshot + │  │ Inspection engine│   │ Activity log (event│──▶ shell UI         │
│  │ diff (image) │  │ overflow/layout  │   │ nyata)             │                     │
│  └──────────────┘  └──────────────────┘   └────────────────────┘                     │
│  ┌───────────────────────────────────────────────────────────┐                       │
│  │ Control API (axum) 127.0.0.1:<acak> + Bearer token        │                       │
│  │ + /mcp Streamable HTTP (rmcp)                             │                       │
│  └──────────────────────────▲────────────────────────────────┘                       │
└─────────────────────────────┼────────────────────────────────────────────────────────┘
                              │ port+token dari ~/.config/viewport/control.json (0600)
┌─────────────────────────────┴───────────────┐
│ `viewport mcp`: binary yang sama, mode stdio │◀── stdio ── Claude Code / Claude Desktop
│ (rmcp, ringan, tanpa CEF, ±5 MB RAM)         │
└──────────────────────────────────────────────┘
```

## 5. Komunikasi App ↔ MCP

- `claude mcp add viewport -- viewport mcp` → proses kecil (tanpa CEF) yang meneruskan panggilan tool ke Control API app.
- App menulis `{port, token, pid}` ke `control.json` (0600). Request dicek: token, Host = 127.0.0.1, dan request yang membawa `Origin` browser ditolak.
- App tidak berjalan → error `APP_NOT_RUNNING` yang jelas. Autostart opsional (`VIEWPORT_AUTOSTART=1`).
- Screenshot dikembalikan sebagai `{type:"image", data: base64 PNG}` dan di-downscale ≤ 1568px untuk model vision. File asli disimpan ke disk.
- Daftar tools MCP sama persis dengan spesifikasi (§9 brief). Semuanya diimplementasikan di Rust via CDP.

---

## 6. Strategi Hemat RAM & CPU

Pengecekan realitas: biaya terbesar ada di **renderer Chromium per viewport** (±60–150 MB per halaman, tergantung website), apa pun bahasa host-nya. Penghematan dari Rust berasal dari host yang kecil dan dari tidak adanya runtime Node atau Electron ganda. Target yang diukur di Phase 2:

| Komponen | Target |
|---|---|
| Rust core | < 30 MB |
| Browser + GPU process CEF (dipakai bersama) | ±100–150 MB, sekali |
| Shell UI | ±40–60 MB |
| Per viewport | sesuai website (halaman ringan ±60 MB) |
| CPU saat idle | ≈ 0% (tanpa polling, event-driven) |

Teknik yang dipakai:
1. **Satu runtime CEF** untuk shell dan semua viewport (browser dan GPU process dipakai bersama).
2. **Lazy init:** viewport baru dibuat saat ditambahkan atau terlihat.
3. **Hidden → `was_hidden(true)`:** Chromium menghentikan rendering dan timer viewport yang tidak terlihat (maximize, scroll grid).
4. **Suspend:** viewport yang lama tidak aktif ditutup tapi URL dan statusnya disimpan, lalu dibuat ulang saat dibutuhkan. Bersifat opt-in karena state form akan hilang.
5. **Flag Chromium ramping:** fitur yang tidak perlu dimatikan (Translate, MediaRouter, OptimizationHints, sync, spellcheck, background networking, crash upload).
6. **Event-driven CDP:** domain `Network`/`Log` hanya diaktifkan saat tool atau panel membutuhkannya. Buffer log berupa ring buffer berbatas.
7. **Layout di-throttle** ke 1× per frame, dan perubahan rect kecil diabaikan.
8. **Pemrosesan gambar** (komposit grid, pixel diff) di Rust (`image`, SIMD via `fast_image_resize`), paralel dengan `rayon`, hanya saat diminta.
9. **Build release:** `lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `panic = "abort"`, `strip`. Allocator `mimalloc`.
10. **Monitor sumber daya:** RAM dan CPU per proses ditampilkan di UI. Ada batas viewport yang bisa diatur (default 8) dan peringatan saat RAM sistem menipis.
11. **Crash recovery:** `on_render_process_terminated` → status crashed + reload otomatis/manual.

---

## 7. Struktur Folder (Cargo workspace + UI)

```
viewport/
├── Cargo.toml                 # workspace
├── crates/
│   ├── app/                   # binary `viewport` (main, CEF init, subcommand `mcp`)
│   ├── engine/                # ViewportManager, CEF browser wrapper, layout, lifecycle
│   ├── cdp/                   # CDP client async + tipe Emulation/DOM/CSS/A11y/Network
│   ├── inspection/            # overflow, layout, breakpoints, laporan
│   ├── imaging/               # screenshot, grid composite, pixel diff
│   ├── control-api/           # axum server lokal + auth
│   ├── mcp/                   # rmcp server: tools + schema (schemars)
│   ├── devices/               # schema + loader preset (data JSON di-embed)
│   └── storage/               # rusqlite: workspace, custom device, favorite, history
├── ui/                        # React + TS + Vite + Tailwind (dibundel ke app://)
│   └── src/{app,components,layouts,features/{workspace,viewport,devices,inspector,screenshots,ai-activity},stores,hooks,styles}
├── devices/                   # data preset JSON: apple/ android/ tablets/ laptops/ desktops/ generic/
├── tests/                     # cargo test + fixture site localhost
└── docs/
```

## 8. Device Preset Schema

```rust
pub struct DevicePreset {
    pub id: String,                       // "apple-iphone-15-pro"
    pub kind: PresetKind,                 // Device | Generic
    pub name: String,
    pub manufacturer: Option<String>,
    pub category: DeviceCategory,         // Iphone, AndroidPhone, Ipad, AndroidTablet, LaptopSmall, LaptopStandard,
                                          // LaptopLarge, LaptopHidpi, Chromebook, Desktop, DesktopQhd,
                                          // DesktopUltrawide, Desktop4k5k, Custom
    pub release_year: Option<u16>,
    pub viewport: Size,                   // CSS px (orientasi default)
    pub dpr: f32,
    pub screen: Option<Size>,             // px fisik, terpisah dari CSS
    pub default_orientation: Orientation,
    pub orientations: Vec<Orientation>,
    pub touch: bool,
    pub mobile: bool,
    pub user_agent: Option<String>,
    pub ua_metadata: Option<UaMetadata>,
    pub description: Option<String>,
    pub source: Option<Source>,           // label + url
    pub verification: Verification,       // Verified | Estimated | Generic
    pub tags: Vec<String>,
}
```
Aturan: `viewport` selalu CSS px. Validasi `screen ≈ viewport × dpr`. Perangkat yang belum bisa dipastikan diberi label **Estimated** beserta sumbernya. Custom device memakai schema yang sama, dan import/export JSON divalidasi serde.

---

## 9. Risiko & Mitigasi

| # | Risiko | Mitigasi |
|---|---|---|
| 1 | Child window CEF di **Wayland** (lewat XWayland) bermasalah | Spike pertama. Cadangan: mode OSR |
| 2 | `scale` emulasi atau pemetaan input meleset | Diuji di spike. Cadangan: `setPageScaleFactor` atau tampilan 1:1 + scroll |
| 3 | Native view menutupi UI overlay | Overlay menyembunyikan view sementara. Panel dirancang di luar area view (pada mode OSR masalah ini hilang) |
| 4 | Ukuran distribusi CEF besar (±250 MB unpacked) | Diunduh sekali, di-cache. Installer mengompres (±100 MB) |
| 5 | Binding cef-rs masih muda dan API-nya berubah antarversi | Kunci versi `cef` di Cargo.lock. Semua CEF dibungkus di crate `engine` |
| 6 | Kompleksitas lebih tinggi dari Electron (multi-process CEF, subprocess helper) | Fondasi dikerjakan bertahap dengan spike yang bisa diuji |
| 7 | Halaman yang diuji mengakses host | Viewport tanpa binding JS, `window.open` diblokir, permission (kamera, notifikasi) ditolak secara default |
| 8 | Control API disalahgunakan | Loopback + token + validasi Host/Origin, tanpa port remote debugging |
| 9 | Spesifikasi perangkat baru tidak akurat | Label Estimated + sumber, bisa diedit |
| 10 | Aksi AI destruktif | Mode konfirmasi untuk submit form ke domain non-localhost |

## 10. Rencana MVP

| Tahap | Isi | Output yang dapat diuji |
|---|---|---|
| **0 Setup** | Pasang Rust (rustup), dependency sistem CEF, unduh CEF 158 | `cargo build` berhasil |
| **2a Spike (gate)** | Jendela Rust + shell React + 3 viewport CEF, RequestContext terpisah, emulasi via CDP, uji `scale`, input, dan Wayland | Klik di mobile tidak memengaruhi desktop, `innerWidth` sesuai preset, RAM terukur |
| **2b Engine** | ViewportManager, CdpClient, lifecycle, crash recovery, hidden/suspend | `cargo test` + fixture site |
| **3 Workspace UI** | Toolbar URL, grid + zoom/fit, header, maximize, add/remove, sync nav | App yang dapat dipakai |
| **4 Device lib** | ±150 preset awal, search/filter/favorite, custom + import/export | Halaman Device Library |
| **5 MCP v1** | Control API + `viewport mcp` (rmcp): viewport, screenshot, navigasi, input, inspect_dom/layout/overflow/console | Diuji nyata di Claude Code |
| 6–8 | a11y/network/perf, compare & diff, report, activity panel, installer | |

**Stack final:** Rust (stable) · `cef` 158 · tokio · axum · rmcp · serde/schemars · rusqlite · image + fast_image_resize + rayon · mimalloc. UI: React · TypeScript · Vite · Tailwind · lucide-react · zustand.

## Keputusan yang perlu disetujui
1. Rust + CEF (bukan Tauri/WebKitGTK) agar Chromium + CDP tetap ada.
2. UI React dirender di satu browser CEF shell. Semua logika di Rust.
3. Mode rendering: windowed child (XWayland) diutamakan, OSR sebagai cadangan.
4. MCP via `rmcp`, binary yang sama (`viewport mcp`), Control API loopback + token.
5. Pemasangan Rust toolchain via rustup di mesin ini.

---

## Catatan implementasi (perubahan dari rancangan)

| Rancangan | Implementasi | Alasan |
|---|---|---|
| Child window X11 (XWayland) atau OSR | **CEF Views**: satu `Window`, UI shell sebagai `BrowserView`, setiap viewport sebagai *overlay view* (`add_overlay_view`, `DockingMode::CUSTOM`) | Berjalan langsung di Wayland lewat Ozone, tanpa XWayland dan tanpa kode input forwarding |
| Shell ↔ Rust lewat CEF process message | WebSocket ke server lokal yang sama dengan Control API | Satu protokol untuk UI dan MCP; token disimpan di hash URL shell |
| Banyak crate | Satu crate `app` dengan modul per tanggung jawab | Lebih sederhana untuk ukuran proyek ini; batas modul tetap sama |
| SQLite | File JSON di `~/.config/viewport` (`library.json`, `control.json`) | Datanya kecil; tanpa dependensi native tambahan |
| Playwright opsional | Tidak dipakai | Locator engine sendiri (css/text/role/xpath) + `Input.*` CDP sudah cukup |

Temuan teknis:
- Saat `Emulation.setDeviceMetricsOverride` memakai `scale`, koordinat `Input.dispatchMouseEvent` / `dispatchTouchEvent` berada di ruang widget yang sudah diskalakan. Koordinat CSS dikalikan `scale` sebelum dikirim, sedangkan delta wheel dibagi `scale`.
- `on_after_created` dipanggil secara sinkron di dalam `add_overlay_view`, dan `load_url` dapat memicu handler secara sinkron. Engine tidak memanggil CEF selama state `RefCell` dipinjam.
- Klien MCP butuh `libcef.so` dapat ditemukan dari direktori mana pun, sehingga binary Linux di-link dengan `RUNPATH=$ORIGIN`.
- Sandbox Chromium dinonaktifkan (`no_sandbox`) karena `chrome-sandbox` butuh SUID root. Halaman yang diuji tetap tanpa binding apa pun ke host.
