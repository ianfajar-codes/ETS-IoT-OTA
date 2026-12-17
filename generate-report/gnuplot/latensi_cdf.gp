load "gnuplot/umum.gp"
set output "gbr/latensi_cdf.pdf"
set xlabel "Kelatenan ujung ke ujung (ms)"
set ylabel "Proporsi kumulatif"
set yrange [0:1]
set xrange [0:*]
set key bottom right
plot "dat/latensi_cdf.dat" using 1:2 ls 1 with lines title "CDF empiris"