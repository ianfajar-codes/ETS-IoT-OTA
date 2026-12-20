load "gnuplot/umum.gp"
set output "gbr/inferensi_sebar.pdf"
set xlabel "Indeks sampel valid (synthetic = false)"
set ylabel "Konsentrasi (ppm)"
set key top right
plot "dat/inferensi_sebar.dat" using 1:2 ls 1 with lines title "Ethylene (ppm)", \
     "dat/inferensi_sebar.dat" using 1:3 ls 9 with lines title "CO / Gas Pendamping (ppm)"