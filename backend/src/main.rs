mod models;
mod mqtt;
mod ota;

use actix_cors::Cors;
use actix_multipart::form::MultipartFormConfig;
use actix_web::{web, App, HttpResponse, HttpServer, Responder};
use azure_storage::ConnectionString;
use azure_storage_blobs::prelude::*;
use futures_util::stream::TryStreamExt;
use models::{DeviceCheckin, FirmwareRecord, InferenceResult, SensorPayload};
use mongodb::bson::doc;
use mongodb::{Client, Collection, IndexModel};
use rumqttc::AsyncClient;
use std::collections::HashSet;

pub struct AppState {
    pub inference_collection: Collection<InferenceResult>,
    pub firmware_collection: Collection<FirmwareRecord>,
    pub device_collection: Collection<DeviceCheckin>,
    pub firmware_container: ContainerClient,
    pub storage_account_name: String,
    pub firmware_container_name: String,
    pub mqtt_client: AsyncClient,
    pub ota_trigger_topic: String,
}

#[derive(serde::Deserialize)]
struct LimitQuery {
    limit: Option<i64>,
}

async fn fetch_latest(
    data: &AppState,
    limit: i64,
) -> Result<Vec<InferenceResult>, mongodb::error::Error> {
    let opts = mongodb::options::FindOptions::builder()
        .sort(doc! { "timestamp": -1 })
        .limit(limit)
        .build();
    data.inference_collection
        .find(None, opts)
        .await?
        .try_collect()
        .await
}

async fn health() -> impl Responder {
    HttpResponse::Ok().body("ok")
}

async fn post_inference(
    data: web::Data<AppState>,
    payload: web::Json<SensorPayload>,
) -> impl Responder {
    let doc = payload.into_inner().into_result();
    match data.inference_collection.insert_one(&doc, None).await {
        Ok(_) => HttpResponse::Ok().json(doc),
        Err(e) => {
            log::error!("Insert error: {e}");
            HttpResponse::InternalServerError().body("Gagal simpan data")
        }
    }
}

async fn get_latest(data: web::Data<AppState>) -> impl Responder {
    match fetch_latest(&data, 20).await {
        Ok(r) => HttpResponse::Ok().json(r),
        Err(e) => {
            log::error!("Query error: {e}");
            HttpResponse::InternalServerError().body("Gagal ambil data")
        }
    }
}

async fn get_history(data: web::Data<AppState>, q: web::Query<LimitQuery>) -> impl Responder {
    let limit = q.limit.unwrap_or(300).clamp(1, 2000);
    match fetch_latest(&data, limit).await {
        Ok(mut r) => {
            r.reverse();
            HttpResponse::Ok().json(r)
        }
        Err(e) => {
            log::error!("Query error: {e}");
            HttpResponse::InternalServerError().body("Gagal ambil histori")
        }
    }
}

async fn get_latest_per_device(data: web::Data<AppState>) -> impl Responder {
    match fetch_latest(&data, 300).await {
        Ok(r) => {
            let mut seen = HashSet::new();
            let out: Vec<_> = r
                .into_iter()
                .filter(|x| seen.insert(x.device_id.clone()))
                .collect();
            HttpResponse::Ok().json(out)
        }
        Err(e) => {
            log::error!("Query error: {e}");
            HttpResponse::InternalServerError().body("Gagal ambil data realtime")
        }
    }
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    dotenvy::dotenv().ok();
    env_logger::init_from_env(env_logger::Env::new().default_filter_or("info"));

    // --- Cosmos DB (Mongo) ---
    let conn_str =
        std::env::var("COSMOS_CONNECTION_STRING").expect("COSMOS_CONNECTION_STRING belum di-set");
    let db_name = std::env::var("COSMOS_DB_NAME").unwrap_or_else(|_| "enose_d3".into());
    let opts = mongodb::options::ClientOptions::parse(&conn_str)
        .await
        .expect("COSMOS_CONNECTION_STRING tidak valid");
    let db = Client::with_options(opts)
        .expect("Gagal buat client Mongo")
        .database(&db_name);

    let inference_collection: Collection<InferenceResult> = db.collection("inference_results");
    let firmware_collection: Collection<FirmwareRecord> = db.collection("firmware_records");
    let device_collection: Collection<DeviceCheckin> = db.collection("devices");

    let _ = inference_collection
        .create_index(IndexModel::builder().keys(doc! { "timestamp": -1 }).build(), None)
        .await;
    let _ = device_collection
        .create_index(IndexModel::builder().keys(doc! { "device_id": 1 }).build(), None)
        .await;

    // --- Azure Blob Storage ---
    let storage_conn = std::env::var("AZURE_STORAGE_CONNECTION_STRING")
        .expect("AZURE_STORAGE_CONNECTION_STRING belum di-set");
    let firmware_container_name =
        std::env::var("AZURE_STORAGE_CONTAINER").unwrap_or_else(|_| "firmware".into());
    let parsed = ConnectionString::new(&storage_conn)
        .expect("AZURE_STORAGE_CONNECTION_STRING tidak valid");
    let storage_account_name = parsed
        .account_name
        .expect("Connection string tanpa AccountName")
        .to_string();
    let creds = parsed
        .storage_credentials()
        .expect("Gagal baca credentials storage");
    let firmware_container = ClientBuilder::new(storage_account_name.clone(), creds)
        .container_client(firmware_container_name.clone());

    // --- MQTT (subscribe sensor & ota/status + publisher ota/trigger) ---
    let (mqtt_client, ota_trigger_topic) =
        mqtt::start_mqtt_subscriber(inference_collection.clone(), device_collection.clone());

    let state = web::Data::new(AppState {
        inference_collection,
        firmware_collection,
        device_collection,
        firmware_container,
        storage_account_name,
        firmware_container_name,
        mqtt_client,
        ota_trigger_topic,
    });

    println!("Backend berjalan di http://0.0.0.0:8080");
    HttpServer::new(move || {
        App::new()
            .wrap(Cors::permissive())
            .app_data(state.clone())
            .app_data(
                MultipartFormConfig::default()
                    .total_limit(16 * 1024 * 1024)
                    .memory_limit(16 * 1024 * 1024),
            )
            .route("/health", web::get().to(health))
            .route("/api/inference", web::post().to(post_inference))
            .route("/api/inference/latest", web::get().to(get_latest))
            .route("/api/inference/history", web::get().to(get_history))
            .route(
                "/api/inference/latest-per-device",
                web::get().to(get_latest_per_device),
            )
            // OTA: dipanggil ESP32
            .route("/api/ota/check", web::get().to(ota::check_update))
            .route("/api/ota/download", web::get().to(ota::download_active_firmware))
            .route(
                "/api/ota/download/{firmware_id}",
                web::get().to(ota::download_firmware),
            )
            .route("/api/ota/confirm", web::post().to(ota::confirm_update))
            // OTA: admin (X-API-Key)
            .route("/api/ota/upload", web::post().to(ota::upload_firmware))
            .route("/api/ota/firmware", web::get().to(ota::list_firmware))
            .route(
                "/api/ota/firmware/{firmware_id}/activate",
                web::put().to(ota::activate_firmware),
            )
            .route(
                "/api/ota/firmware/{firmware_id}/activate",
                web::post().to(ota::activate_firmware),
            )
            .route(
                "/api/ota/firmware/{firmware_id}",
                web::delete().to(ota::delete_firmware),
            )
            .route("/api/ota/devices", web::get().to(ota::list_devices))
    })
    .bind(("0.0.0.0", 8080))?
    .run()
    .await
}