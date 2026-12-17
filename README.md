# E-Nose IoT Cloud Platform (Dataset D3)

An end-to-end IoT monitoring, firmware registry, Over-the-Air (OTA) update, and automated PDF reporting platform built with **Rust (Actix-web & ESP-IDF)**, **Azure Cosmos DB**, **Azure Blob Storage**, **MQTT**, and a lightweight **HTML/CSS/JS** web dashboard. Developed for **Group 2 — Class 5C** targeting **UCI Dataset D3 (Gas Sensor Array Under Dynamic Gas Mixtures)**.

## Features

- **Real-time & Historical Monitoring:** Live device cards and interactive time-series charts (temperature, humidity, and gas sensor regression outputs such as ethylene, CO, and methane in ppm) with CSV export.
- **MQTT Ingestion & OTA Control:** Subscribes to telemetry and device OTA status updates (`5C/enose/PC02/ota/status`), and publishes retained OTA update triggers (`5C/enose/PC02/ota/trigger`).
- **Cloud Firmware Registry & OTA:** Upload `.bin` firmware binaries to **Azure Blob Storage**, verify integrity with **SHA-256**, and activate a single active release from the dashboard.
- **ESP32-S3 Rust Client:** Built with `esp-idf-svc` featuring Wi-Fi auto-reconnect, MQTT telemetry publishing, SHA-256 firmware verification, and safe `DRY_RUN_OTA` testing mode.
- **Automated PDF Reporting Pipeline:** One-command pipeline (`jalankan.sh`) that converts database statistics into **gnuplot** vector charts, LaTeX macros (`nilai.tex`), and a compiled PDF report using `pdflatex -no-shell-escape`.

## Repository Structure

```text
.
├── backend/                     # Rust (Actix-web) REST API, MQTT client, Cosmos DB & Azure Blob
│   ├── src/
│   │   ├── main.rs              # Server setup, AppState, and HTTP routes
│   │   ├── models.rs            # Telemetry (Dataset D3), device, and firmware schemas
│   │   ├── mqtt.rs              # MQTT subscriber (sensor + ota/status) & trigger handle
│   │   └── ota.rs               # Firmware upload, activation, download & status handlers
│   ├── .env.example
│   └── Cargo.toml
├── dashboard/                   # Static frontend (HTML, CSS, JS + Chart.js)
│   ├── index.html
│   ├── style.css
│   └── app.js
├── esp32-s3/                    # Embedded Rust firmware & OTA client
│   ├── src/main.rs
│   ├── .cargo/
│   │   └── config.toml.example  # Template for target, runner, and env credentials
│   └── Cargo.toml
└── laporan_otomatis/            # Automated PDF report generator (Python, gnuplot, LaTeX)
    ├── jalankan.sh              # One-command build script
    ├── tools/
    │   └── bangkit_nilai.py     # Generates nilai.tex from stat.json with LaTeX escaping
    ├── gnuplot/
    │   ├── umum.gp              # Shared gnuplot styling
    │   └── latensi_cdf.gp       # Latency CDF chart script
    ├── templat/
    │   ├── laporan.tex          # Main LaTeX report template
    │   └── nilai_contoh.tex     # Fallback values before generation
    ├── dat/                     # Aggregated numeric data (.dat) for gnuplot (generated)
    ├── gbr/                     # Rendered vector charts (.pdf) from gnuplot (generated)
    └── hasil/                   # Output stat.json, SHA-256 hashes, and final PDF (generated)
```

## Prerequisites

- **Rust & Cargo** (stable) for `backend/`
- **ESP Rust toolchain** (`espup`, `ldproxy`, `espflash`) for `esp32-s3/`
- **Python 3** (serves `dashboard/` locally and runs `bangkit_nilai.py`)
- **gnuplot** and **LaTeX** (`pdflatex` via TeX Live or MiKTeX) for `laporan_otomatis/`
- **Azure Cosmos DB (MongoDB API)**, **Azure Blob Storage**, and an **MQTT Broker**

## Quick Start

### 1. Run the Backend
```bash
cd backend
cp .env.example .env
# Fill in COSMOS_CONNECTION_STRING, AZURE_STORAGE_CONNECTION_STRING,
# MQTT_BROKER_HOST, MQTT_BROKER_PORT, and OTA_ADMIN_API_KEY
cargo run
```
The backend API runs at `http://127.0.0.1:8080`.

### 2. Run the Dashboard
Open a separate terminal inside `dashboard/`. Use port **`5500`** so it does not conflict with the backend on port `8080`:
```bash
cd dashboard
python -m http.server 5500
```
Open `http://localhost:5500` in your browser. Enter your `OTA_ADMIN_API_KEY` in the left sidebar to access firmware upload, activation, deletion, and device OTA status.

*(Note: You can inspect the UI layout without the backend or MQTT running, though live data and OTA actions require the backend to be online.)*

### 3. Configure & Flash the ESP32-S3
Copy `.cargo/config.toml.example` to `.cargo/config.toml` and add your credentials under `[env]`:
```toml
[env]
MCU = "esp32s3"
ESP_IDF_VERSION = "v5.3.2"
ESP_IDF_TOOLS_INSTALL_DIR = "global"
WIFI_SSID = "YOUR_WIFI_NAME"
WIFI_PASSWORD = "YOUR_WIFI_PASSWORD"
BACKEND_URL = "http://YOUR_SERVER_IP:8080"
MQTT_BROKER_URL = "mqtt://YOUR_BROKER_IP:1883"
```
Then build, flash, and monitor:
```bash
cd esp32-s3
cargo run --release
```
Keep `DRY_RUN_OTA = true` in `src/main.rs` when testing with dummy `.bin` files. Set it to `false` only when deploying a valid firmware build with proper `ota_0` and `ota_1` partitions.

### 4. Generate Automated PDF Report
Run from Git Bash, WSL, Linux, or macOS:
```bash
cd laporan_otomatis
chmod +x jalankan.sh
./jalankan.sh 2026-12-01 2026-12-17
```
Outputs are written to `hasil/laporan_YYYYMMDD.pdf`, `hasil/stat.json.sha256`, and `hasil/laporan.sha256`.

## Main API Endpoints

| Method | Endpoint | Auth | Description |
| :--- | :--- | :--- | :--- |
| `GET` | `/health` | None | Backend health check |
| `POST` | `/api/inference` | None | Manual HTTP telemetry ingestion |
| `GET` | `/api/inference/latest` | None | Latest 20 telemetry records |
| `GET` | `/api/inference/history?limit=300` | None | Historical telemetry for charts |
| `GET` | `/api/inference/latest-per-device` | None | Latest reading per device |
| `GET` | `/api/ota/check` | None | Check if a newer active firmware is available |
| `GET` | `/api/ota/download` | None | Download the currently active firmware `.bin` |
| `GET` | `/api/ota/download/{firmware_id}` | None | Download a specific firmware `.bin` |
| `POST` | `/api/ota/confirm` | None | Confirm OTA result via HTTP |
| `POST` | `/api/ota/upload` | `X-API-Key` | Upload `.bin` firmware to Azure Blob Storage |
| `GET` | `/api/ota/firmware` | `X-API-Key` | List registered firmware versions |
| `PUT` / `POST` | `/api/ota/firmware/{id}/activate` | `X-API-Key` | Activate firmware & publish MQTT trigger |
| `DELETE` | `/api/ota/firmware/{id}` | `X-API-Key` | Delete firmware metadata and blob |
| `GET` | `/api/ota/devices` | `X-API-Key` | List devices and their OTA status |

## Security Notes

Never commit `.env`, `esp32-s3/.cargo/config.toml` (when containing real credentials), API keys, connection strings, private certificates, or compiled `.bin` / `target/` build artifacts. Use `.env.example` and `config.toml.example` as templates instead.

## License

Academic project — IoT Engineering, Class 5C (Dataset D3: UCI Machine Learning Repository, `10.24432/C5WP4C`).