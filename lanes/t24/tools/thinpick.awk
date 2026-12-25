# Lane t24 run 10: the PORT-AUDIT.tsv rows of the 12 thin files (paths in the list file).
# awk -f thinpick.awk THIN_LIST PORT-AUDIT.tsv
BEGIN { FS = "\t" }
FNR == NR { want[$1] = 1; next }
FNR == 1 { for (i = 1; i <= NF; i++) h[$i] = i; next }
($h["ts_path"] in want) {
    r = $h["rust_path"]; sub(/^crates\//, "", r)
    printf "%s rs=%s code=%s val=%s typ=%s reex=%s pub=%s priv=%s meth=%s astype=%s moved=%s nowhere=%s\n", substr($h["ts_path"], length($h["ts_path"]) - 40), substr(r, 1, 90), $h["rs_code_lines"], $h["values"], $h["types"], $h["reexports"], $h["found_pub"], $h["found_private"], $h["found_method"], $h["found_as_type"], $h["moved"], $h["nowhere"]
}
