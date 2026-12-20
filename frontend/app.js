// Ubah ke URL Cloudflare Tunnel (https://...) saat dashboard di-online-kan
const BACKEND_URL = "http://127.0.0.1:8080";

const pageInfo = {
  overview: ["Ringkasan Platform", "Pantau kesehatan data masuk dan tren konsentrasi gas dari ESP32-S3 (Dataset D3)."],
  devices:  ["Perangkat & Firmware", "Status koneksi board ESP32-S3 dan versi firmware yang sedang berjalan."],
  ota:      ["Update Firmware (OTA)", "Upload file .bin ke Azure Blob Storage lalu dorong pembaruan lewat MQTT."],
  alarms:   ["Alarm & Log Error", "Daftar alarm konsentrasi gas, hilang kontak, dan pesan gagal validasi (dead-letter)."]
};

const getApiKey = () => localStorage.getItem("ota_api_key") || "";
const apiKeyInput = document.getElementById("apiKeyInput");
const apiKeyStatus = document.getElementById("apiKeyStatus");
apiKeyInput.value = getApiKey();
if (getApiKey()) apiKeyStatus.textContent = "Key tersimpan di browser";

document.getElementById("saveApiKeyBtn").addEventListener("click", () => {
  const val = apiKeyInput.value.trim();
  localStorage.setItem("ota_api_key", val);
  apiKeyStatus.textContent = val ? "Key tersimpan" : "Key dihapus";
  loadAll();
});

document.getElementById("closeWelcome").addEventListener("click", () => {
  document.getElementById("welcomeStrip").classList.add("hidden");
});

document.getElementById("fwFile").addEventListener("change", (e) => {
  const f = e.target.files[0];
  document.getElementById("fileLabel").innerHTML = f
    ? `File dipilih: <strong>${esc(f.name)}</strong> (${(f.size / 1024).toFixed(1)} KB)`
    : `Klik atau tarik file <strong>.bin</strong> ke sini`;
});

// Navigasi antar halaman
document.querySelectorAll(".nav-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".nav-btn").forEach((b) => b.classList.remove("active"));
    document.querySelectorAll(".page").forEach((p) => p.classList.remove("active"));
    btn.classList.add("active");
    const id = btn.dataset.page;
    document.getElementById(`page-${id}`).classList.add("active");
    document.getElementById("pageTitle").textContent = pageInfo[id][0];
    document.getElementById("pageDesc").textContent = pageInfo[id][1];
  });
});

function esc(s) {
  return String(s ?? "-").replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;"
  }[c]));
}

function emptyRow(cols, msg) {
  return `<tr><td colspan="${cols}" class="empty-cell">${msg}</td></tr>`;
}

function deviceBadge(d) {
  if (d.status === "online") return `<span class="badge badge-green">Online</span>`;
  if (d.alasan === "shutdown") return `<span class="badge badge-blue">Shutdown</span>`;
  return `<span class="badge badge-red">Hilang Kontak</span>`;
}

function otaBadge(state) {
  const s = state || "IDLE";
  if (s === "CONFIRMED") return `<span class="badge badge-green">${esc(s)}</span>`;
  if (s === "FAILED" || s === "ROLLED_BACK") return `<span class="badge badge-red">${esc(s)}</span>`;
  if (["DOWNLOADING", "VERIFYING", "SELF_TEST", "REBOOTING"].includes(s))
    return `<span class="badge badge-amber">${esc(s)}</span>`;
  return `<span class="badge badge-blue">${esc(s)}</span>`;
}

async function apiFetch(path, opts = {}) {
  const headers = Object.assign({}, opts.headers || {});
  const key = getApiKey();
  if (key) headers["X-API-Key"] = key;
  const res = await fetch(`${BACKEND_URL}${path}`, { ...opts, headers });
  if (!res.ok) throw new Error(`${res.status} ${res.statusText}`);
  return res.json();
}

// Grafik Chart.js
const ctx = document.getElementById("gasChart").getContext("2d");
const tealGrad = ctx.createLinearGradient(0, 0, 0, 320);
tealGrad.addColorStop(0, "rgba(45, 212, 191, 0.24)");
tealGrad.addColorStop(1, "rgba(45, 212, 191, 0)");

const amberGrad = ctx.createLinearGradient(0, 0, 0, 320);
amberGrad.addColorStop(0, "rgba(245, 158, 11, 0.20)");
amberGrad.addColorStop(1, "rgba(245, 158, 11, 0)");

const gasChart = new Chart(ctx, {
  type: "line",
  data: {
    labels: [],
    datasets: [
      {
        label: "Ethylene (ppm)",
        data: [],
        borderColor: "#2dd4bf",
        backgroundColor: tealGrad,
        borderWidth: 2,
        fill: true,
        tension: 0.35,
        pointRadius: 2
      },
      {
        label: "CO / CH4 (ppm)",
        data: [],
        borderColor: "#f59e0b",
        backgroundColor: amberGrad,
        borderWidth: 2,
        fill: true,
        tension: 0.35,
        pointRadius: 2
      }
    ]
  },
  options: {
    responsive: true,
    maintainAspectRatio: false,
    interaction: { mode: "index", intersect: false },
    plugins: { legend: { display: false } },
    scales: {
      x: { ticks: { color: "#8b9bb4", font: { size: 11 } }, grid: { color: "rgba(148,163,184,0.08)" } },
      y: { ticks: { color: "#8b9bb4", font: { size: 11 } }, grid: { color: "rgba(148,163,184,0.08)" } }
    }
  }
});

async function loadAll() {
  const connPill = document.getElementById("connPill");
  const now = new Date().toLocaleTimeString("id-ID");

  // D5 Health
  try {
    const h = await apiFetch("/health");
    document.getElementById("kpiReceived").textContent = h.received ?? 0;
    document.getElementById("kpiRejected").textContent = h.rejected ?? 0;
    document.getElementById("kpiDuplicate").textContent = h.duplicate ?? 0;
    connPill.innerHTML = `<span class="dot ok"></span><span>Backend terhubung</span>`;
    document.getElementById("syncTime").textContent = `Diperbarui ${now}`;
  } catch {
    connPill.innerHTML = `<span class="dot err"></span><span>Backend belum terhubung</span>`;
    document.getElementById("syncTime").textContent = `Offline (${now})`;
    document.getElementById("chartEmpty").classList.remove("hidden");
    document.getElementById("devicesBody").innerHTML = emptyRow(7, "Backend belum menyala. Jalankan <code>cargo run</code> di folder <code>backend/</code>.");
    document.getElementById("firmwareBody").innerHTML = emptyRow(6, "Menunggu koneksi ke backend...");
    document.getElementById("otaProgressBody").innerHTML = emptyRow(6, "Menunggu koneksi ke backend...");
    document.getElementById("alarmsBody").innerHTML = emptyRow(5, "Menunggu koneksi ke backend...");
    document.getElementById("deadLettersBody").innerHTML = emptyRow(4, "Menunggu koneksi ke backend...");
    return;
  }

  // D3 Inference History
  try {
    const rows = await apiFetch("/api/inference/history?limit=150");
    if (!rows.length) {
      document.getElementById("chartEmpty").classList.remove("hidden");
    } else {
      document.getElementById("chartEmpty").classList.add("hidden");
      gasChart.data.labels = rows.map((r) => (r.ts || "").slice(11, 19));
      gasChart.data.datasets[0].data = rows.map((r) => r.nilai?.ethylene_ppm ?? null);
      gasChart.data.datasets[1].data = rows.map((r) => r.nilai?.gas_companion_ppm ?? null);
      gasChart.update();
    }
  } catch {
    document.getElementById("chartEmpty").classList.remove("hidden");
  }

  // D6 Alarms & Dead-Letters
  try {
    const alarms = await apiFetch("/api/alarms");
    document.getElementById("kpiAlarms").textContent = alarms.filter((a) => a.active).length;
    document.getElementById("alarmsBody").innerHTML = alarms.length
      ? alarms.map((a) => `
          <tr>
            <td>${esc(a.ts)}</td>
            <td><code>${esc(a.device_id)}</code></td>
            <td><span class="badge ${a.level === "kritis" ? "badge-red" : "badge-amber"}">${esc(a.level)}</span></td>
            <td>${esc(a.alarm_type)}</td>
            <td>${esc(a.message)}</td>
          </tr>
        `).join("")
      : emptyRow(5, "Belum ada alarm tercatat.");

    const dls = await apiFetch("/api/dead-letters");
    document.getElementById("deadLettersBody").innerHTML = dls.length
      ? dls.map((d) => `
          <tr>
            <td>${esc(d.ts)}</td>
            <td><code>${esc(d.topic)}</code></td>
            <td><span class="badge badge-amber">${esc(d.reason)}</span></td>
            <td><code>${esc((d.payload || "").slice(0, 90))}</code></td>
          </tr>
        `).join("")
      : emptyRow(4, "Tidak ada pesan yang ditolak.");
  } catch {}

  // D1, D2, D4 (butuh X-API-Key)
  if (!getApiKey()) {
    const msg = "Masukkan <strong>OTA Admin API Key</strong> di pojok kiri bawah untuk memuat data ini.";
    document.getElementById("devicesBody").innerHTML = emptyRow(7, msg);
    document.getElementById("firmwareBody").innerHTML = emptyRow(6, msg);
    document.getElementById("otaProgressBody").innerHTML = emptyRow(6, msg);
    return;
  }

  try {
    const devices = await apiFetch("/api/ota/devices");
    document.getElementById("devOnline").textContent = devices.filter((d) => d.status === "online").length;
    document.getElementById("devShutdown").textContent = devices.filter((d) => d.status !== "online" && d.alasan === "shutdown").length;
    document.getElementById("devWill").textContent = devices.filter((d) => d.status !== "online" && d.alasan === "will").length;

    document.getElementById("devicesBody").innerHTML = devices.length
      ? devices.map((d) => `
          <tr>
            <td><code>${esc(d.device_id)}</code></td>
            <td>${deviceBadge(d)}</td>
            <td>${esc(d.alasan)}</td>
            <td><strong>${esc(d.fw_version)}</strong></td>
            <td>${esc(d.slot_aktif)}</td>
            <td><span class="badge badge-muted">${esc(d.mode)}</span></td>
            <td>${esc(d.last_seen)}</td>
          </tr>
        `).join("")
      : emptyRow(7, "Belum ada perangkat yang mengirim data.");

    document.getElementById("otaProgressBody").innerHTML = devices.length
      ? devices.map((d) => {
          const recv = d.ota_chunk_diterima ?? 0;
          const total = d.ota_chunk_total ?? 0;
          const pct = total > 0 ? Math.min(100, Math.round((recv / total) * 100)) : 0;
          return `
            <tr>
              <td><code>${esc(d.device_id)}</code></td>
              <td><code>${esc(d.ota_campaign_id)}</code></td>
              <td>${otaBadge(d.ota_state)}</td>
              <td>
                <div class="prog">
                  <div class="prog-track"><div class="prog-bar" style="width:${pct}%"></div></div>
                  <span>${recv}/${total}</span>
                </div>
              </td>
              <td>${esc(d.ota_target_fw)}</td>
              <td>${esc(d.ota_alasan)}</td>
            </tr>
          `;
        }).join("")
      : emptyRow(6, "Belum ada kampanye OTA yang berjalan.");
  } catch {
    document.getElementById("devicesBody").innerHTML = emptyRow(7, "API Key tidak cocok atau gagal memuat data perangkat.");
  }

  try {
    const fws = await apiFetch("/api/ota/firmware");
    document.getElementById("firmwareBody").innerHTML = fws.length
      ? fws.map((f) => `
          <tr>
            <td><strong>${esc(f.version)}</strong></td>
            <td>${esc(f.version_code)}</td>
            <td>${(f.size_bytes / 1024).toFixed(1)} KB</td>
            <td><code>${esc((f.sha256 || "").slice(0, 12))}...</code></td>
            <td>${f.is_active ? `<span class="badge badge-green">Aktif</span>` : `<span class="badge badge-muted">Arsip</span>`}</td>
            <td>
              <div class="row-actions">
                <button class="btn btn-primary btn-sm" onclick="activateFw('${esc(f.firmware_id)}')">Kirim OTA</button>
                <button class="btn btn-danger btn-sm" onclick="deleteFw('${esc(f.firmware_id)}')">Hapus</button>
              </div>
            </td>
          </tr>
        `).join("")
      : emptyRow(6, "Belum ada firmware di cloud. Upload file <code>.bin</code> melalui form di atas.");
  } catch {}
}

window.activateFw = async (id) => {
  const device_id = document.getElementById("targetDeviceId").value.trim();
  const allow_downgrade = document.getElementById("allowDowngrade").checked;
  if (!device_id) return alert("Isi Device ID target terlebih dahulu.");
  try {
    const res = await apiFetch(`/api/ota/firmware/${id}/activate`, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ device_id, allow_downgrade })
    });
    alert(`OTA dimulai: ${res.campaign_id} (${res.chunk_count} chunk) ke ${res.device_id}`);
    loadAll();
  } catch (e) {
    alert(`Gagal mengirim OTA: ${e.message}`);
  }
};

window.deleteFw = async (id) => {
  if (!confirm("Hapus firmware ini dari Azure Blob Storage dan database?")) return;
  try {
    await apiFetch(`/api/ota/firmware/${id}`, { method: "DELETE" });
    loadAll();
  } catch (e) {
    alert(`Gagal menghapus: ${e.message}`);
  }
};

document.getElementById("uploadForm").addEventListener("submit", async (e) => {
  e.preventDefault();
  const file = document.getElementById("fwFile").files[0];
  if (!file) return;
  const fd = new FormData();
  fd.append("file", file);
  fd.append("version", document.getElementById("fwVersion").value.trim());
  fd.append("version_code", document.getElementById("fwVersionCode").value.trim());
  fd.append("changelog", document.getElementById("fwChangelog").value.trim());

  try {
    await apiFetch("/api/ota/upload", { method: "POST", body: fd });
    alert("Firmware berhasil di-upload ke Azure Blob Storage.");
    e.target.reset();
    document.getElementById("fileLabel").innerHTML = `Klik atau tarik file <strong>.bin</strong> ke sini`;
    loadAll();
  } catch (err) {
    alert(`Gagal upload: ${err.message}`);
  }
});

document.getElementById("refreshBtn").addEventListener("click", loadAll);
loadAll();
setInterval(loadAll, 10000);