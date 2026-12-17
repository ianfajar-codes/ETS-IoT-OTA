use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Dokumen telemetri & inferensi yang disimpan di Cosmos DB.
/// Mendukung field inti (temperature/humidity) + field Dataset D3 (regresi gas).
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct InferenceResult {
    pub device_id: String,
    pub temperature: f64,
    pub humidity: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fw_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>, // "replay" | "live"
    #[serde(default)]
    pub synthetic: bool,
    // Output regresi Dataset D3 (ppm)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ethylene_ppm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co_ppm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub methane_ppm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prediction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inference_time_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gas_sensors: Option<Value>,
    pub timestamp: DateTime<Utc>,
}

/// Payload mentah dari ESP (MQTT/HTTP).
#[derive(Debug, Deserialize)]
pub struct SensorPayload {
    pub device_id: Option<String>,
    pub temperature: f64,
    pub humidity: f64,
    pub fw_version: Option<String>,
    pub mode: Option<String>,
    pub synthetic: Option<bool>,
    pub ethylene_ppm: Option<f64>,
    pub co_ppm: Option<f64>,
    pub methane_ppm: Option<f64>,
    pub prediction: Option<String>,
    pub confidence: Option<f64>,
    pub inference_time_ms: Option<u32>,
    pub gas_sensors: Option<Value>,
    pub timestamp: Option<DateTime<Utc>>,
}

impl SensorPayload {
    pub fn into_result(self) -> InferenceResult {
        InferenceResult {
            device_id: self.device_id.unwrap_or_else(|| "PC02".to_string()),
            temperature: self.temperature,
            humidity: self.humidity,
            fw_version: self.fw_version,
            mode: self.mode.or_else(|| Some("replay".to_string())),
            synthetic: self.synthetic.unwrap_or(false),
            ethylene_ppm: self.ethylene_ppm,
            co_ppm: self.co_ppm,
            methane_ppm: self.methane_ppm,
            prediction: self.prediction,
            confidence: self.confidence,
            inference_time_ms: self.inference_time_ms,
            gas_sensors: self.gas_sensors,
            timestamp: self.timestamp.unwrap_or_else(Utc::now),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct OtaStatusMsg {
    pub device_id: Option<String>,
    pub current_fw_version: Option<String>,
    pub fw_state: String, // IDLE | DOWNLOADING | VERIFYING | VERIFIED | UPDATING | UPDATED | FAILED
    pub fw_error: Option<String>,
    pub target_version: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FirmwareRecord {
    pub firmware_id: String,
    pub version: String,
    pub filename: String,
    pub blob_name: String,
    pub blob_url: String,
    pub sha256: String,
    pub file_size: u64,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub uploaded_by: String,
    pub is_active: bool,
    pub uploaded_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DeviceCheckin {
    pub device_id: String,
    #[serde(default)]
    pub current_version: String,
    #[serde(default)]
    pub update_status: String, // up-to-date | pending | downloading | verified | success | failed
    #[serde(default)]
    pub fw_error: Option<String>,
    #[serde(default)]
    pub last_check_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_update_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
pub struct OtaCheckQuery {
    pub device_id: String,
    pub current_version: String,
}

#[derive(Debug, Serialize)]
pub struct OtaCheckResponse {
    pub update_available: bool,
    pub firmware_id: Option<String>,
    pub version: Option<String>,
    pub sha256: Option<String>,
    pub file_size: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct OtaConfirmBody {
    pub device_id: String,
    pub firmware_id: String,
    pub status: String, // "success" | "failed"
}