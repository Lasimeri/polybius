# Copies the functions of lanes/t24/tools/census.c (all above its main) into a
# header of this lane, and renames resolve_spec so that a hook records every call.
#   awk -v out=lanes/t25/census_lib.h -f lanes/t25/copy.awk lanes/t24/tools/census.c
/^int main\(/ { exit }
/^static int resolve_spec\(int from/ { sub(/resolve_spec\(/, "resolve_spec_orig("); renamed++ }
/^\/\* ---- lexer ---- \*\// {
    print "static void rec_call(int from, const char *spec, char kind, int t);" > out
    print "static int resolve_spec(int from, const char *spec, char kind) {" > out
    print "    int t = resolve_spec_orig(from, spec, kind);" > out
    print "    rec_call(from, spec, kind, t);" > out
    print "    return t;" > out
    print "}" > out
    hooked++
}
{ print > out }
END { printf "renamed %d, hooked %d\n", renamed, hooked }
