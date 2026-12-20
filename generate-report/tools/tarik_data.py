import argparse
import json
import os
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from dotenv import load_dotenv
from pymongo import MongoClient
from scipy import stats


def parse_iso(ts_str: str):
    if not ts_str:
        return None
    try:
        return datetime.fromisoformat(str(ts_str).replace("Z", "+00:00"))
    except ValueError:
        return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--awal", required=True, help="YYYY-MM-DD")
    ap.add_argument("--akhir", required=True, help="YYYY-MM-DD")
    ap.add_argument("--stat", default="hasil/stat.json")
    ap.add_argument("--dat-dir", default="dat")
    args = ap.parse_args()

    # Baca .env lokal, atau fallback ke ../backend/.env
    if Path(".env").exists():
        load_dotenv(".env")
    elif Path("../backend/.env").exists():
        load_dotenv("../backend/.env")

    conn_str = os.getenv("COSMOS_CONNECTION_STRING", "").strip()
    db_name = os.getenv("COSMOS_DB_NAME", "enose_d3").strip()
    if not conn_str:
        raise SystemExit(
            "COSMOS_CONNECTION_STRING belum diisi di .env atau ../backend/.env"
        )

    client = MongoClient(conn_str)
    db = client[db_name]

    t_awal = f"{args.awal}T00:00:00"
    t_akhir = f"{args.akhir}T23:59:59"

    # 1. Tarik inferensi non-sintetis saja (synthetic == false)
    inf_cursor = db["telemetry_inference"].find(
        {
            "synthetic": False,
            "ts": {"$gte": t_awal, "$lte": t_akhir},
        }
    )
    inf_rows = list(inf_cursor)

    # Dead-letters dalam rentang waktu
    dl_count = db["dead_letters"].count_documents(
        {"ts": {"$gte": t_awal, "$lte": t_akhir}}
    )
    # Perangkat & alarm
    devices = list(db["devices"].find({}))
    alarms = list(db["alarms"].find({"ts": {"$gte": t_awal, "$lte": t_akhir}}))

    # Deduplikasi (device_id, msg_id) jika ada duplikat historis
    seen_pairs = set()
    dup_count = 0
    valid_rows = []
    for r in inf_rows:
        key = (r.get("device_id"), r.get("msg_id"))
        if key in seen_pairs:
            dup_count += 1
        else:
            seen_pairs.add(key)
            valid_rows.append(r)

    diterima = len(valid_rows)
    total_masuk = diterima + dl_count
    laju_tolak = (dl_count / total_masuk * 100.0) if total_masuk > 0 else 0.0

    # 2. Ketersediaan perangkat (estimasi dari jumlah perangkat online/offline)
    dev_ids = sorted({r.get("device_id", "unknown") for r in valid_rows} | {d.get("device_id", "unknown") for d in devices})
    dev_online = sum(1 for d in devices if d.get("status") == "online")
    proporsi_daring = (dev_online / len(devices) * 100.0) if devices else 0.0
    episode_luring = sum(1 for a in alarms if a.get("alarm_type") == "offline_will")

    # 3. Sebaran hasil inferensi Dataset D3 per gas
    eth_vals = []
    co_vals = []
    eth_by_dev = defaultdict(list)
    latencies_ms = []

    dat_dir = Path(args.dat_dir)
    dat_dir.mkdir(parents=True, exist_ok=True)

    for r in valid_rows:
        nilai = r.get("nilai") or {}
        eth = nilai.get("ethylene_ppm")
        co = nilai.get("gas_companion_ppm")
        did = r.get("device_id", "unknown")
        if eth is not None:
            eth_vals.append(float(eth))
            eth_by_dev[did].append(float(eth))
        if co is not None:
            co_vals.append(float(co))

        # Latensi ujung-ke-ujung (ms): received_at - ts (fallback ke latensi_inferensi_us / 1000)
        t_pub = parse_iso(r.get("ts"))
        t_rec = parse_iso(r.get("received_at"))
        if t_pub and t_rec:
            diff_ms = (t_rec - t_pub).total_seconds() * 1000.0
            if 0 <= diff_ms <= 60000:
                latencies_ms.append(diff_ms)
        elif r.get("latensi_inferensi_us") is not None:
            latencies_ms.append(float(r["latensi_inferensi_us"]) / 1000.0)

    def ringkas(arr):
        if not arr:
            return {"mean": 0.0, "std": 0.0, "min": 0.0, "max": 0.0}
        a = np.array(arr, dtype=float)
        return {
            "mean": round(float(np.mean(a)), 2),
            "std": round(float(np.std(a)), 2),
            "min": round(float(np.min(a)), 2),
            "max": round(float(np.max(a)), 2),
        }

    eth_stat = ringkas(eth_vals)
    co_stat = ringkas(co_vals)

    # Tulis dat/inferensi_sebar.dat untuk gnuplot (indeks ethylene_ppm gas_companion_ppm)
    with open(dat_dir / "inferensi_sebar.dat", "w", encoding="utf-8") as f:
        f.write("# idx ethylene_ppm gas_companion_ppm\n")
        limit = min(len(eth_vals), len(co_vals))
        for i in range(limit):
            f.write(f"{i} {eth_vals[i]:.4f} {co_vals[i]:.4f}\n")
        if limit == 0:
            f.write("0 0 0\n")

    # 4. Kelatenan ujung ke ujung (median, p95, max, dan kurva CDF)
    if latencies_ms:
        lat_sorted = np.sort(np.array(latencies_ms, dtype=float))
        lat_med = round(float(np.median(lat_sorted)), 2)
        lat_p95 = round(float(np.percentile(lat_sorted, 95)), 2)
        lat_max = round(float(np.max(lat_sorted)), 2)
        with open(dat_dir / "latensi_cdf.dat", "w", encoding="utf-8") as f:
            n = len(lat_sorted)
            for idx, val in enumerate(lat_sorted, start=1):
                f.write(f"{val:.2f} {idx / n:.4f}\n")
    else:
        lat_med = lat_p95 = lat_max = 0.0
        (dat_dir / "latensi_cdf.dat").write_text("0 0.0\n0 1.0\n", encoding="utf-8")

    # 5. Kampanye OTA
    state_counter = Counter(d.get("ota_state", "IDLE") for d in devices if d.get("ota_campaign_id"))
    ota_sasaran = sum(1 for d in devices if d.get("ota_campaign_id"))
    ota_berhasil = state_counter.get("CONFIRMED", 0)
    ota_gagal = state_counter.get("FAILED", 0)
    ota_rollback = state_counter.get("ROLLED_BACK", 0)

    # 6. Pembandingan antarperangkat (Welch's t-test pada ethylene_ppm jika >= 2 perangkat)
    uji_nama = "Welch t-test (tidak cukup perangkat)"
    uji_p = "N/A"
    uji_efek = "N/A"
    active_devs = [k for k, v in eth_by_dev.items() if len(v) >= 2]
    if len(active_devs) >= 2:
        g1 = np.array(eth_by_dev[active_devs[0]], dtype=float)
        g2 = np.array(eth_by_dev[active_devs[1]], dtype=float)
        _, p_val = stats.ttest_ind(g1, g2, equal_var=False)
        pooled = np.sqrt((np.var(g1, ddof=1) + np.var(g2, ddof=1)) / 2.0)
        cohen_d = (np.mean(g1) - np.mean(g2)) / pooled if pooled > 0 else 0.0
        uji_nama = f"Welch t-test ({active_devs[0]} vs {active_devs[1]})"
        uji_p = f"{p_val:.4f}"
        uji_efek = f"{cohen_d:.3f} (Cohen's d)"

    stat_out = {
        "periode_awal": args.awal,
        "periode_akhir": args.akhir,
        "waktu_bangkit": datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S UTC"),
        "versi_pembangkit": "1.0.0",
        "baris_dihitung": diterima + dl_count,
        "jumlah_perangkat": len(dev_ids),
        # 1. Kesehatan penerimaan
        "pesan_diterima": diterima,
        "pesan_ditolak": dl_count,
        "pesan_duplikat": dup_count,
        "laju_penolakan": f"{laju_tolak:.2f}",
        # 2. Ketersediaan perangkat
        "proporsi_daring": f"{proporsi_daring:.1f}",
        "episode_luring": episode_luring,
        # 3. Sebaran inferensi D3
        "eth_mean": eth_stat["mean"],
        "eth_std": eth_stat["std"],
        "eth_min": eth_stat["min"],
        "eth_max": eth_stat["max"],
        "co_mean": co_stat["mean"],
        "co_std": co_stat["std"],
        "co_min": co_stat["min"],
        "co_max": co_stat["max"],
        # 4. Kelatenan ujung ke ujung
        "lat_median": lat_med,
        "lat_p95": lat_p95,
        "lat_max": lat_max,
        # 5. Kampanye OTA
        "ota_sasaran": ota_sasaran,
        "ota_berhasil": ota_berhasil,
        "ota_gagal": ota_gagal,
        "ota_rollback": ota_rollback,
        # 6. Pembandingan antarperangkat
        "uji_nama": uji_nama,
        "uji_p": uji_p,
        "uji_efek": uji_efek,
    }

    stat_path = Path(args.stat)
    stat_path.parent.mkdir(parents=True, exist_ok=True)
    stat_path.write_text(json.dumps(stat_out, indent=2), encoding="utf-8")
    print(f"Data berhasil ditarik dari Cosmos DB ({db_name}) -> {stat_path}")


if __name__ == "__main__":
    main()