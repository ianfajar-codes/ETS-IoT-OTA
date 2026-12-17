const BACKEND_URL = "http://127.0.0.1:8080";
document.getElementById("backendLabel").textContent = BACKEND_URL;

const PALETTE = ["#38bdf8", "#2dd4bf", "#f472b6", "#fbbf24", "#a78bfa"];
const state = {
  connected: true,
  page: "historis",
  adminKey: "",
  devices: [],
  colors: {},
  activeDevices: new Set(),
  rawHistory: [],
  lastRealtime: [],
};

// Escape HTML agar aman dari XSS / karakter khusus
function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;"
  }[c]));
}

function authHeaders() {
  return { "X-API-Key": state.adminKey };
}

function setStatus(ok, text) {
  const dot = document.getElementById("statusDot");
  dot.className = "dot " + (ok ? "ok" : "err");
  document.getElementById("globalStatus").textContent = text;
}

function fmtBytes(b) {
  if (!b) return "0 B";
  const u = ["B", "KB", "MB", "GB"];
  const i = Math.floor(Math.log(b) / Math.log(1024));
  return `${(b / Math.pow(1024, i)).toFixed(2)} ${u[i]}`;
}

function fmtDate(iso) {
  return iso ? new Date(iso).toLocaleString("id-ID", {
    day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit"
  }) : "-";
}

// Clock & Admin Key
setInterval(() => {
  document.getElementById("clockDisplay").textContent = new Date().toLocaleTimeString("id-ID") + " WIB";
}, 1000);

document.getElementById("adminKeyInput").addEventListener("input", (e) => {
  state.adminKey = e.target.value;
});

document.getElementById("btnConnect").addEventListener("click", (e) => {
  state.connected = !state.connected;
  e.target.textContent = state.connected ? "Pause Koneksi" : "Sambung Lagi";
  if (state.connected) refreshCurrentPage();
  else setStatus(false, "Koneksi dijeda");
});

// Navigasi Halaman
const pageTitles = {
  historis: "Grafik Historis Sensor & Inferensi",
  realtime: "Monitoring Data Realtime",
  ota: "OTA Manager & Azure Blob Registry",
  laporan: "Laporan PDF Otomatis (gnuplot + LaTeX)",
};

document.querySelectorAll(".nav-item").forEach((btn) => {
  btn.addEventListener("click", () => {
    state.page = btn.dataset.page;
    document.querySelectorAll(".nav-item").forEach((b) => b.classList.remove("active"));
    document.querySelectorAll(".page").forEach((p) => p.classList.remove("active"));
    btn.classList.add("active");
    document.getElementById(`page-${state.page}`).classList.add("active");
    document.getElementById("pageTitle").textContent = pageTitles[state.page];
    if (state.connected) refreshCurrentPage();
  });
});

function refreshCurrentPage() {
  if (state.page === "historis") loadHistory();
  if (state.page === "realtime") loadRealtime();
  if (state.page === "ota") { loadFirmwares(); loadOtaDevices(); }
}

// Chart.js Historis
const historyChart = new Chart(document.getElementById("historyChart"), {
  type: "line",
  data: { datasets: [] },
  options: {
    responsive: true,
    maintainAspectRatio: false,
    animation: false,
    parsing: false,
    scales: {
      x: { type: "time", time: { tooltipFormat: "HH:mm:ss" }, ticks: { color: "#8fa0b5" }, grid: { color: "#1c2838" } },
      y: { ticks: { color: "#8fa0b5" }, grid: { color: "#1c2838" } },
    },
    plugins: { legend: { labels: { color: "#cbd5e1" } } },
  },
});

function syncDevices(records) {
  let changed = false;
  records.forEach((r) => {
    if (!state.devices.includes(r.device_id)) {
      state.devices.push(r.device_id);
      state.colors[r.device_id] = PALETTE[(state.devices.length - 1) % PALETTE.length];
      state.activeDevices.add(r.device_id);
      changed = true;
    }
  });
  if (changed) renderDeviceChips();
}

function renderDeviceChips() {
  const wrap = document.getElementById("deviceFilters");
  wrap.innerHTML = state.devices.map((id) => `
    <label class="chip">
      <input type="checkbox" data-id="${esc(id)}" ${state.activeDevices.has(id) ? "checked" : ""} />
      <span class="dot" style="background:${state.colors[id]}"></span>
      <span>${esc(id)}</span>
    </label>
  `).join("");
  wrap.querySelectorAll("input").forEach((cb) => {
    cb.addEventListener("change", () => {
      if (cb.checked) state.activeDevices.add(cb.dataset.id);
      else state.activeDevices.delete(cb.dataset.id);
      renderHistoryChart();
    });
  });
}

function renderHistoryChart() {
  const datasets = [];
  state.devices.filter((id) => state.activeDevices.has(id)).forEach((id) => {
    const rows = state.rawHistory.filter((r) => r.device_id === id);
    datasets.push({
      label: `${id} - Temp (°C)`,
      data: rows.map((r) => ({ x: new Date(r.timestamp), y: r.temperature })),
      borderColor: state.colors[id], borderWidth: 2, pointRadius: 1.5, tension: 0.25,
    });
    datasets.push({
      label: `${id} - Humid (%)`,
      data: rows.map((r) => ({ x: new Date(r.timestamp), y: r.humidity })),
      borderColor: state.colors[id], borderWidth: 2, borderDash: [5, 4], pointRadius: 1.5, tension: 0.25,
    });
  });
  historyChart.data.datasets = datasets;
  historyChart.update();
}

async function loadHistory() {
  const limit = document.getElementById("historyLimit").value;
  try {
    const res = await fetch(`${BACKEND_URL}/api/inference/history?limit=${limit}`);
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    state.rawHistory = await res.json();
    syncDevices(state.rawHistory);
    setStatus(true, "Terhubung ke backend");
    const last = state.rawHistory[state.rawHistory.length - 1];
    document.getElementById("kpiTotal").textContent = state.rawHistory.length;
    document.getElementById("kpiDevices").textContent = state.devices.length;
    document.getElementById("kpiTemp").textContent = last ? `${Number(last.temperature).toFixed(1)} °C` : "-";
    document.getElementById("kpiHum").textContent = last ? `${Number(last.humidity).toFixed(1)} %` : "-";
    document.getElementById("historyStatus").textContent = `Diperbarui: ${new Date().toLocaleTimeString("id-ID")}`;
    renderHistoryChart();
  } catch (err) {
    setStatus(false, "Gagal konek backend");
    document.getElementById("historyStatus").textContent = `Gagal muat histori: ${err.message}`;
  }
}

async function loadRealtime() {
  const grid = document.getElementById("realtimeGrid");
  try {
    const res = await fetch(`${BACKEND_URL}/api/inference/latest-per-device`);
    if (!res.ok) throw new Error(`HTTP ${res.status}`);
    const rows = await res.json();
    state.lastRealtime = rows;
    setStatus(true, "Terhubung ke backend");
    grid.innerHTML = rows.length === 0
      ? `<p class="muted-note">Belum ada data masuk dari ESP32-S3.</p>`
      : rows.map((r) => `
        <div class="device-card" style="border-left-color:${state.colors[r.device_id] || '#38bdf8'}">
          <div class="device-top">
            <strong>${esc(r.device_id)}</strong>
            <span class="pill ok">${esc(r.prediction || "OK")}</span>
          </div>
          <div class="metrics-3">
            <div class="metric-box"><small>Temp</small><strong>${Number(r.temperature).toFixed(1)}°C</strong></div>
            <div class="metric-box"><small>Humid</small><strong>${Number(r.humidity).toFixed(1)}%</strong></div>
            <div class="metric-box"><small>FW</small><strong>${r.fw_version ? "v" + esc(r.fw_version) : "-"}</strong></div>
          </div>
          <p class="muted-note">Update: ${fmtDate(r.timestamp)}</p>
        </div>
      `).join("");
  } catch (err) {
    setStatus(false, "Gagal konek backend");
    grid.innerHTML = `<p class="muted-note" style="color:#f87171">Gagal muat realtime: ${esc(err.message)}</p>`;
  }
}

// Export CSV
function downloadCSV(rows, filename) {
  if (!rows.length) return alert("Belum ada data untuk diekspor.");
  const header = "timestamp,device_id,temperature,humidity,fw_version\n";
  const body = rows.map((r) =>
    `${r.timestamp},${r.device_id},${r.temperature},${r.humidity},${r.fw_version ?? ""}`
  ).join("\n");
  const blob = new Blob([header + body], { type: "text/csv;charset=utf-8;" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = filename;
  a.click();
}

// OTA Upload Dropzone
const dropZone = document.getElementById("dropZone");
const otaFile = document.getElementById("otaFile");
dropZone.addEventListener("click", () => otaFile.click());
otaFile.addEventListener("change", () => {
  if (otaFile.files[0]) document.getElementById("otaFileName").textContent = otaFile.files[0].name;
});
["dragenter", "dragover"].forEach((ev) => dropZone.addEventListener(ev, (e) => {
  e.preventDefault(); dropZone.classList.add("drag");
}));
["dragleave", "drop"].forEach((ev) => dropZone.addEventListener(ev, (e) => {
  e.preventDefault(); dropZone.classList.remove("drag");
}));
dropZone.addEventListener("drop", (e) => {
  if (e.dataTransfer.files[0]) {
    otaFile.files = e.dataTransfer.files;
    document.getElementById("otaFileName").textContent = e.dataTransfer.files[0].name;
  }
});

document.getElementById("formOtaUpload").addEventListener("submit", async (e) => {
  e.preventDefault();
  const status = document.getElementById("otaUploadStatus");
  const btn = document.getElementById("btnOtaUpload");
  if (!otaFile.files[0]) return alert("Pilih file .bin terlebih dahulu.");
  const fd = new FormData();
  fd.append("file", otaFile.files[0]);
  fd.append("version", document.getElementById("otaVersion").value);
  fd.append("description", document.getElementById("otaNotes").value);
  fd.append("uploaded_by", document.getElementById("otaUploader").value);
  btn.disabled = true; btn.textContent = "Uploading..."; status.textContent = "";
  try {
    const res = await fetch(`${BACKEND_URL}/api/ota/upload`, {
      method: "POST", headers: authHeaders(), body: fd,
    });
    if (!res.ok) throw new Error(await res.text() || `HTTP ${res.status}`);
    status.style.color = "#4ade80";
    status.textContent = "Upload firmware berhasil ke Azure Blob!";
    e.target.reset();
    document.getElementById("otaFileName").innerHTML = "Klik atau tarik file <strong>.bin</strong> ke sini";
    loadFirmwares();
  } catch (err) {
    status.style.color = "#f87171";
    status.textContent = `Gagal: ${err.message}`;
  } finally {
    btn.disabled = false; btn.textContent = "Upload Firmware";
  }
});

async function loadFirmwares() {
  const tbody = document.getElementById("firmwareTableBody");
  if (!state.adminKey) {
    tbody.innerHTML = `<tr><td colspan="5" class="muted-note">Isi Admin API Key di sidebar kiri dulu.</td></tr>`;
    return;
  }
  try {
    const res = await fetch(`${BACKEND_URL}/api/ota/firmware`, { headers: authHeaders() });
    if (!res.ok) throw new Error(res.status === 401 ? "Admin Key salah" : `HTTP ${res.status}`);
    const list = await res.json();
    tbody.innerHTML = list.length === 0
      ? `<tr><td colspan="5" class="muted-note">Belum ada firmware di registry.</td></tr>`
      : list.map((fw) => `
        <tr>
          <td><strong>v${esc(fw.version)}</strong></td>
          <td><code>${esc(fw.filename)}</code><br><small style="color:#8fa0b5">${esc((fw.sha256 || "").slice(0, 12))}...</small></td>
          <td>${fmtBytes(fw.file_size)}<br><small style="color:#8fa0b5">${esc(fw.uploaded_by)} &bull; ${fmtDate(fw.uploaded_at)}</small></td>
          <td><span class="pill ${fw.is_active ? "ok" : "muted"}">${fw.is_active ? "aktif" : "arsip"}</span></td>
          <td>
            ${!fw.is_active ? `<button class="btn btn-success btn-sm" data-act="${esc(fw.firmware_id)}">Aktifkan</button>` : ""}
            <button class="btn btn-danger btn-sm" data-del="${esc(fw.firmware_id)}">Hapus</button>
          </td>
        </tr>
      `).join("");
    tbody.querySelectorAll("[data-act]").forEach((b) => b.addEventListener("click", () => activateFw(b.dataset.act)));
    tbody.querySelectorAll("[data-del]").forEach((b) => b.addEventListener("click", () => deleteFw(b.dataset.del)));
  } catch (err) {
    tbody.innerHTML = `<tr><td colspan="5" style="color:#f87171">Gagal: ${esc(err.message)}</td></tr>`;
  }
}

async function activateFw(id) {
  if (!confirm("Aktifkan firmware ini untuk OTA?")) return;
  const res = await fetch(`${BACKEND_URL}/api/ota/firmware/${id}/activate`, { method: "PUT", headers: authHeaders() });
  if (!res.ok) return alert(await res.text());
  loadFirmwares(); loadOtaDevices();
}

async function deleteFw(id) {
  if (!confirm("Hapus firmware ini dari database dan Blob Storage?")) return;
  const res = await fetch(`${BACKEND_URL}/api/ota/firmware/${id}`, { method: "DELETE", headers: authHeaders() });
  if (!res.ok) return alert(await res.text());
  loadFirmwares();
}

async function loadOtaDevices() {
  const grid = document.getElementById("otaDeviceGrid");
  if (!state.adminKey) {
    grid.innerHTML = `<p class="muted-note">Isi Admin API Key di sidebar kiri dulu.</p>`;
    return;
  }
  try {
    const res = await fetch(`${BACKEND_URL}/api/ota/devices`, { headers: authHeaders() });
    if (!res.ok) throw new Error(res.status === 401 ? "Admin Key salah" : `HTTP ${res.status}`);
    const list = await res.json();
    grid.innerHTML = list.length === 0
      ? `<p class="muted-note">Belum ada perangkat terdaftar.</p>`
      : list.map((d) => {
        const st = d.update_status || "unknown";
        const cls = ["success", "up-to-date", "verified"].includes(st) ? "ok"
          : ["pending", "downloading"].includes(st) ? "warn" : "danger";
        return `
          <div class="device-card">
            <div class="device-top">
              <strong>${esc(d.device_id)}</strong>
              <span class="pill ${cls}">${esc(st)}</span>
            </div>
            <p class="muted-note">Versi: <strong>v${esc(d.current_version || "?")}</strong></p>
            <p class="muted-note">Check: ${fmtDate(d.last_check_at)}</p>
            <p class="muted-note">Update: ${fmtDate(d.last_update_at)}</p>
          </div>`;
      }).join("");
  } catch (err) {
    grid.innerHTML = `<p class="muted-note" style="color:#f87171">Gagal: ${esc(err.message)}</p>`;
  }
}

// Laporan Otomatis (siap dihubungkan ke endpoint POST /api/report/generate)
const today = new Date().toISOString().slice(0, 10);
document.getElementById("repEnd").value = today;
document.getElementById("repStart").value = today;
function updateRepCmd() {
  const a = document.getElementById("repStart").value || "2026-12-01";
  const b = document.getElementById("repEnd").value || today;
  document.getElementById("reportCmd").textContent = `./jalankan.sh ${a} ${b}`;
}
document.getElementById("repStart").addEventListener("change", updateRepCmd);
document.getElementById("repEnd").addEventListener("change", updateRepCmd);

document.getElementById("btnGenReport").addEventListener("click", async () => {
  const a = document.getElementById("repStart").value;
  const b = document.getElementById("repEnd").value;
  const msg = document.getElementById("reportStatus");
  msg.style.color = "#38bdf8";
  msg.textContent = "Meminta server menjalankan jalankan.sh...";
  try {
    const res = await fetch(`${BACKEND_URL}/api/report/generate?start=${a}&end=${b}`, {
      method: "POST", headers: authHeaders(),
    });
    if (!res.ok) throw new Error("Endpoint /api/report/generate belum ditambahkan di backend.");
    msg.style.color = "#4ade80";
    msg.textContent = "Laporan PDF berhasil dibangkitkan!";
  } catch (err) {
    msg.style.color = "#f59e0b";
    msg.textContent = `${err.message} Jalankan perintah manual di samping.`;
  }
});

// Event Buttons & Auto-refresh
document.getElementById("historyLimit").addEventListener("change", loadHistory);
document.getElementById("btnRefreshHistory").addEventListener("click", loadHistory);
document.getElementById("btnExportHistory").addEventListener("click", () => downloadCSV(state.rawHistory, "telemetry_historis_5c.csv"));
document.getElementById("btnExportRealtime").addEventListener("click", () => downloadCSV(state.lastRealtime, "telemetry_realtime_5c.csv"));
document.getElementById("btnRefreshOtaDevices").addEventListener("click", loadOtaDevices);
document.getElementById("btnRefreshFw").addEventListener("click", loadFirmwares);

loadHistory();
setInterval(() => { if (state.connected && state.page === "realtime") loadRealtime(); }, 2000);
setInterval(() => { if (state.connected && state.page === "historis") loadHistory(); }, 5000);
setInterval(() => { if (state.connected && state.page === "ota") loadOtaDevices(); }, 5000);