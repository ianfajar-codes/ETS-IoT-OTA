use crate::models::*;
use crate::mqtt::now_str;
use crate::AppState;
use actix_multipart::form::{bytes::Bytes as MpBytes, text::Text as MpText, MultipartForm};
use actix_web::{web, HttpRequest, HttpResponse, Responder};
use futures_util::stream::TryStreamExt;
use mongodb::bson::doc;
use rumqttc::QoS;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn is_admin(req: &HttpRequest) -> bool {
    let expected = std::env::var("OTA_ADMIN_API_KEY").unwrap_or_default();
    if expected.is_empty() {
        return false;
    }
    req.headers()
        .get("X-API-Key")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == expected)
        .unwrap_or(false)
}

macro_rules! require_admin {
    ($req:expr) => {
        if !is_admin(&$req) {
            return HttpResponse::Unauthorized().body("X-API-Key tidak valid");
        }
    };
}

#[derive(MultipartForm)]
pub struct UploadForm {
    pub version: MpText<String>,
    pub description: Option<MpText<String>>,
    pub uploaded_by: Option<MpText<String>>,
    pub file: MpBytes,
}

/// POST /api/ota/upload (admin): .bin -> Blob Storage, metadata -> Cosmos DB.
pub async fn upload_firmware(
    req: HttpRequest,
    data: web::Data<AppState>,
    MultipartForm(form): MultipartForm<UploadForm>,
) -> impl Responder {
    require_admin!(req);
    let version = form.version.into_inner().trim().trim_start_matches('v').to_string();
    if semver::Version::parse(&version).is_err() {
        return HttpResponse::BadRequest().body("Versi harus SemVer, contoh 1.0.1");
    }
    let bytes = form.file.data.to_vec();
    if bytes.is_empty() {
        return HttpResponse::BadRequest().body("File firmware kosong");
    }
    let filename = form.file.file_name.unwrap_or_else(|| "firmware.bin".into());
    let firmware_id = Uuid::new_v4().to_string();
    let blob_name = format!("{firmware_id}_{filename}");
    let sha256 = format!("{:x}", Sha256::digest(&bytes));
    let file_size = bytes.len() as u64;

    let blob = data.firmware_container.blob_client(&blob_name);
    if let Err(e) = blob
        .put_block_blob(bytes)
        .content_type("application/octet-stream")
        .await
    {
        log::error!("Upload Blob gagal: {e}");
        return HttpResponse::InternalServerError().body("Gagal upload ke Blob Storage");
    }

    let record = FirmwareRecord {
        firmware_id,
        version,
        filename,
        blob_url: format!(
            "https://{}.blob.core.windows.net/{}/{}",
            data.storage_account_name, data.firmware_container_name, blob_name
        ),
        blob_name,
        sha256,
        file_size,
        description: form.description.map(|d| d.into_inner()).unwrap_or_default(),
        uploaded_by: form.uploaded_by.map(|d| d.into_inner()).unwrap_or_default(),
        is_active: false,
        uploaded_at: chrono::Utc::now(),
    };

    match data.firmware_collection.insert_one(&record, None).await {
        Ok(_) => HttpResponse::Ok().json(record),
        Err(e) => {
            log::error!("Simpan metadata firmware gagal: {e}");
            HttpResponse::InternalServerError().body("Gagal simpan metadata firmware")
        }
    }
}

/// GET /api/ota/firmware (admin)
pub async fn list_firmware(req: HttpRequest, data: web::Data<AppState>) -> impl Responder {
    require_admin!(req);
    let opts = mongodb::options::FindOptions::builder()
        .sort(doc! { "uploaded_at": -1 })
        .build();
    match data.firmware_collection.find(None, opts).await {
        Ok(c) => HttpResponse::Ok().json(c.try_collect::<Vec<_>>().await.unwrap_or_default()),
        Err(e) => {
            log::error!("List firmware gagal: {e}");
            HttpResponse::InternalServerError().body("Gagal ambil daftar firmware")
        }
    }
}

/// PUT/POST /api/ota/firmware/{id}/activate (admin): aktifkan 1 firmware & kirim trigger MQTT retained.
pub async fn activate_firmware(
    req: HttpRequest,
    data: web::Data<AppState>,
    path: web::Path<String>,
) -> impl Responder {
    require_admin!(req);
    let id = path.into_inner();
    let fw = match data
        .firmware_collection
        .find_one(doc! { "firmware_id": &id }, None)
        .await
    {
        Ok(Some(fw)) => fw,
        Ok(None) => return HttpResponse::NotFound().body("Firmware tidak ditemukan"),
        Err(e) => {
            log::error!("{e}");
            return HttpResponse::InternalServerError().body("Gagal cari firmware");
        }
    };

    let _ = data
        .firmware_collection
        .update_many(doc! {}, doc! { "$set": { "is_active": false } }, None)
        .await;

    if let Err(e) = data
        .firmware_collection
        .update_one(
            doc! { "firmware_id": &id },
            doc! { "$set": { "is_active": true } },
            None,
        )
        .await
    {
        log::error!("Aktivasi gagal: {e}");
        return HttpResponse::InternalServerError().body("Gagal aktifkan firmware");
    }

    // FIX Bug 2: publish trigger OTA retained ke broker MQTT
    let trigger = json!({
        "event": "ota_available",
        "firmware_id": fw.firmware_id,
        "version": fw.version,
        "sha256": fw.sha256,
        "file_size": fw.file_size
    })
    .to_string();

    if let Err(e) = data
        .mqtt_client
        .publish(&data.ota_trigger_topic, QoS::AtLeastOnce, true, trigger)
        .await
    {
        log::error!("Gagal publish trigger OTA ke MQTT: {e}");
        return HttpResponse::Ok().body(format!(
            "Firmware {} aktif di DB, tetapi gagal publish MQTT: {e}",
            fw.version
        ));
    }

    log::info!(
        "Trigger OTA v{} dikirim ke {}",
        fw.version,
        data.ota_trigger_topic
    );
    HttpResponse::Ok().body(format!(
        "Firmware {} aktif dan trigger OTA dikirim ke MQTT",
        fw.version
    ))
}

/// DELETE /api/ota/firmware/{id} (admin)
pub async fn delete_firmware(
    req: HttpRequest,
    data: web::Data<AppState>,
    path: web::Path<String>,
) -> impl Responder {
    require_admin!(req);
    let id = path.into_inner();
    let fw = match data
        .firmware_collection
        .find_one(doc! { "firmware_id": &id }, None)
        .await
    {
        Ok(Some(fw)) => fw,
        Ok(None) => return HttpResponse::NotFound().body("Firmware tidak ditemukan"),
        Err(e) => {
            log::error!("{e}");
            return HttpResponse::InternalServerError().body("Gagal cari firmware");
        }
    };
    if let Err(e) = data.firmware_container.blob_client(&fw.blob_name).delete().await {
        log::warn!("Hapus blob gagal (lanjut hapus metadata): {e}");
    }
    match data
        .firmware_collection
        .delete_one(doc! { "firmware_id": &id }, None)
        .await
    {
        Ok(_) => HttpResponse::Ok().body(format!("Firmware {id} dihapus")),
        Err(e) => {
            log::error!("{e}");
            HttpResponse::InternalServerError().body("Gagal hapus firmware")
        }
    }
}

/// GET /api/ota/devices (admin)
pub async fn list_devices(req: HttpRequest, data: web::Data<AppState>) -> impl Responder {
    require_admin!(req);
    match data.device_collection.find(None, None).await {
        Ok(c) => HttpResponse::Ok().json(c.try_collect::<Vec<_>>().await.unwrap_or_default()),
        Err(e) => {
            log::error!("List device gagal: {e}");
            HttpResponse::InternalServerError().body("Gagal ambil daftar device")
        }
    }
}

/// GET /api/ota/check?device_id=..&current_version=..
pub async fn check_update(
    data: web::Data<AppState>,
    q: web::Query<OtaCheckQuery>,
) -> impl Responder {
    let _ = data
        .device_collection
        .update_one(
            doc! { "device_id": &q.device_id },
            doc! {
                "$set": { "device_id": &q.device_id, "current_version": &q.current_version, "last_check_at": now_str() },
                "$setOnInsert": { "update_status": "up-to-date" }
            },
            mongodb::options::UpdateOptions::builder().upsert(true).build(),
        )
        .await;

    let none = OtaCheckResponse {
        update_available: false,
        firmware_id: None,
        version: None,
        sha256: None,
        file_size: None,
    };

    let fw = match data
        .firmware_collection
        .find_one(doc! { "is_active": true }, None)
        .await
    {
        Ok(Some(fw)) => fw,
        Ok(None) => return HttpResponse::Ok().json(none),
        Err(e) => {
            log::error!("Cek firmware aktif gagal: {e}");
            return HttpResponse::InternalServerError().body("Gagal cek firmware");
        }
    };

    let current =
        semver::Version::parse(&q.current_version).unwrap_or_else(|_| semver::Version::new(0, 0, 0));
    let latest =
        semver::Version::parse(&fw.version).unwrap_or_else(|_| semver::Version::new(0, 0, 0));

    if latest > current {
        let _ = data
            .device_collection
            .update_one(
                doc! { "device_id": &q.device_id, "update_status": "up-to-date" },
                doc! { "$set": { "update_status": "pending" } },
                None,
            )
            .await;
        HttpResponse::Ok().json(OtaCheckResponse {
            update_available: true,
            firmware_id: Some(fw.firmware_id),
            version: Some(fw.version),
            sha256: Some(fw.sha256),
            file_size: Some(fw.file_size),
        })
    } else {
        let _ = data
            .device_collection
            .update_one(
                doc! { "device_id": &q.device_id, "update_status": { "$in": ["pending", "success"] } },
                doc! { "$set": { "update_status": "up-to-date" } },
                None,
            )
            .await;
        HttpResponse::Ok().json(none)
    }
}

async fn stream_firmware_record(data: &AppState, fw: FirmwareRecord) -> HttpResponse {
    match data
        .firmware_container
        .blob_client(&fw.blob_name)
        .get_content()
        .await
    {
        Ok(bytes) => HttpResponse::Ok()
            .content_type("application/octet-stream")
            .append_header(("X-Firmware-SHA256", fw.sha256))
            .append_header(("X-Firmware-Version", fw.version))
            .body(bytes),
        Err(e) => {
            log::error!("Ambil blob gagal: {e}");
            HttpResponse::BadGateway().body("Gagal ambil firmware dari Blob Storage")
        }
    }
}

/// FIX Bug 1: GET /api/ota/download -> kirim firmware yang sedang aktif
pub async fn download_active_firmware(data: web::Data<AppState>) -> impl Responder {
    match data
        .firmware_collection
        .find_one(doc! { "is_active": true }, None)
        .await
    {
        Ok(Some(fw)) => stream_firmware_record(&data, fw).await,
        Ok(None) => HttpResponse::NotFound().body("Belum ada firmware aktif"),
        Err(e) => {
            log::error!("{e}");
            HttpResponse::InternalServerError().body("Gagal proses download")
        }
    }
}

/// GET /api/ota/download/{firmware_id}
pub async fn download_firmware(
    data: web::Data<AppState>,
    path: web::Path<String>,
) -> impl Responder {
    let id = path.into_inner();
    match data
        .firmware_collection
        .find_one(doc! { "firmware_id": &id }, None)
        .await
    {
        Ok(Some(fw)) => stream_firmware_record(&data, fw).await,
        Ok(None) => HttpResponse::NotFound().body("Firmware tidak ditemukan"),
        Err(e) => {
            log::error!("{e}");
            HttpResponse::InternalServerError().body("Gagal proses download")
        }
    }
}

/// POST /api/ota/confirm
pub async fn confirm_update(
    data: web::Data<AppState>,
    body: web::Json<OtaConfirmBody>,
) -> impl Responder {
    let version = match data
        .firmware_collection
        .find_one(doc! { "firmware_id": &body.firmware_id }, None)
        .await
    {
        Ok(Some(fw)) => fw.version,
        _ => return HttpResponse::NotFound().body("Firmware tidak ditemukan"),
    };
    let ok = body.status == "success";
    let status = if ok { "success" } else { "failed" };
    let mut set = doc! {
        "device_id": &body.device_id,
        "update_status": status,
        "last_check_at": now_str()
    };
    if ok {
        set.insert("current_version", version);
        set.insert("last_update_at", now_str());
    }
    let _ = data
        .device_collection
        .update_one(
            doc! { "device_id": &body.device_id },
            doc! { "$set": set },
            mongodb::options::UpdateOptions::builder().upsert(true).build(),
        )
        .await;
    HttpResponse::Ok().body("Konfirmasi diterima")
}