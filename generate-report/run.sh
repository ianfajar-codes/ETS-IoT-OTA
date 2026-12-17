#!/usr/bin/env bash
# Pemakaian: ./jalankan.sh 2026-12-01 2026-12-17
set -euo pipefail

AWAL="${1:?periode awal wajib diisi}"
AKHIR="${2:?periode akhir wajib diisi}"
KERJA="$(mktemp -d)"
trap 'rm -rf "$KERJA"' EXIT

mkdir -p dat gbr hasil

# 1. TODO: sambungkan skrip kueri Cosmos DB kamu di sini untuk menulis dat/latensi_cdf.dat & hasil/stat.json
# Contoh file sementara agar pipeline langsung bisa diuji:
if [ ! -f hasil/stat.json ]; then
  cat > hasil/stat.json <<EOF
{"periode_awal":"$AWAL","periode_akhir":"$AKHIR","jumlah_perangkat":3,"pesan_diterima":1842,"pesan_ditolak":14,"pesan_duplikat":37,"laju_penolakan":"0.76"}
EOF
fi
if [ ! -f dat/latensi_cdf.dat ]; then
  printf "20 0.1\n45 0.5\n90 0.8\n140 0.95\n210 1.0\n" > dat/latensi_cdf.dat
fi

# 2. Hash stat.json
sha256sum hasil/stat.json > hasil/stat.json.sha256

# 3. Render grafik gnuplot
for gp in gnuplot/*.gp; do
  [ "$gp" = "gnuplot/umum.gp" ] && continue
  gnuplot "$gp"
done

# 4. Bangkitkan nilai.tex dari stat.json
python3 tools/bangkit_nilai.py --stat hasil/stat.json --keluar nilai.tex

# 5. Kompilasi PDF TANPA shell escape dan dengan timeout
for _ in 1 2; do
  timeout 120 pdflatex -interaction=nonstopmode -no-shell-escape \
    -output-directory "$KERJA" templat/laporan.tex
done

OUT_PDF="hasil/laporan_$(date -u +%Y%m%d).pdf"
cp "$KERJA/laporan.pdf" "$OUT_PDF"
sha256sum "$OUT_PDF" > hasil/laporan.sha256
echo "Selesai: $OUT_PDF"