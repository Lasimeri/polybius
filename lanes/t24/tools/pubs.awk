# One line per Rust file: its public names (top level first, then methods after "|").
# Stops at the test module of a file.
FNR == 1 { flush(); file = FILENAME; sub(".*/crates/", "", file); top = ""; in_ = ""; tests = 0 }
/^#\[cfg\(test\)\]/ { tests = 1 }
tests { next }
/^[ \t]*pub (async |unsafe |const )?(fn|struct|enum|trait|const|static|type) / {
    line = $0
    indented = line ~ /^[ \t]/
    sub(/^[ \t]*pub (async |unsafe )?/, "", line)
    sub(/^const fn /, "fn ", line)
    split(line, w, /[ \t]+/)
    name = w[2]
    sub(/[^A-Za-z0-9_].*/, "", name)
    if (indented) in_ = in_ " " name; else top = top " " name
}
function flush() { if (file != "") print file ":" substr(top " |" in_, 1, width ? width : 600) }
END { flush() }
