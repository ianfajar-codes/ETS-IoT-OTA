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

    lines = [
        "% DIBANGKITKAN OTOMATIS OLEH tools/bangkit_nilai.py. JANGAN DIEDIT MANUAL.",
        f"\\newcommand{{\\periodeAwal}}{{{tex_escape(data.get('periode_awal', '0000-00-00'))}}}",
        f"\\newcommand{{\\periodeAkhir}}{{{tex_escape(data.get('periode_akhir', '0000-00-00'))}}}",
        f"\\newcommand{{\\jumlahPerangkat}}{{{tex_escape(data.get('jumlah_perangkat', 0))}}}",
        f"\\newcommand{{\\pesanDiterima}}{{{tex_escape(data.get('pesan_diterima', 0))}}}",
        f"\\newcommand{{\\pesanDitolak}}{{{tex_escape(data.get('pesan_ditolak', 0))}}}",
        f"\\newcommand{{\\pesanDuplikat}}{{{tex_escape(data.get('pesan_duplikat', 0))}}}",
        f"\\newcommand{{\\lajuPenolakan}}{{{tex_escape(data.get('laju_penolakan', '0.00'))}}}",
        f"\\newcommand{{\\hashStat}}{{{tex_escape(stat_hash[:16])}}}",
    ]
    Path(args.keluar).write_text("\n".join(lines) + "\n", encoding="utf-8")

if __name__ == "__main__":
    main()