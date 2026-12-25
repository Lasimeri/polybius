# Fresh sample: per class, rows sorted by path; N = int(count/6); rows
# int(N/2), int(N/2)+N, ... six of them (1-based, at least 1).
#   awk -F'\t' -v out=L/sample2-rows.tsv -f L/sample2.awk L/gui.tsv
NR == 1 { next }
$18 ~ /^(LOGIC|SCREEN|ACCOUNT-TIED|BANNED|PLATFORM|PRESENTATION|HTML-ONLY)$/ {
    c = $18; n[c]++; p[c, n[c]] = $2
    m[$2] = "lines=" $3 " jsx=" $4 " hooks=" $6 " state=" $7 " handlers=" $13 " svc=" $14 " electron=" $9 " zcode=" $10 " fns=" $17 " area=" $19 " rule=" $20 " ban=" substr($21, 1, 90) " vendor=" $22
}
END {
    split("LOGIC SCREEN ACCOUNT-TIED BANNED PLATFORM PRESENTATION HTML-ONLY", C, " ")
    for (k = 1; k <= 7; k++) {
        c = C[k]; cnt = n[c]
        for (i = 2; i <= cnt; i++) { v = p[c, i]; for (j = i - 1; j >= 1 && p[c, j] > v; j--) p[c, j+1] = p[c, j]; p[c, j+1] = v }
        N = int(cnt / 6); s = int(N / 2); if (s < 1) s = 1
        for (i = 0; i < 6; i++) { r = s + i * N; print c "\t" r "/" cnt "\t" p[c, r] "\t" m[p[c, r]] > out }
    }
}
