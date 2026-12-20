mod models;
mod mqtt;
mod ota;

use actix_cors::Cors;
use actix_web::{get, web, App, HttpResponse, HttpServer, Responder};
use azure_storage::StorageCredentials;
use azure_storage_blobs::prelude::*;
use futures_util::StreamExt;
use models::{AlarmRecord, DeadLetterRecord, InferenceRecord, IngestionStats};
use mongodb::{bson::doc, options::FindOptions, Client, Database};
use mqtt::IngestionCounters;
use rumqttc::AsyncClient;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub struct AppState {
    pub db: Database,
    pub blob_container: ContainerClient,
    pub mqtt_client: AsyncClient,
    pub mqtt_tenant: String,
    pub api_key: String,
    pub counters: Arc<IngestionCounters>,
}

#[get("/health")]
async fn health(state: web::Data<AppState>) -> impl Responder {
    HttpResponse::Ok().json(IngestionStats {
        received: state.counters.received.load(Ordering::Relaxed),
        rejected: state.counters.rejected.load(Ordering::Relaxed),
        duplicate: state.counters.duplicate.load(Ordering::Relaxed),
    })
}

/// D3: Deret waktu inferensi (default 300 terbaru)
#[get("/api/inference/history")]
async fn inference_history(
    state: web::Data<AppState>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> impl Responder {
    let limit: i64 = query.get("limit").and_then(|s| s.parse().ok()).unwrap_or(300);
    let col = state.db.collection::<InferenceRecord>("telemetry_inference");
    let opts = FindOptions::builder()
        .sort(doc! { "received_at": -1 })
        .limit(limit)
        .build();
    let mut cursor = match col.find(doc! { "synthetic": false }, opts).await {
        Ok(c) => c,
        Err(e) => return HttpResponse::InternalServerError().json(serde_json::json!({"error": e.to_string()})),
    };
    let mut rows = Vec::new();
    while let Some(Ok(r)) = cursor.next().await {
        rows.push(r);
    }
    rows.reverse();
    HttpResponse::Ok().json(rows)
}

/// D6: Alarm aktif & riwayat
#[get("/api/alarms")]
async fn list_alarms(state: web::Data<AppState>) -> impl Responder {
    let col = state.db.collection::<AlarmRecord>("alarms");
    let opts = FindOptions::builder().sort(doc! { "ts": -1 }).limit(100).build();
    let mut cursor = match col.find(None, opts).await {
        Ok(c) => c,
        Err(e) => return HttpResponse::InternalServerError().json(serde_json::json!({"error": e.to_string()})),
    };
    let mut rows = Vec::new();
    while let Some(Ok(r)) = cursor.next().await {
        rows.push(r);
    }
    HttpResponse::Ok().json(rows)
}

/// D6: Surat mati (dead-letter)
#[get("/api/dead-letters")]
async fn list_dead_letters(state: web::Data<AppState>) -> impl Responder {
    let col = state.db.collection::<DeadLetterRecord>("dead_letters");
    let opts = FindOptions::builder().sort(doc! { "ts": -1 }).limit(100).build();
    let mut cursor = match col.find(None, opts).await {
        Ok(c) => c,
        Err(e) => return HttpResponse::InternalServerError().json(serde_json::json!({"error": e.to_string()})),
    };
    let mut rows = Vec::new();
    while let Some(Ok(r)) = cursor.next().await {
        rows.push(r);
    }
    HttpResponse::Ok().json(rows)
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    dotenvy::dotenv().ok();
    env_logger::init();

    let cosmos_uri = std::env::var("COSMOS_CONNECTION_STRING").expect("COSMOS_CONNECTION_STRING wajib");
    let db_name = std::env::var("COSMOS_DB_NAME").unwrap_or_else(|_| "enose_d3".into());
    let mongo_client = Client::with_uri_str(&cosmos_uri).await.expect("Gagal konek Cosmos DB");
    let db = mongo_client.database(&db_name);

    let storage_conn = std::env::var("AZURE_STORAGE_CONNECTION_STRING").expect("AZURE_STORAGE_CONNECTION_STRING wajib");
    let container_name = std::env::var("AZURE_STORAGE_CONTAINER").unwrap_or_else(|_| "firmware".into());
    let account = storage_conn.split(';').find_map(|p| p.strip_prefix("AccountName=")).expect("AccountName tidak ada");
    let key = storage_conn.split(';').find_map(|p| p.strip_prefix("AccountKey=")).expect("AccountKey tidak ada");
    let creds = StorageCredentials::access_key(account.to_string(), key.to_string());
    let blob_container = ClientBuilder::new(account, creds).container_client(container_name);

    let mqtt_host = std::env::var("MQTT_BROKER_HOST").expect("MQTT_BROKER_HOST wajib");
    let mqtt_port: u16 = std::env::var("MQTT_BROKER_PORT").unwrap_or_else(|_| "1883".into()).parse().unwrap_or(1883);
    let mqtt_user = std::env::var("MQTT_USERNAME").ok();
    let mqtt_pass = std::env::var("MQTT_PASSWORD").ok();
    let mqtt_tenant = std::env::var("MQTT_TENANT").unwrap_or_else(|_| "g01-5a5c".into());
    let api_key = std::env::var("OTA_ADMIN_API_KEY").expect("OTA_ADMIN_API_KEY wajib");

    let counters = Arc::new(IngestionCounters::new());
    let mqtt_client = mqtt::start_mqtt_subscriber(
        db.clone(),
        counters.clone(),
        mqtt_tenant.clone(),
        mqtt_host,
        mqtt_port,
        mqtt_user,
        mqtt_pass,
    );

    let state = web::Data::new(AppState {
        db,
        blob_container,
        mqtt_client,
        mqtt_tenant,
        api_key,
        counters,
    });

    log::info!("Backend 5C berjalan di http://0.0.0.0:8080");
    HttpServer::new(move || {
        let cors = Cors::permissive();
        App::new()
            .wrap(cors)
            .app_data(state.clone())
            .service(health)
            .service(inference_history)
            .service(list_alarms)
            .service(list_dead_letters)
            .service(ota::upload_firmware)
            .service(ota::list_firmware)
            .service(ota::activate_firmware)
            .service(ota::delete_firmware)
            .service(ota::list_devices)
    })
    .bind(("0.0.0.0", 8080))?
    .run()
    .await
}