# E-Nose IoT Cloud Platform (Dataset D3 — Class 5C)

An end-to-end IoT monitoring, telemetry validation, firmware registry, Over-the-Air (OTA) update, and automated PDF reporting platform built with **Rust (Actix-web)**, **Azure Cosmos DB**, **Azure Blob Storage**, **MQTT**, and a lightweight multi-page **HTML/CSS/JS** web dashboard. Developed for **Class 5C** integrating with **Class 5A** ESP32-S3 firmware targeting **UCI Dataset D3 (Gas Sensor Array Under Dynamic Gas Mixtures)**.

> **Scope Split:** Class 5A manages the ESP32-S3 firmware, Dataset D3 replay/model inference, and OTA client. Class 5C manages the cloud backend, database/storage ingestion, monitoring dashboard (D1–D6), and automated reporting pipeline.

## Features

- **Contract-Compliant MQTT Ingestion (`iot5/{tenant}/{device_id}/...`):** Validates payloads (`schema_version: "1.0"`, V1–V8 rules), deduplicates QoS 1 messages `(device_id, msg_id)`, and stores invalid messages in a **dead-letter** collection.
- **Multi-Page Monitoring Dashboard (D1–D6):**
  - **D1 & D2 (Devices & Firmware):** Tracks `online`, `offline (shutdown)`, and `offline (will/LWT)` states, active partition slot (`A`/`B`), mode (`replay`/`live`), and running firmware version directly from telemetry.
  - **D3 (Inference Charts):** Real-time time-series charts for `ethylene_ppm` and `gas_companion_ppm` (CO/CH4).
  - **D4 (OTA Manager):** Uploads `.bin` firmware to **Azure Blob Storage** (auto SHA-256), pushes manifests to `ota/offer`, streams 1024-byte **base64** chunks to `ota/chunk`, and tracks 10 OTA campaign states.
  - **D5 (Ingestion Health):** Live KPI counters for received, rejected (dead-letter), and deduplicated messages.
  - **D6 (Alarms & Dead-Letters):** Automatic threshold alarms (`ethylene_ppm >= 15/18`, `gas_companion_ppm >= 300/450`, and `offline_will`) alongside rejected payload logs.
- **Automated PDF Reporting Pipeline:** One-command script (`jalankan.sh`) that queries non-synthetic (`synthetic: false`) data from Azure Cosmos DB, computes all 6 required statistical groups, renders **gnuplot** vector charts, generates LaTeX macros (`nilai.tex`), and compiles a PDF using `pdflatex -no-shell-escape`.

## Repository Structure

```text
.
├── backend/                     # Rust (Actix-web) REST API, MQTT client, Cosmos DB & Azure Blob
│   ├── src/
│   │   ├── main.rs              # Server setup, AppState, and HTTP routes
│   │   ├── models.rs            # Telemetry v1.0, device, alarm, dead-letter & OTA schemas
│   │   ├── mqtt.rs              # MQTT subscriber (V1–V8 validation, dedup, alarm & OTA status)
│   │   └── ota.rs               # Firmware upload, activation (offer + chunk), deletion & status
│   ├── .env.example
│   └── Cargo.toml
├── dashboard/                   # Static multi-page frontend (HTML, CSS, JS + Chart.js)
│   ├── index.html
│   ├── style.css
│   └── app.js
└── laporan_otomatis/            # Automated PDF report generator (Python, gnuplot, LaTeX)
    ├── .env.example
    ├── jalankan.sh              # One-command pipeline script
    ├── tools/
    │   ├── tarik_data.py        # Queries Cosmos DB (synthetic: false) -> stat.json & dat/*.dat
    │   └── bangkit_nilai.py     # Generates nilai.tex from stat.json with LaTeX escaping
    ├── gnuplot/
    │   ├── umum.gp              # Shared gnuplot styling
    │   ├── latensi_cdf.gp       # End-to-end latency CDF chart script
    │   └── inferensi_sebar.gp   # Dataset D3 regression distribution chart script
    ├── templat/
    │   └── laporan.tex          # Main LaTeX report template (6 statistical groups + metadata)
    ├── dat/                     # Aggregated numeric data (.dat) (generated)
    ├── gbr/                     # Rendered vector charts (.pdf) (generated)
    └── hasil/                   # stat.json, SHA-256 hashes, and final PDF report (generated)
```

## Prerequisites

- **Rust & Cargo** (stable) for `backend/`
- **Python 3** with `pymongo`, `python-dotenv`, `numpy`, and `scipy` for `laporan_otomatis/`
- **gnuplot** and **LaTeX** (`pdflatex` via TeX Live or MiKTeX) for `laporan_otomatis/`
- **Azure Cosmos DB (MongoDB API)**, **Azure Blob Storage**, and an **MQTT Broker** (port `1883`)
- **Cloudflare Tunnel (`cloudflared`)** (optional, for exposing the local backend via HTTPS during online demos)

## Quick Start

### 1. Run the Backend
```bash
cd backend
cp .env.example .env
# Fill in COSMOS_CONNECTION_STRING, COSMOS_DB_NAME,
# AZURE_STORAGE_CONNECTION_STRING, AZURE_STORAGE_CONTAINER,
# MQTT_BROKER_HOST, MQTT_BROKER_PORT, MQTT_TENANT, and OTA_ADMIN_API_KEY
cargo run
```
The backend API runs at `http://127.0.0.1:8080`.

### 2. Run the Dashboard
Open a separate terminal inside `dashboard/` (use port **`5500`** to avoid conflicting with the backend on `8080`):
```bash
cd dashboard
python -m http.server 5500
```
Open `http://localhost:5500` in your browser (or use VS Code **Live Server**). Enter your `OTA_ADMIN_API_KEY` in the left sidebar to unlock device lists, firmware uploads, and OTA activations.

### 3. Generate Automated PDF Report
Configure `laporan_otomatis/.env` (or leave it to fall back to `../backend/.env`), then run from Git Bash, WSL, Linux, or macOS:
```bash
cd laporan_otomatis
chmod +x jalankan.sh
./jalankan.sh 2026-12-01 2026-12-20
```
Outputs are saved to `hasil/laporan_YYYYMMDD.pdf`, `hasil/stat.json.sha256`, and `hasil/laporan.sha256`.

## Deployment (Netlify + Cloudflare Tunnel)

1. Expose the running backend via HTTPS:
   ```bash
   cloudflared tunnel --url http://localhost:8080
   ```
2. Copy the generated `https://*.trycloudflare.com` URL and update `BACKEND_URL` at the top of `dashboard/app.js`.
3. Drag and drop the `dashboard/` folder to **Netlify** (or deploy via GitHub Pages).
4. Keep both `cargo run` and `cloudflared` running during the live demo.

> **Note:** Cloudflare Tunnel is only an HTTPS bridge from the internet to `http://localhost:8080` on your laptop/VM—it does **not** host the Rust backend. Every time `cloudflared` restarts, its `trycloudflare.com` URL changes, so `BACKEND_URL` in `dashboard/app.js` must be updated and re-uploaded to Netlify.

## Live Demo Checklist

1. **Terminal 1 (Backend):** Run `cd backend && cargo run` and confirm the server is listening on port `8080` and connected to MQTT.
2. **Terminal 2 (Cloudflare Tunnel):** Run `cloudflared tunnel --url http://localhost:8080` and copy the generated HTTPS URL.
3. **Sync Dashboard:** Set `BACKEND_URL` in `dashboard/app.js` to the tunnel URL and re-deploy the `dashboard/` folder to Netlify.
4. **Open & Login:** Open the Netlify URL, confirm the bottom-left indicator is green (`Backend terhubung`), then enter `OTA_ADMIN_API_KEY` and click **Simpan Key**.
5. **Coordinate with Class 5A:** Ensure the ESP32-S3 is powered on and publishing Dataset D3 telemetry to the same `MQTT_TENANT` with `"synthetic": false`.
6. **Demo Walkthrough:**
   - **Ringkasan (D3 & D5):** Show KPI counters (received, rejected, duplicate, active alarms) and live gas charts.
   - **Perangkat (D1 & D2):** Show `online` status and active firmware version reported by telemetry.
   - **Update OTA (D4):** Upload a `.bin` file, enter target `device_id`, click **Kirim OTA**, and monitor chunk progress until `CONFIRMED` / `ROLLED_BACK`.
   - **Alarm & Error (D6):** Show automatic threshold/will alarms and rejected payloads in the dead-letter table.
   - **Automated PDF Report:** Present the generated PDF from `laporan_otomatis/hasil/laporan_YYYYMMDD.pdf` along with its SHA-256 hashes.

## Main API Endpoints

| Method | Endpoint | Auth | Description |
| :--- | :--- | :--- | :--- |
| `GET` | `/health` | None | Ingestion health counters (`received`, `rejected`, `duplicate`) |
| `GET` | `/api/inference/history?limit=150` | None | Historical non-synthetic Dataset D3 telemetry for charts |
| `GET` | `/api/alarms` | None | Active and historical alarms |
| `GET` | `/api/dead-letters` | None | Rejected MQTT payloads and validation failure reasons |
| `POST` | `/api/ota/upload` | `X-API-Key` | Upload `.bin` firmware to Azure Blob Storage |
| `GET` | `/api/ota/firmware` | `X-API-Key` | List registered firmware versions |
| `PUT` | `/api/ota/firmware/{id}/activate` | `X-API-Key` | Push `ota/offer` manifest & `ota/chunk` base64 stream via MQTT |
| `DELETE` | `/api/ota/firmware/{id}` | `X-API-Key` | Delete firmware metadata and blob |
| `GET` | `/api/ota/devices` | `X-API-Key` | List devices, connection states, running FW & OTA progress |

## License

Academic project — IoT Engineering, Class 5C (Dataset D3: UCI Machine Learning Repository, `10.24432/C5WP4C`).
