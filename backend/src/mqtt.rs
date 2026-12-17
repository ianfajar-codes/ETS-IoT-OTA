use crate::models::{DeviceCheckin, InferenceResult, OtaStatusMsg, SensorPayload};
use chrono::{SecondsFormat, Utc};
use mongodb::bson::doc;
use mongodb::Collection;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};
use std::time::Duration;

pub fn now_str() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn map_status(fw_state: &str) -> &'static str {
    match fw_state {
        "IDLE" => "up-to-date",
        "DOWNLOADING" | "VERIFYING" | "UPDATING" => "downloading",
        "VERIFIED" => "verified",
        "UPDATED" => "success",
        _ => "failed",
    }
}

/// Menjalankan subscriber MQTT dan mengembalikan handle AsyncClient agar ota.rs bisa publish trigger.
pub fn start_mqtt_subscriber(
    inference: Collection<InferenceResult>,
    devices: Collection<DeviceCheckin>,
) -> (AsyncClient, String) {
    let host = std::env::var("MQTT_BROKER_HOST").expect("MQTT_BROKER_HOST harus di-set di .env");
    let port: u16 = std::env::var("MQTT_BROKER_PORT")
        .unwrap_or_else(|_| "1883".into())
        .parse()
        .expect("MQTT_BROKER_PORT harus angka");

    let data_topic = std::env::var("MQTT_TOPIC").unwrap_or_else(|_| "5C/enose/PC02".into());
    // FIX Bug 3: samakan default topic status OTA dengan ESP
    let ota_status_topic = std::env::var("MQTT_OTA_STATUS_TOPIC")
        .unwrap_or_else(|_| format!("{data_topic}/ota/status"));
    // FIX Bug 2: topic trigger OTA (backend -> ESP)
    let ota_trigger_topic = std::env::var("MQTT_OTA_TRIGGER_TOPIC")
        .unwrap_or_else(|_| format!("{data_topic}/ota/trigger"));

    let client_id = format!("enose-backend-{}", uuid::Uuid::new_v4());
    let mut opts = MqttOptions::new(client_id, host, port);
    opts.set_keep_alive(Duration::from_secs(30));

    let user = std::env::var("MQTT_USERNAME").unwrap_or_default();
    if !user.is_empty() {
        opts.set_credentials(user, std::env::var("MQTT_PASSWORD").unwrap_or_default());
    }

    let (client, mut eventloop) = AsyncClient::new(opts, 32);
    let sub_client = client.clone();

    tokio::spawn(async move {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    for t in [&data_topic, &ota_status_topic] {
                        match sub_client.try_subscribe(t.as_str(), QoS::AtLeastOnce) {
                            Ok(_) => log::info!("Subscribe MQTT: {t}"),
                            Err(e) => log::error!("Gagal subscribe {t}: {e}"),
                        }
                    }
                }
                Ok(Event::Incoming(Packet::Publish(p))) => {
                    if p.topic == ota_status_topic {
                        handle_ota_status(&devices, &p.payload).await;
                    } else if p.topic == data_topic {
                        handle_sensor(&inference, &p.payload).await;
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    log::error!("MQTT error: {e}. Retry 5 detik...");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    });

    (client, ota_trigger_topic)
}

async fn handle_sensor(col: &Collection<InferenceResult>, payload: &[u8]) {
    match serde_json::from_slice::<SensorPayload>(payload) {
        Ok(p) => {
            let doc = p.into_result();
            match col.insert_one(&doc, None).await {
                Ok(_) => log::info!(
                    "Sensor {} T={} H={} -> Cosmos DB",
                    doc.device_id,
                    doc.temperature,
                    doc.humidity
                ),
                Err(e) => log::error!("Gagal simpan data sensor: {e}"),
            }
        }
        Err(e) => log::warn!(
            "Payload sensor tidak valid: {e} | raw: {}",
            String::from_utf8_lossy(payload)
        ),
    }
}

async fn handle_ota_status(col: &Collection<DeviceCheckin>, payload: &[u8]) {
    let msg = match serde_json::from_slice::<OtaStatusMsg>(payload) {
        Ok(m) => m,
        Err(e) => {
            log::warn!(
                "Payload OTA tidak valid: {e} | raw: {}",
                String::from_utf8_lossy(payload)
            );
            return;
        }
    };

    let device_id = msg.device_id.clone().unwrap_or_else(|| "PC02".into());
    let status = map_status(&msg.fw_state);
    let now = now_str();

    let mut set = doc! {
        "device_id": &device_id,
        "update_status": status,
        "last_check_at": &now,
    };
    if let Some(v) = &msg.current_fw_version {
        set.insert("current_version", v);
    }
    set.insert(
        "fw_error",
        msg.fw_error
            .clone()
            .map(mongodb::bson::Bson::String)
            .unwrap_or(mongodb::bson::Bson::Null),
    );
    if status == "success" || status == "verified" {
        set.insert("last_update_at", &now);
    }

    let res = col
        .update_one(
            doc! { "device_id": &device_id },
            doc! { "$set": set },
            mongodb::options::UpdateOptions::builder().upsert(true).build(),
        )
        .await;

    match res {
        Ok(_) => log::info!("Status OTA {device_id}: {} -> {status}", msg.fw_state),
        Err(e) => log::error!("Gagal simpan status OTA: {e}"),
    }
}