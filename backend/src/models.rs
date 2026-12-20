use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GasValues {
    pub gas_companion_ppm: f64,
    pub ethylene_ppm: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceRecord {
    pub schema_version: String,
    pub device_id: String,
    pub msg_id: String,
    pub ts: String,
    pub ts_sync: bool,
    pub uptime_ms: u64,
    pub fw_version: String,
    pub mode: String,
    pub synthetic: bool,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub model_sha256: Option<String>,
    #[serde(default)]
    pub tugas: Option<String>,
    pub nilai: GasValues,
    #[serde(default)]
    pub nilai_satuan: Option<String>,
    #[serde(default)]
    pub latensi_inferensi_us: Option<u64>,
    #[serde(default)]
    pub sumber_cuplikan: Option<String>,
    #[serde(default)]
    pub di_luar_rentang: bool,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeadLetterRecord {
    pub ts: String,
    pub topic: String,
    pub reason: String,
    pub payload: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlarmRecord {
    pub ts: String,
    pub device_id: String,
    pub level: String,      // "peringatan" | "kritis"
    pub alarm_type: String, // "ethylene_tinggi" | "co_tinggi" | "offline_will" | "device_event"
    pub message: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStateRecord {
    pub device_id: String,
    pub status: String, // "online" | "offline"
    pub alasan: String, // "boot" | "shutdown" | "will"
    pub fw_version: String,
    #[serde(default)]
    pub slot_aktif: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub ts_sync: bool,
    pub last_seen: String,
    // Kemajuan OTA terakhir (D4)
    #[serde(default)]
    pub ota_campaign_id: Option<String>,
    #[serde(default)]
    pub ota_state: Option<String>,
    #[serde(default)]
    pub ota_alasan: Option<String>,
    #[serde(default)]
    pub ota_chunk_diterima: Option<u32>,
    #[serde(default)]
    pub ota_chunk_total: Option<u32>,
    #[serde(default)]
    pub ota_target_fw: Option<String>,
    #[serde(default)]
    pub ota_updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirmwareRecord {
    pub firmware_id: String,
    pub version: String,
    pub version_code: u32,
    pub min_fw_version_code: u32,
    pub size_bytes: usize,
    pub sha256: String,
    pub blob_name: String,
    pub is_active: bool,
    pub allow_downgrade: bool,
    #[serde(default)]
    pub changelog: String,
    pub uploaded_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestionStats {
    pub received: u64,
    pub rejected: u64,
    pub duplicate: u64,
}

/// Struktur JSON `ota/offer` sesuai kontrak_ota_v1.0.md
#[derive(Debug, Clone, Serialize)]
pub struct OtaOfferManifest {
    pub schema_version: String,
    pub campaign_id: String,
    pub device_id: String,
    pub ts: String,
    pub fw_version: String,
    pub fw_version_code: u32,
    pub fw_sha256: String,
    pub fw_size_byte: usize,
    pub chunk_size_byte: usize,
    pub chunk_count: usize,
    pub chunk_encoding: String,
    pub min_fw_version_code: u32,
    pub allow_downgrade: bool,
    pub timeout_unduh_s: u32,
    pub timeout_self_test_s: u32,
}

/// Struktur JSON `ota/chunk`
#[derive(Debug, Clone, Serialize)]
pub struct OtaChunkPayload {
    pub schema_version: String,
    pub campaign_id: String,
    pub device_id: String,
    pub seq: usize,
    pub total: usize,
    pub data: String,
    pub chunk_sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ActivateOtaRequest {
    pub device_id: String,
    #[serde(default)]
    pub allow_downgrade: bool,
}

pub fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub fn is_valid_iso_prefix(v: &Value) -> bool {
    v.as_str().map(|s| s.len() >= 19 && s.contains('T')).unwrap_or(false)
}