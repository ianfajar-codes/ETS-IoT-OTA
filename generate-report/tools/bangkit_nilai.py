import argparse
import hashlib
import json
from pathlib import Path


def tex_escape(val: str) -> str:
    """Netralkan karakter khusus LaTeX untuk mencegah template injection."""
    replacements = {
        "\\": r"\textbackslash{}",
        "&": r"\&", "%": r"\%", "$": r"\$", "#": r"\#",
        "_": r"\_", "{": r"\{", "}": r"\}",
        "~": r"\textasciitilde{}", "^": r"\textasciicircum{}",
    }
    return "".join(replacements.get(ch, ch) for ch in str(val))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--stat", required=True)
    ap.add_argument("--keluar", required=True)
    args = ap.parse_args()

    stat_path = Path(args.stat)
    raw = stat_path.read_bytes()
    stat_hash = hashlib.sha256(raw).hexdigest()
    data = json.loads(raw.decode("utf-8"))

    mapping = {
        "periodeAwal": data.get("periode_awal", "0000-00-00"),
        "periodeAkhir": data.get("periode_akhir", "0000-00-00"),
        "waktuBangkit": data.get("waktu_bangkit", "-"),
        "versiPembangkit": data.get("versi_pembangkit", "1.0.0"),
        "barisDihitung": data.get("baris_dihitung", 0),
        "jumlahPerangkat": data.get("jumlah_perangkat", 0),
        "pesanDiterima": data.get("pesan_diterima", 0),
        "pesanDitolak": data.get("pesan_ditolak", 0),
        "pesanDuplikat": data.get("pesan_duplikat", 0),
        "lajuPenolakan": data.get("laju_penolakan", "0.00"),
        "proporsiDaring": data.get("proporsi_daring", "0.0"),
        "episodeLuring": data.get("episode_luring", 0),
        "ethMean": data.get("eth_mean", "0.00"),
        "ethStd": data.get("eth_std", "0.00"),
        "ethMin": data.get("eth_min", "0.00"),
        "ethMax": data.get("eth_max", "0.00"),
        "coMean": data.get("co_mean", "0.00"),
        "coStd": data.get("co_std", "0.00"),
        "coMin": data.get("co_min", "0.00"),
        "coMax": data.get("co_max", "0.00"),
        "latMedian": data.get("lat_median", "0.00"),
        "latP95": data.get("lat_p95", "0.00"),
        "latMax": data.get("lat_max", "0.00"),
        "otaSasaran": data.get("ota_sasaran", 0),
        "otaBerhasil": data.get("ota_berhasil", 0),
        "otaGagal": data.get("ota_gagal", 0),
        "otaRollback": data.get("ota_rollback", 0),
        "ujiNama": data.get("uji_nama", "-"),
        "ujiP": data.get("uji_p", "N/A"),
        "ujiEfek": data.get("uji_efek", "N/A"),
        "hashStat": stat_hash[:16],
    }

    lines = ["% DIBANGKITKAN OTOMATIS OLEH tools/bangkit_nilai.py. JANGAN DIEDIT MANUAL."]
    for key, val in mapping.items():
        lines.append(f"\\newcommand{{\\{key}}}{{{tex_escape(val)}}}")
    Path(args.keluar).write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()