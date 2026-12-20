use crate::models::{
    now_iso, AlarmRecord, DeadLetterRecord, GasValues, InferenceRecord,
};
use mongodb::bson::{doc, Document};
use mongodb::{Collection, Database};
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub struct IngestionCounters {
    pub received: AtomicU64,
    pub rejected: AtomicU64,
    pub duplicate: AtomicU64,
}

impl IngestionCounters {
    pub fn new() -> Self {
        Self {
            received: AtomicU64::new(0),
            rejected: AtomicU64::new(0),
            duplicate: AtomicU64::new(0),
        }
    }
}

/// Pecah topik `iot5/{tenant}/{device_id}/{kategori}/{subtopik}`
fn parse_topic(topic: &str) -> Option<(&str, &str, &str, &str)> {
    let parts: Vec<&str> = topic.split('/').collect();
    if parts.len() == 5 && parts[0] == "iot5" {
        Some((parts[1], parts[2], parts[3], parts[4]))
    } else {
        None
    }
}

async fn insert_dead_letter(col: &Collection<DeadLetterRecord>, topic: &str, reason: &str, payload: &str) {
    let _ = col
        .insert_one(
            DeadLetterRecord {
                ts: now_iso(),
                topic: topic.to_string(),
                reason: reason.to_string(),
                payload: payload.to_string(),
            },
            None,
        )
        .await;
}

/// Validasi medan wajib bersama (V1–V6) sesuai kontrak_mqtt_v1.0.md
fn validate_common<'a>(
    raw: &'a [u8],
    topic_device_id: &str,
) -> Result<Value, &'static str> {
    // V6: ukuran > 4096 byte
    if raw.len() > 4096 {
        return Err("terlalu_besar");
    }
    // V1: JSON tidak sah
    let val: Value = serde_json::from_slice(raw).map_err(|_| "json_tidak_sah")?;
    let obj = val.as_object().ok_or("tipe_salah")?;

    // V3: medan wajib bersama
    let required = [
        "schema_version",
        "device_id",
        "msg_id",
        "ts",
        "ts_sync",
        "uptime_ms",
        "fw_version",
        "mode",
        "synthetic",
    ];
    for key in required {
        if !obj.contains_key(key) {
            return Err("medan_hilang");
        }
    }

    // V2: schema_version == "1.0"
    let sv = obj["schema_version"].as_str().ok_or("tipe_salah")?;
    if sv != "1.0" {
        return Err("versi_tidak_dikenal");
    }

    // V4: cek tipe dasar
    let did = obj["device_id"].as_str().ok_or("tipe_salah")?;
    let _ = obj["msg_id"].as_str().ok_or("tipe_salah")?;
    let _ = obj["ts"].as_str().ok_or("tipe_salah")?;
    let _ = obj["ts_sync"].as_bool().ok_or("tipe_salah")?;
    let _ = obj["uptime_ms"].as_u64().ok_or("tipe_salah")?;
    let _ = obj["fw_version"].as_str().ok_or("tipe_salah")?;
    let _ = obj["mode"].as_str().ok_or("tipe_salah")?;
    let _ = obj["synthetic"].as_bool().ok_or("tipe_salah")?;

    // V5: device_id muatan == topik
    if did != topic_device_id {
        return Err("id_tidak_cocok");
    }

    Ok(val)
}

pub fn start_mqtt_subscriber(
    db: Database,
    counters: Arc<IngestionCounters>,
    tenant: String,
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
) -> AsyncClient {
    let mut opts = MqttOptions::new("enose-backend-5c", host, port);
    opts.set_keep_alive(Duration::from_secs(30));
    if let (Some(u), Some(p)) = (username, password) {
        if !u.is_empty() {
            opts.set_credentials(u, p);
        }
    }

    let (client, mut eventloop) = AsyncClient::new(opts, 64);
    let sub_client = client.clone();

    tokio::spawn(async move {
        let col_inf = db.collection::<InferenceRecord>("telemetry_inference");
        let col_dev = db.collection::<Document>("devices");
        let col_dl = db.collection::<DeadLetterRecord>("dead_letters");
        let col_alarm = db.collection::<AlarmRecord>("alarms");

        let topics = [
            (format!("iot5/{}/+/telemetry/inference", tenant), QoS::AtLeastOnce),
            (format!("iot5/{}/+/telemetry/raw", tenant), QoS::AtMostOnce),
            (format!("iot5/{}/+/telemetry/health", tenant), QoS::AtLeastOnce),
            (format!("iot5/{}/+/event/alarm", tenant), QoS::AtLeastOnce),
            (format!("iot5/{}/+/ota/status", tenant), QoS::AtLeastOnce),
            (format!("iot5/{}/+/ota/ack", tenant), QoS::AtLeastOnce),
            (format!("iot5/{}/+/state/online", tenant), QoS::AtLeastOnce),
        ];

        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    log::info!("MQTT terhubung. Subscribe topik kontrak iot5/{}/+ ...", tenant);
                    for (t, qos) in &topics {
                        let _ = sub_client.subscribe(t, *qos).await;
                    }
                }
                Ok(Event::Incoming(Incoming::Publish(p))) => {
                    let topic = p.topic.clone();
                    let raw = p.payload.to_vec();
                    let raw_str = String::from_utf8_lossy(&raw).to_string();

                    let Some((_t, topic_did, kategori, subtopik)) = parse_topic(&topic) else {
                        continue;
                    };

                    // Validasi V1–V6 untuk pesan berbasis kontrak bersama
                    let val = match validate_common(&raw, topic_did) {
                        Ok(v) => v,
                        Err(reason) => {
                            counters.rejected.fetch_add(1, Ordering::Relaxed);
                            insert_dead_letter(&col_dl, &topic, reason, &raw_str).await;
                            continue;
                        }
                    };

                    let device_id = val["device_id"].as_str().unwrap().to_string();
                    let msg_id = val["msg_id"].as_str().unwrap().to_string();
                    let fw_version = val["fw_version"].as_str().unwrap().to_string();
                    let ts = val["ts"].as_str().unwrap().to_string();
                    let mode = val["mode"].as_str().unwrap().to_string();
                    let ts_sync = val["ts_sync"].as_bool().unwrap();
                    let uptime_ms = val["uptime_ms"].as_u64().unwrap();
                    let synthetic = val["synthetic"].as_bool().unwrap();

                    match (kategori, subtopik) {
                        ("telemetry", "inference") => {
                            // V7: deduplikasi (device_id, msg_id)
                            let exists = col_inf
                                .find_one(doc! { "device_id": &device_id, "msg_id": &msg_id }, None)
                                .await
                                .ok()
                                .flatten()
                                .is_some();
                            if exists {
                                counters.duplicate.fetch_add(1, Ordering::Relaxed);
                                continue;
                            }

                            let nilai = match val.get("nilai").and_then(|n| n.as_object()) {
                                Some(n) => n,
                                None => {
                                    counters.rejected.fetch_add(1, Ordering::Relaxed);
                                    insert_dead_letter(&col_dl, &topic, "medan_hilang", &raw_str).await;
                                    continue;
                                }
                            };
                            let (Some(co), Some(eth)) = (
                                nilai.get("gas_companion_ppm").and_then(|x| x.as_f64()),
                                nilai.get("ethylene_ppm").and_then(|x| x.as_f64()),
                            ) else {
                                counters.rejected.fetch_add(1, Ordering::Relaxed);
                                insert_dead_letter(&col_dl, &topic, "tipe_salah", &raw_str).await;
                                continue;
                            };

                            // V8: cek rentang
                            let di_luar_rentang = !(0.0..=1000.0).contains(&co) || !(0.0..=100.0).contains(&eth);

                            let rec = InferenceRecord {
                                schema_version: "1.0".to_string(),
                                device_id: device_id.clone(),
                                msg_id,
                                ts: ts.clone(),
                                ts_sync,
                                uptime_ms,
                                fw_version: fw_version.clone(),
                                mode: mode.clone(),
                                synthetic,
                                model_id: val.get("model_id").and_then(|x| x.as_str()).map(String::from),
                                model_sha256: val.get("model_sha256").and_then(|x| x.as_str()).map(String::from),
                                tugas: val.get("tugas").and_then(|x| x.as_str()).map(String::from),
                                nilai: GasValues {
                                    gas_companion_ppm: co,
                                    ethylene_ppm: eth,
                                },
                                nilai_satuan: val.get("nilai_satuan").and_then(|x| x.as_str()).map(String::from),
                                latensi_inferensi_us: val.get("latensi_inferensi_us").and_then(|x| x.as_u64()),
                                sumber_cuplikan: val.get("sumber_cuplikan").and_then(|x| x.as_str()).map(String::from),
                                di_luar_rentang,
                                received_at: now_iso(),
                            };

                            if col_inf.insert_one(rec, None).await.is_ok() {
                                counters.received.fetch_add(1, Ordering::Relaxed);
                            }

                            // Update D1 & D2 (fw_version diambil dari telemetri!)
                            let _ = col_dev
                                .update_one(
                                    doc! { "device_id": &device_id },
                                    doc! { "$set": {
                                        "device_id": &device_id,
                                        "fw_version": &fw_version,
                                        "mode": &mode,
                                        "ts_sync": ts_sync,
                                        "status": "online",
                                        "last_seen": now_iso(),
                                    }},
                                    mongodb::options::UpdateOptions::builder().upsert(true).build(),
                                )
                                .await;

                            // Ambang alarm default kontrak_mqtt_v1.0.md
                            if eth >= 18.0 {
                                let _ = col_alarm.insert_one(AlarmRecord {
                                    ts: ts.clone(), device_id: device_id.clone(),
                                    level: "kritis".into(), alarm_type: "ethylene_tinggi".into(),
                                    message: format!("ethylene_ppm={:.2} >= 18.0", eth), active: true,
                                }, None).await;
                            } else if eth >= 15.0 {
                                let _ = col_alarm.insert_one(AlarmRecord {
                                    ts: ts.clone(), device_id: device_id.clone(),
                                    level: "peringatan".into(), alarm_type: "ethylene_tinggi".into(),
                                    message: format!("ethylene_ppm={:.2} >= 15.0", eth), active: true,
                                }, None).await;
                            }
                            if co >= 450.0 {
                                let _ = col_alarm.insert_one(AlarmRecord {
                                    ts: ts.clone(), device_id: device_id.clone(),
                                    level: "kritis".into(), alarm_type: "co_tinggi".into(),
                                    message: format!("gas_companion_ppm={:.2} >= 450.0", co), active: true,
                                }, None).await;
                            } else if co >= 300.0 {
                                let _ = col_alarm.insert_one(AlarmRecord {
                                    ts: ts.clone(), device_id: device_id.clone(),
                                    level: "peringatan".into(), alarm_type: "co_tinggi".into(),
                                    message: format!("gas_companion_ppm={:.2} >= 300.0", co), active: true,
                                }, None).await;
                            }
                        }
                        ("state", "online") => {
                            let status = val.get("status").and_then(|x| x.as_str()).unwrap_or("offline");
                            let alasan = val.get("alasan").and_then(|x| x.as_str()).unwrap_or("will");
                            let slot = val.get("slot_aktif").and_then(|x| x.as_str()).unwrap_or("-");

                            let _ = col_dev
                                .update_one(
                                    doc! { "device_id": &device_id },
                                    doc! { "$set": {
                                        "device_id": &device_id,
                                        "status": status,
                                        "alasan": alasan,
                                        "fw_version": &fw_version,
                                        "slot_aktif": slot,
                                        "last_seen": now_iso(),
                                    }},
                                    mongodb::options::UpdateOptions::builder().upsert(true).build(),
                                )
                                .await;

                            if status == "offline" && alasan == "will" {
                                let _ = col_alarm.insert_one(AlarmRecord {
                                    ts: now_iso(), device_id: device_id.clone(),
                                    level: "kritis".into(), alarm_type: "offline_will".into(),
                                    message: "Hilang kontak tanpa shutdown (LWT)".into(), active: true,
                                }, None).await;
                            }
                        }
                        ("ota", "status") => {
                            let state = val.get("state").and_then(|x| x.as_str()).unwrap_or("IDLE");
                            let alasan = val.get("alasan").and_then(|x| x.as_str()).unwrap_or("");
                            let campaign = val.get("campaign_id").and_then(|x| x.as_str()).unwrap_or("");
                            let recv = val.get("chunk_diterima").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                            let total = val.get("chunk_total").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                            let target_fw = val.get("fw_version_sasaran").and_then(|x| x.as_str()).unwrap_or("");
                            let slot = val.get("slot_aktif").and_then(|x| x.as_str()).unwrap_or("-");

                            let _ = col_dev
                                .update_one(
                                    doc! { "device_id": &device_id },
                                    doc! { "$set": {
                                        "ota_campaign_id": campaign,
                                        "ota_state": state,
                                        "ota_alasan": alasan,
                                        "ota_chunk_diterima": recv,
                                        "ota_chunk_total": total,
                                        "ota_target_fw": target_fw,
                                        "slot_aktif": slot,
                                        "ota_updated_at": now_iso(),
                                    }},
                                    mongodb::options::UpdateOptions::builder().upsert(true).build(),
                                )
                                .await;
                            counters.received.fetch_add(1, Ordering::Relaxed);
                        }
                        ("event", "alarm") => {
                            let msg = val.get("pesan").and_then(|x| x.as_str()).unwrap_or(&raw_str);
                            let level = val.get("level").and_then(|x| x.as_str()).unwrap_or("peringatan");
                            let _ = col_alarm.insert_one(AlarmRecord {
                                ts, device_id, level: level.to_string(),
                                alarm_type: "device_event".into(), message: msg.to_string(), active: true,
                            }, None).await;
                            counters.received.fetch_add(1, Ordering::Relaxed);
                        }
                        _ => {
                            counters.received.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                Err(e) => {
                    log::warn!("MQTT error: {}. Reconnect dalam 5 detik...", e);
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                _ => {}
            }
        }
    });

    client
}