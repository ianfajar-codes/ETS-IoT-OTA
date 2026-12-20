#!/usr/bin/env bash
# Pemakaian: ./jalankan.sh 2026-12-01 2026-12-17
set -euo pipefail

AWAL="${1:?periode awal wajib diisi (YYYY-MM-DD)}"
AKHIR="${2:?periode akhir wajib diisi (YYYY-MM-DD)}"
KERJA="$(mktemp -d)"
trap 'rm -rf "$KERJA"' EXIT

mkdir -p dat gbr hasil

# 1. Tarik data asli (synthetic: false) dari Azure Cosmos DB
python3 tools/tarik_data.py --awal "$AWAL" --akhir "$AKHIR" --stat hasil/stat.json --dat-dir dat

# 2. Hitung SHA-256 stat.json
sha256sum hasil/stat.json > hasil/stat.json.sha256

# 3. Render semua grafik gnuplot
for gp in gnuplot/*.gp; do
  [ "$gp" = "gnuplot/umum.gp" ] && continue
  gnuplot "$gp"
done

# 4. Bangkitkan makro nilai.tex dari stat.json
python3 tools/bangkit_nilai.py --stat hasil/stat.json --keluar nilai.tex

# 5. Kompilasi PDF TANPA shell escape dan dengan timeout 120 detik
for _ in 1 2; do
  timeout 120 pdflatex -interaction=nonstopmode -no-shell-escape \
    -output-directory "$KERJA" templat/laporan.tex
done

OUT_PDF="hasil/laporan_$(date -u +%Y%m%d).pdf"
cp "$KERJA/laporan.pdf" "$OUT_PDF"
sha256sum "$OUT_PDF" > hasil/laporan.sha256
echo "Selesai: $OUT_PDF"