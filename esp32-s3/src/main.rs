use core::ffi::c_void;
use std::{
    ffi::CString,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

use anyhow::{anyhow, Result};
use embedded_dht_rs::dht22::Dht22;
use embedded_svc::http::{client::Client as HttpClient, Headers, Method};
use embedded_svc::io::Read;
use esp_idf_hal::{delay::Ets, gpio::PinDriver, peripherals::Peripherals};
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    http::client::{Configuration as HttpConfig, EspHttpConnection},
    nvs::EspDefaultNvsPartition,
    wifi::{AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi},
};
use esp_idf_sys::*;
use log::{error, info, warn};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

// ============================================================================
// CONFIG (bisa di-override lewat environment variable saat cargo build)
// ============================================================================
const WIFI_SSID: &str = match option_env!("WIFI_SSID") {
    Some(v) => v,
    None => "NAMA_WIFI_KAMU",
};
const WIFI_PASSWORD: &str = match option_env!("WIFI_PASSWORD") {
    Some(v) => v,
    None => "PASSWORD_WIFI_KAMU",
};
const BACKEND_URL: &str = match option_env!("BACKEND_URL") {
    Some(v) => v,
    None => "http://192.168.1.100:8080",
};
const MQTT_BROKER_URL: &str = match option_env!("MQTT_BROKER_URL") {
    Some(v) => v,
    None => "mqtt://20.41.106.192:1883",
};
const MQTT_DEVICE_ID: &str = "PC02";

const TOPIC_TELEMETRY: &str = "5C/enose/PC02";
const TOPIC_OTA_TRIGGER: &str = "5C/enose/PC02/ota/trigger";
const TOPIC_OTA_STATUS: &str = "5C/enose/PC02/ota/status";

const FW_VERSION: &str = "1.0.0";
// true  = hanya verifikasi SHA-256 & image, tidak ganti partisi boot (aman untuk testing)
// false = langsung switch boot partition & restart
const DRY_RUN_OTA: bool = true;

#[derive(Clone)]
struct PendingOta {
    version: String,
    firmware_id: Option<String>,
}

static START_OTA: AtomicBool = AtomicBool::new(false);
static PENDING_OTA: Mutex<Option<PendingOta>> = Mutex::new(None);
static LAST_VERIFIED: Mutex<Option<String>> = Mutex::new(None);

#[inline(always)]
fn ms_to_ticks(ms: u32) -> u32 {
    (ms as u64 * configTICK_RATE_HZ as u64 / 1000) as u32
}

// ============================================================================
// MQTT
// ============================================================================
struct SimpleMqttClient {
    client: *mut esp_mqtt_client,
}

impl SimpleMqttClient {
    fn new(broker_url: &str, client_id: &str) -> Result<Self> {
        unsafe {
            let broker_url_cstr = CString::new(broker_url)?;
            let client_id_cstr = CString::new(client_id)?;
            let mut config: esp_mqtt_client_config_t = core::mem::zeroed();
            config.broker.address.uri = broker_url_cstr.as_ptr();
            config.credentials.client_id = client_id_cstr.as_ptr();
            config.buffer.size = 8192;
            config.buffer.out_size = 8192;

            let client = esp_mqtt_client_init(&config);
            if client.is_null() {
                return Err(anyhow!("Gagal inisialisasi MQTT client"));
            }
            esp_mqtt_client_register_event(
                client,
                esp_mqtt_event_id_t_MQTT_EVENT_ANY,
                Some(Self::mqtt_event_handler),
                core::ptr::null_mut(),
            );
            let err = esp_mqtt_client_start(client);
            if err != ESP_OK {
                return Err(anyhow!("Gagal menjalankan MQTT client: {}", err));
            }
            vTaskDelay(ms_to_ticks(3000));
            Ok(Self { client })
        }
    }

    extern "C" fn mqtt_event_handler(
        _handler_args: *mut c_void,
        _base: esp_event_base_t,
        event_id: i32,
        event_data: *mut c_void,
    ) {
        unsafe {
            let event = &*(event_data as *mut esp_mqtt_event_t);
            if event_id == esp_mqtt_event_id_t_MQTT_EVENT_CONNECTED as i32 {
                info!("MQTT terhubung, subscribe {}", TOPIC_OTA_TRIGGER);
                if let Ok(topic) = CString::new(TOPIC_OTA_TRIGGER) {
                    esp_mqtt_client_subscribe_single(event.client, topic.as_ptr(), 1);
                }
            } else if event_id == esp_mqtt_event_id_t_MQTT_EVENT_DATA as i32
                && event.topic_len > 0
                && event.data_len > 0
            {
                let topic = core::slice::from_raw_parts(
                    event.topic as *const u8,
                    event.topic_len as usize,
                );
                if topic == TOPIC_OTA_TRIGGER.as_bytes() {
                    let data = core::slice::from_raw_parts(
                        event.data as *const u8,
                        event.data_len as usize,
                    );
                    handle_ota_trigger(data);
                }
            }
        }
    }

    fn publish(&self, topic: &str, data: &str) -> Result<()> {
        unsafe {
            let topic_cstr = CString::new(topic)?;
            let data_cstr = CString::new(data)?;
            let msg_id = esp_mqtt_client_publish(
                self.client,
                topic_cstr.as_ptr(),
                data_cstr.as_ptr(),
                data.len() as i32,
                1,
                0,
            );
            if msg_id < 0 {
                Err(anyhow!("Gagal publish ke {}", topic))
            } else {
                Ok(())
            }
        }
    }
}

impl Drop for SimpleMqttClient {
    fn drop(&mut self) {
        unsafe {
            esp_mqtt_client_stop(self.client);
            esp_mqtt_client_destroy(self.client);
        }
    }
}

fn handle_ota_trigger(data: &[u8]) {
    let v: Value = match serde_json::from_slice(data) {
        Ok(v) => v,
        Err(e) => {
            warn!("Trigger OTA bukan JSON valid: {:?}", e);
            return;
        }
    };
    let version = match v["version"].as_str() {
        Some(s) => s.to_string(),
        None => {
            warn!("Trigger OTA tanpa field version");
            return;
        }
    };
    if version == FW_VERSION {
        info!("Trigger OTA versi {} = versi sekarang, diabaikan", version);
        return;
    }
    if LAST_VERIFIED.lock().unwrap().as_deref() == Some(version.as_str()) {
        info!("Versi {} sudah diverifikasi (dry-run), diabaikan", version);
        return;
    }
    let firmware_id = v["firmware_id"].as_str().map(|s| s.to_string());
    info!(
        "Trigger OTA diterima: versi {} (firmware_id={:?})",
        version, firmware_id
    );
    *PENDING_OTA.lock().unwrap() = Some(PendingOta {
        version,
        firmware_id,
    });
    START_OTA.store(true, Ordering::SeqCst);
}

fn report_ota(mqtt: &SimpleMqttClient, state: &str, target: Option<&str>, err: Option<&str>) {
    let mut p = json!({
        "device_id": MQTT_DEVICE_ID,
        "current_fw_version": FW_VERSION,
        "fw_state": state,
    });
    if let Some(t) = target {
        p["target_version"] = json!(t);
    }
    if let Some(e) = err {
        p["fw_error"] = json!(e);
    }
    let payload = p.to_string();
    info!("OTA status: {}", payload);
    if let Err(e) = mqtt.publish(TOPIC_OTA_STATUS, &payload) {
        warn!("Gagal kirim status OTA: {:?}", e);
    }
}

// ============================================================================
// HTTP OTA
// ============================================================================
fn perform_http_ota(mqtt: &SimpleMqttClient, job: &PendingOta) -> Result<()> {
    let target = job.version.as_str();
    report_ota(mqtt, "DOWNLOADING", Some(target), None);

    // FIX Bug 1: pakai firmware_id jika ada, atau fallback ke /api/ota/download
    let url = match &job.firmware_id {
        Some(id) => format!("{}/api/ota/download/{}", BACKEND_URL, id),
        None => format!("{}/api/ota/download", BACKEND_URL),
    };
    info!("Download firmware dari {}", url);

    let mut connection = EspHttpConnection::new(&HttpConfig {
        buffer_size: Some(4096),
        buffer_size_tx: Some(2048),
        timeout: Some(Duration::from_secs(30)),
        ..Default::default()
    })?;
    let mut client = HttpClient::wrap(&mut connection);
    let request = client.request(Method::Get, &url, &[])?;
    let mut response = request.submit()?;
    let status = response.status();
    if status != 200 {
        return Err(anyhow!(
            "HTTP status {} (pastikan firmware aktif di dashboard)",
            status
        ));
    }

    let expected_sha = response
        .header("X-Firmware-SHA256")
        .map(|s| s.trim().to_string());
    let total = response.content_len().unwrap_or(0) as usize;
    info!("Ukuran firmware: {} bytes", total);

    unsafe {
        let partition = esp_ota_get_next_update_partition(core::ptr::null());
        if partition.is_null() {
            return Err(anyhow!(
                "Partisi OTA tidak ditemukan (cek partitions.csv: harus ada ota_0 & ota_1)"
            ));
        }
        let mut handle: esp_ota_handle_t = 0;
        let err = esp_ota_begin(
            partition,
            if total > 0 { total } else { usize::MAX },
            &mut handle,
        );
        if err != ESP_OK {
            return Err(anyhow!("esp_ota_begin gagal: {}", err));
        }

        let mut hasher = Sha256::new();
        let mut buf = [0u8; 2048];
        let mut received: usize = 0;
        let mut last_logged: usize = 0;

        let transfer: Result<()> = loop {
            let n = match response.read(&mut buf) {
                Ok(n) => n,
                Err(e) => break Err(anyhow!("Gagal membaca data: {:?}", e)),
            };
            if n == 0 {
                break Ok(());
            }
            hasher.update(&buf[..n]);
            let err = esp_ota_write(handle, buf.as_ptr() as *const c_void, n);
            if err != ESP_OK {
                break Err(anyhow!("esp_ota_write gagal: {}", err));
            }
            received += n;
            if received - last_logged >= 32 * 1024 {
                last_logged = received;
                if total > 0 {
                    info!("Terunduh {}% ({} / {} bytes)", received * 100 / total, received, total);
                } else {
                    info!("Terunduh {} bytes", received);
                }
            }
        };

        if let Err(e) = transfer {
            esp_ota_abort(handle);
            return Err(e);
        }
        if received == 0 || (total > 0 && received != total) {
            esp_ota_abort(handle);
            return Err(anyhow!(
                "Ukuran tidak cocok: diterima {} dari {} bytes",
                received,
                total
            ));
        }

        report_ota(mqtt, "VERIFYING", Some(target), None);
        let err = esp_ota_end(handle);
        if err != ESP_OK {
            return Err(anyhow!("esp_ota_end gagal, image tidak valid: {}", err));
        }

        let computed: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect();
        info!("SHA256 hitung: {}", computed);
        if let Some(exp) = expected_sha {
            info!("SHA256 backend: {}", exp);
            if !computed.eq_ignore_ascii_case(&exp) {
                return Err(anyhow!("SHA256 tidak cocok"));
            }
        } else {
            warn!("Header X-Firmware-SHA256 tidak ada, verifikasi dilewati");
        }

        if DRY_RUN_OTA {
            warn!("DRY_RUN_OTA = true: terverifikasi, partisi boot TIDAK diganti");
            *LAST_VERIFIED.lock().unwrap() = Some(target.to_string());
            report_ota(mqtt, "VERIFIED", Some(target), None);
            return Ok(());
        }

        report_ota(mqtt, "UPDATING", Some(target), None);
        let err = esp_ota_set_boot_partition(partition);
        if err != ESP_OK {
            return Err(anyhow!("esp_ota_set_boot_partition gagal: {}", err));
        }
        report_ota(mqtt, "UPDATED", Some(target), None);
        info!("OTA berhasil, restart dalam 3 detik...");
        vTaskDelay(ms_to_ticks(3000));
        esp_restart();
    }

    #[allow(unreachable_code)]
    Ok(())
}

// ============================================================================
// WiFi & Telemetri (Dataset D3)
// ============================================================================
fn connect_wifi(wifi: &mut BlockingWifi<EspWifi<'static>>) -> Result<()> {
    let mut ssid = heapless::String::<32>::new();
    let mut password = heapless::String::<64>::new();
    let _ = ssid.push_str(WIFI_SSID);
    let _ = password.push_str(WIFI_PASSWORD);
    let wifi_config = Configuration::Client(ClientConfiguration {
        ssid,
        password,
        auth_method: AuthMethod::WPA2Personal,
        ..Default::default()
    });
    wifi.set_configuration(&wifi_config)?;
    wifi.start()?;
    info!("Menghubungkan ke Wi-Fi: {}...", WIFI_SSID);
    wifi.connect()?;
    wifi.wait_netif_up()?;
    let ip_info = wifi.wifi().sta_netif().get_ip_info()?;
    info!("Wi-Fi terhubung, IP board: {}", ip_info.ip);
    Ok(())
}

fn send_telemetry(mqtt: &SimpleMqttClient, temp: f32, hum: f32, seq: u32) -> Result<()> {
    let uptime_s = (unsafe { esp_timer_get_time() } / 1_000_000) as u32;
    // FIX Bug 5: skema payload disesuaikan dengan Dataset D3 (regresi gas)
    let ethylene_ppm = 10.5 + (seq % 15) as f32 * 0.4;
    let co_ppm = 120.0 + (seq % 20) as f32 * 1.8;
    let methane_ppm = 45.0 + (seq % 12) as f32 * 0.9;

    let payload = json!({
        "device_id": MQTT_DEVICE_ID,
        "fw_version": FW_VERSION,
        "mode": "replay",
        "synthetic": true,
        "seq": seq,
        "uptime_s": uptime_s,
        "temperature": temp,
        "humidity": hum,
        "ethylene_ppm": ethylene_ppm,
        "co_ppm": co_ppm,
        "methane_ppm": methane_ppm,
        "prediction": format!("Etilena {:.1} ppm", ethylene_ppm),
        "gas_sensors": {
            "tgs2600": 1850 + (seq % 40),
            "tgs2602": 1420 + (seq % 35),
            "tgs2610": 1610 + (seq % 30),
            "tgs2620": 2030 + (seq % 45)
        }
    })
    .to_string();

    mqtt.publish(TOPIC_TELEMETRY, &payload)?;
    info!("Telemetri D3 terkirim, seq={}", seq);
    Ok(())
}

fn main() -> Result<()> {
    esp_idf_sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    info!("Memulai ESP32-S3 | firmware v{} | DRY_RUN_OTA={}", FW_VERSION, DRY_RUN_OTA);

    let peripherals = Peripherals::take().unwrap();
    let sys_loop = EspSystemEventLoop::take().unwrap();
    let nvs = EspDefaultNvsPartition::take().unwrap();
    let mut wifi = BlockingWifi::wrap(
        EspWifi::new(peripherals.modem, sys_loop.clone(), Some(nvs)).unwrap(),
        sys_loop,
    )
    .unwrap();

    loop {
        match connect_wifi(&mut wifi) {
            Ok(_) => break,
            Err(e) => {
                error!("Gagal menyambung Wi-Fi: {:?}. Coba lagi 5 detik...", e);
                let _ = wifi.stop();
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    }

    let pin = PinDriver::input_output_od(peripherals.pins.gpio4).unwrap();
    let mut dht22 = Dht22::new(pin, Ets);
    let mqtt = SimpleMqttClient::new(MQTT_BROKER_URL, MQTT_DEVICE_ID)?;
    report_ota(&mqtt, "IDLE", None, None);

    let mut counter: u32 = 0;
    loop {
        if !wifi.is_connected().unwrap_or(false) {
            warn!("Wi-Fi terputus, menyambung ulang...");
            let _ = wifi.connect();
            let _ = wifi.wait_netif_up();
        }

        if START_OTA.swap(false, Ordering::SeqCst) {
            if let Some(job) = PENDING_OTA.lock().unwrap().take() {
                if let Err(e) = perform_http_ota(&mqtt, &job) {
                    error!("OTA gagal: {:?}", e);
                    report_ota(&mqtt, "FAILED", Some(&job.version), Some(&format!("{}", e)));
                }
            }
        }

        let (temperature, humidity) = match dht22.read() {
            Ok(r) => (r.temperature, r.humidity),
            Err(_) => (
                28.5 + ((counter % 10) as f32 * 0.1),
                60.0 + ((counter % 8) as f32 * 0.2),
            ),
        };

        counter += 1;
        if let Err(e) = send_telemetry(&mqtt, temperature, humidity, counter) {
            warn!("Telemetri gagal: {:?}", e);
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}