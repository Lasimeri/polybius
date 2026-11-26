//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/find.ts`: `find ... -delete`
//! in a finite find expression grammar (an option of unknown arity is never guessed into an
//! action; an `-exec` payload is not analysed).

use super::options::RuleMatch;
use super::word::CommandWord;

const FLAGS: [&str; 34] = [
    "-H",
    "-L",
    "-P",
    "-O0",
    "-O1",
    "-O2",
    "-O3",
    "-depth",
    "-d",
    "-x",
    "-xdev",
    "-mount",
    "-ignore_readdir_race",
    "-noignore_readdir_race",
    "-daystart",
    "-follow",
    "-noleaf",
    "-true",
    "-false",
    "-empty",
    "-readable",
    "-writable",
    "-executable",
    "-print",
    "-print0",
    "-ls",
    "-prune",
    "-quit",
    "-a",
    "-and",
    "-o",
    "-or",
    "-not",
    "!",
];
const GROUPING: [&str; 3] = ["(", ")", ","];
const VALUES: [&str; 37] = [
    "-D",
    "-f",
    "-name",
    "-iname",
    "-path",
    "-ipath",
    "-wholename",
    "-iwholename",
    "-regex",
    "-iregex",
    "-regextype",
    "-type",
    "-xtype",
    "-size",
    "-user",
    "-group",
    "-uid",
    "-gid",
    "-perm",
    "-links",
    "-inum",
    "-samefile",
    "-newer",
    "-anewer",
    "-cnewer",
    "-atime",
    "-ctime",
    "-mtime",
    "-amin",
    "-cmin",
    "-mmin",
    "-used",
    "-maxdepth",
    "-mindepth",
    "-printf",
    "-fprint",
    "-fprint0",
];
const VALUES_TAIL: [&str; 2] = ["-fls", "-files0-from"];
const EXEC: [&str; 4] = ["-exec", "-execdir", "-ok", "-okdir"];
const START_OPTIONS: [&str; 9] = ["-H", "-L", "-P", "-O0", "-O1", "-O2", "-O3", "-d", "-x"];

fn is_newer_xy(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 8
        && value.starts_with("-newer")
        && b"acmBt".contains(&bytes[6])
        && b"acmBt".contains(&bytes[7])
}

/// The rule of `find <args>`: `find-delete`, a supported miss, or beyond the grammar.
pub fn match_find_delete(args: &[CommandWord]) -> RuleMatch {
    let mut expression = false;
    let mut index = 0;
    while index < args.len() {
        let word = &args[index];
        let value = word.value.as_str();
        if !expression && !value.starts_with('-') && value != "!" && value != "(" {
            index += 1;
            continue;
        }
        if word.dynamic {
            return RuleMatch::Unsupported;
        }
        // BSD's -d/-x may stand before the start paths; they must not open the expression and
        // turn the following paths into unknown predicates.
        if START_OPTIONS.contains(&value) && !expression {
            index += 1;
            continue;
        }
        if (value == "-D" || value == "-f") && !expression {
            index += 1;
            if index >= args.len() {
                return RuleMatch::Unsupported;
            }
            index += 1;
            continue;
        }
        expression = true;
        if value == "-delete" {
            return RuleMatch::Matched("find-delete");
        }
        if EXEC.contains(&value) {
            let mut closed = false;
            index += 1;
            while index < args.len() {
                let token = &args[index];
                let plus_closes = token.value == "+"
                    && args[index - 1].value == "{}"
                    && (value == "-exec" || value == "-execdir");
                if !token.dynamic && (token.value == ";" || plus_closes) {
                    closed = true;
                    break;
                }
                index += 1;
            }
            if !closed {
                return RuleMatch::Unsupported;
            }
        } else if value == "-fprintf"
            || VALUES.contains(&value)
            || VALUES_TAIL.contains(&value)
            || is_newer_xy(value)
        {
            index += if value == "-fprintf" { 2 } else { 1 };
            if index >= args.len() {
                return RuleMatch::Unsupported;
            }
        } else if !FLAGS.contains(&value) && !GROUPING.contains(&value) {
            return RuleMatch::Unsupported;
        }
        index += 1;
    }
    RuleMatch::NotMatched
}
