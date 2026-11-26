//! Differential tests of output key order and issue layout against zod 3 and zod 4.
//!
//! The observations come from `./x js lanes/r1/order_probe.mjs` (zod 3.25.76 of
//! `apps/zcode-cli/packages/contracts` and zod 4.6.5 of the workspace, the zod `packages/shared`
//! resolves). Two kinds of tests:
//!
//! * `observed_rows_match_both_zods`: every one of the 251 probe rows (object output order,
//!   derived shapes, records, intersections, unions, transforms, and every issue kind alone, as an
//!   object field, in a union with `boolean()` and in a union with itself). The case list below is
//!   printed by `./x js lanes/r1/order_probe.mjs dump`; the expected FNV-1a 64 digest of the
//!   outcome lines by `./x js lanes/r1/order_probe.mjs observed` (the same lines on stdout). To
//!   find a difference, diff that stdout against
//!   `./x test -p zc-schema --test order print_rows -- --ignored --nocapture`.
//! * `pasted_*`: rows whose expected text is pasted from the same probe output, one per rule.
//!
//! Inputs are JSON texts: zod sees `JSON.parse(text)` (integer-like keys first), Rust sees the
//! text as written, so the rows with integer-like keys pin the JavaScript key order of the port.
//! An outcome is `ok:` + JSON, `ok:undefined`, `err:` + the issues as JSON, or `-` (the case
//! does not exist in zod 3).

use serde_json::{Value, json};
use zc_regex::js_regex::JsRegex;
use zc_schema::parse::{IssueSpec, RefineParams};
use zc_schema::schema::{
    Schema, array, boolean, date, discriminated_union, enum_, intersection, lazy, literal,
    loose_object, never, null, number, object, partial_record, preprocess, record, strict_object,
    string, tuple, undefined, union, unknown,
};
use zc_schema::{IssueCode, PathSegment, zod3};

/// FNV-1a 64 over every observed line plus "\n" (printed by `order_probe.mjs observed`).
const OBSERVED_DIGEST: u64 = 0x60d1_34a7_50ba_54bf;
/// Rows behind [`OBSERVED_DIGEST`].
const OBSERVED_ROWS: usize = 251;
/// Probe cases that only exist in zod 4 (zod 3 column `-`).
const ZOD4_ONLY: &[usize] = &[
    3, 11, 27, 75, 76, 77, 78, 159, 160, 161, 162, 200, 201, 202, 203, 204, 205, 206, 207,
];

fn re(source: &str) -> JsRegex {
    JsRegex::new(source, "").expect("a test pattern compiles")
}

fn input(text: &str) -> Option<Value> {
    (text != "undefined").then(|| serde_json::from_str(text).expect("a test input is JSON"))
}

fn outcome4(schema: &Schema, text: &str) -> String {
    match schema.parse_opt(input(text).as_ref()) {
        Ok(Some(value)) => format!("ok:{value}"),
        Ok(None) => "ok:undefined".to_string(),
        Err(error) => format!("err:{}", error.issues_json()),
    }
}

fn outcome3(schema: &Schema, text: &str) -> String {
    match zod3::parse_opt(schema, input(text).as_ref()) {
        Ok(Some(value)) => format!("ok:{value}"),
        Ok(None) => "ok:undefined".to_string(),
        Err(error) => format!("err:{}", error.issues_json()),
    }
}

/// One probe case: the outcome line of every input, as `case<TAB>input<TAB>zod 3<TAB>zod 4`.
fn dump(out: &mut Vec<String>, case: usize, schema: &Schema, inputs: &[&str]) {
    for text in inputs {
        let z3 = if ZOD4_ONLY.contains(&case) {
            "-".to_string()
        } else {
            outcome3(schema, text)
        };
        out.push(format!("{case}\t{text}\t{z3}\t{}", outcome4(schema, text)));
    }
}

fn fnv1a(lines: &[String]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for line in lines {
        for byte in line.bytes().chain(std::iter::once(b'\n')) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// The probe cases, printed by `./x js lanes/r1/order_probe.mjs dump`.
fn observed_lines() -> Vec<String> {
    let mut lines = Vec::new();
    let out = &mut lines;
    dump(
        out,
        1,
        &object([("b", string()), ("a", string())]),
        &[r##"{"a":"1","b":"2"}"##, r##"{"a":"1","x":0,"b":"2"}"##],
    );
    dump(
        out,
        2,
        &object([("b", string()), ("a", string())]).passthrough(),
        &[
            r##"{"z":1,"a":"1","y":2,"b":"2"}"##,
            r##"{"z":1,"2":"x","a":"1","1":"y","b":"2"}"##,
        ],
    );
    dump(
        out,
        3,
        &loose_object([("b", string()), ("a", string())]),
        &[r##"{"z":1,"a":"1","y":2,"b":"2"}"##],
    );
    dump(
        out,
        4,
        &object([("b", string()), ("a", string())]).catchall(number()),
        &[
            r##"{"z":1,"a":"1","y":2,"b":"2"}"##,
            r##"{"z":"no","a":"1","b":"2","y":"bad"}"##,
        ],
    );
    dump(
        out,
        5,
        &object([("b", string()), ("a", string())]).strict(),
        &[
            r##"{"a":"1","b":"2"}"##,
            r##"{"y":1,"a":"1","x":2,"b":"2"}"##,
            r##"{"y":1,"2":0,"a":1,"1":2,"b":"2"}"##,
        ],
    );
    dump(
        out,
        6,
        &strict_object([("b", string()), ("a", string())]),
        &[r##"{"a":"1","b":"2","c":3}"##],
    );
    dump(
        out,
        7,
        &object([
            ("a", string().optional()),
            ("b", string()),
            ("c", string().optional()),
        ]),
        &[r##"{"b":"x"}"##, r##"{"c":"3","b":"2","a":"1"}"##],
    );
    dump(
        out,
        8,
        &object([("a", string().default_("d")), ("b", string())]),
        &[r##"{"b":"x"}"##, r##"{"b":"x","a":"y"}"##],
    );
    dump(
        out,
        9,
        &object([
            ("x", number()),
            ("a", string().default_("d")),
            ("b", string().optional().default_("e")),
            ("c", string().default_("f").optional()),
        ]),
        &[r##"{"x":1}"##, r##"{"c":"3","x":1}"##],
    );
    dump(
        out,
        10,
        &object([(
            "o",
            object([("b", number()), ("a", number())]).default_(json!({"a": 1, "b": 2})),
        )]),
        &[r##"{}"##, r##"{"o":{"a":3,"b":4}}"##],
    );
    dump(
        out,
        11,
        &object([(
            "o",
            object([("b", number()), ("a", number())]).prefault(json!({"a": 1, "b": 2})),
        )]),
        &[r##"{}"##],
    );
    dump(
        out,
        12,
        &object([
            ("b", string()),
            ("1", string()),
            ("a", string()),
            ("0", string()),
        ]),
        &[r##"{"a":"a","0":"z","b":"b","1":"o"}"##],
    );
    dump(
        out,
        13,
        &object([
            ("outer", object([("b", number()), ("a", number())])),
            ("first", number()),
        ]),
        &[
            r##"{"first":1,"outer":{"a":1,"b":2}}"##,
            r##"{"first":"x","outer":{"a":"1","b":"2"}}"##,
        ],
    );
    dump(
        out,
        14,
        &array(object([("b", number()), ("a", number())])),
        &[r##"[{"a":1,"b":2},{"x":0,"a":3,"b":4}]"##],
    );
    dump(
        out,
        15,
        &object([("b", number()), ("a", number())])
            .nullable()
            .optional(),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        16,
        &lazy(|| object([("b", number()), ("a", number())])),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        17,
        &object([("b", number()), ("a", number())]).readonly(),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        18,
        &object([("b", number()), ("a", number())]).catch_(json!({"a": 0, "b": 0})),
        &[r##"{"a":1,"b":2}"##, r##"{"a":"x"}"##],
    );
    dump(
        out,
        19,
        &object([("a", number()), ("b", number()), ("c", number())]).pick(&["c", "a"]),
        &[r##"{"a":1,"b":2,"c":3}"##],
    );
    dump(
        out,
        20,
        &object([("a", number()), ("b", number()), ("c", number())]).omit(&["b"]),
        &[r##"{"c":3,"b":2,"a":1}"##],
    );
    dump(
        out,
        21,
        &object([("a", number()), ("b", number()), ("c", number())])
            .extend([("a", string()), ("d", number())]),
        &[r##"{"d":4,"c":3,"b":2,"a":"1"}"##],
    );
    dump(
        out,
        22,
        &object([("a", number()), ("b", number()), ("c", number())])
            .merge(&object([("d", number()), ("b", string())])),
        &[r##"{"d":4,"c":3,"b":"2","a":1}"##],
    );
    dump(
        out,
        23,
        &object([("a", number()), ("b", number()), ("c", number())]).partial(),
        &[r##"{"c":3,"a":1}"##],
    );
    dump(
        out,
        24,
        &object([("a", number()), ("b", number()), ("c", number())])
            .partial()
            .required(),
        &[r##"{"c":3,"b":2,"a":1}"##],
    );
    dump(
        out,
        25,
        &record(string(), number()),
        &[r##"{"b":1,"a":2,"1":3,"0":4}"##],
    );
    dump(
        out,
        26,
        &record(enum_(&["b", "a"]), number()),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        27,
        &partial_record(enum_(&["b", "a"]), number()),
        &[r##"{"a":1}"##, r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        28,
        &intersection(object([("b", number())]), object([("a", number())])),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        29,
        &intersection(
            object([("b", number())]).passthrough(),
            object([("a", number())]).passthrough(),
        ),
        &[r##"{"z":0,"a":1,"b":2}"##],
    );
    dump(
        out,
        30,
        &intersection(
            object([("b", number()), ("a", number())]),
            object([("c", number()), ("a", number())]),
        ),
        &[r##"{"c":3,"a":1,"b":2}"##],
    );
    dump(
        out,
        31,
        &discriminated_union(
            "t",
            vec![
                object([("t", literal("x")), ("b", number()), ("a", number())]),
                object([("t", literal("y")), ("c", number())]),
            ],
        ),
        &[r##"{"a":1,"b":2,"t":"x"}"##],
    );
    dump(
        out,
        32,
        &union(vec![
            object([("b", number()), ("a", number())]),
            object([("c", number())]),
        ]),
        &[r##"{"a":1,"b":2}"##, r##"{"c":1,"a":2}"##],
    );
    dump(
        out,
        33,
        &object([("b", number()), ("a", number())]).transform(|v| v.clone()),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        34,
        &object([("b", number()), ("a", number())]).transform(|v| {
            let mut m = v.as_object().cloned().unwrap_or_default();
            m.insert("z".into(), json!(0));
            Value::Object(m)
        }),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        35,
        &object([("b", number()), ("a", number())])
            .passthrough()
            .pipe(object([("a", number()), ("b", number())]).passthrough()),
        &[r##"{"x":0,"a":1,"b":2}"##],
    );
    dump(
        out,
        36,
        &preprocess(|v| v.clone(), object([("b", number()), ("a", number())])),
        &[r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        37,
        &unknown(),
        &[r##"{"b":1,"1":2,"a":{"y":0,"0":1}}"##],
    );
    dump(
        out,
        38,
        &object([("u", unknown())]),
        &[r##"{"u":{"b":1,"1":2}}"##],
    );
    dump(out, 39, &string(), &[r##"1"##, r##"undefined"##]);
    dump(
        out,
        40,
        &object([("k", string())]),
        &[r##"{"k":1}"##, r##"{}"##],
    );
    dump(
        out,
        41,
        &union(vec![string(), boolean()]),
        &[r##"1"##, r##"undefined"##],
    );
    dump(out, 42, &number(), &[r##""x""##]);
    dump(out, 43, &object([("k", number())]), &[r##"{"k":"x"}"##]);
    dump(out, 44, &union(vec![number(), boolean()]), &[r##""x""##]);
    dump(out, 45, &boolean(), &[r##"null"##]);
    dump(out, 46, &object([("k", boolean())]), &[r##"{"k":null}"##]);
    dump(out, 47, &union(vec![boolean(), boolean()]), &[r##"null"##]);
    dump(out, 48, &null(), &[r##"0"##]);
    dump(out, 49, &object([("k", null())]), &[r##"{"k":0}"##]);
    dump(out, 50, &union(vec![null(), boolean()]), &[r##"0"##]);
    dump(out, 51, &undefined(), &[r##"1"##]);
    dump(out, 52, &object([("k", undefined())]), &[r##"{"k":1}"##]);
    dump(out, 53, &union(vec![undefined(), boolean()]), &[r##"1"##]);
    dump(out, 54, &never(), &[r##"1"##]);
    dump(out, 55, &object([("k", never())]), &[r##"{"k":1}"##]);
    dump(out, 56, &union(vec![never(), boolean()]), &[r##"1"##]);
    dump(out, 57, &date(), &[r##""2024-01-01""##]);
    dump(
        out,
        58,
        &object([("k", date())]),
        &[r##"{"k":"2024-01-01"}"##],
    );
    dump(
        out,
        59,
        &union(vec![date(), boolean()]),
        &[r##""2024-01-01""##],
    );
    dump(out, 60, &array(number()), &[r##"{}"##, r##"[1,"x"]"##]);
    dump(
        out,
        61,
        &object([("k", array(number()))]),
        &[r##"{"k":{}}"##, r##"{"k":[1,"x"]}"##],
    );
    dump(
        out,
        62,
        &union(vec![array(number()), boolean()]),
        &[r##"{}"##, r##"[1,"x"]"##],
    );
    dump(out, 63, &object([("a", string())]), &[r##"[]"##, r##"{}"##]);
    dump(
        out,
        64,
        &object([("k", object([("a", string())]))]),
        &[r##"{"k":[]}"##, r##"{"k":{}}"##],
    );
    dump(
        out,
        65,
        &union(vec![object([("a", string())]), boolean()]),
        &[r##"[]"##, r##"{}"##],
    );
    dump(out, 66, &literal("x"), &[r##""y""##]);
    dump(out, 67, &object([("k", literal("x"))]), &[r##"{"k":"y"}"##]);
    dump(
        out,
        68,
        &union(vec![literal("x"), boolean()]),
        &[r##""y""##],
    );
    dump(out, 69, &literal(1), &[r##"2"##]);
    dump(out, 70, &object([("k", literal(1))]), &[r##"{"k":2}"##]);
    dump(out, 71, &union(vec![literal(1), boolean()]), &[r##"2"##]);
    dump(out, 72, &enum_(&["a", "b"]), &[r##""c""##, r##"1"##]);
    dump(
        out,
        73,
        &object([("k", enum_(&["a", "b"]))]),
        &[r##"{"k":"c"}"##, r##"{"k":1}"##],
    );
    dump(
        out,
        74,
        &union(vec![enum_(&["a", "b"]), boolean()]),
        &[r##""c""##, r##"1"##],
    );
    dump(
        out,
        75,
        &string().optional().nonoptional(),
        &[r##"undefined"##],
    );
    dump(
        out,
        76,
        &object([("k", string().optional().nonoptional())]),
        &[r##"{}"##],
    );
    dump(
        out,
        77,
        &union(vec![string().optional().nonoptional(), boolean()]),
        &[r##"undefined"##],
    );
    dump(
        out,
        78,
        &union(vec![
            string().optional().nonoptional(),
            string().optional().nonoptional(),
        ]),
        &[r##"undefined"##],
    );
    dump(
        out,
        79,
        &number().int(),
        &[r##"1.5"##, r##"9007199254740994"##],
    );
    dump(
        out,
        80,
        &object([("k", number().int())]),
        &[r##"{"k":1.5}"##, r##"{"k":9007199254740994}"##],
    );
    dump(
        out,
        81,
        &union(vec![number().int(), boolean()]),
        &[r##"1.5"##, r##"9007199254740994"##],
    );
    dump(
        out,
        82,
        &union(vec![number().int(), number().int()]),
        &[r##"1.5"##, r##"9007199254740994"##],
    );
    dump(out, 83, &string().min(2), &[r##""a""##]);
    dump(
        out,
        84,
        &object([("k", string().min(2))]),
        &[r##"{"k":"a"}"##],
    );
    dump(
        out,
        85,
        &union(vec![string().min(2), boolean()]),
        &[r##""a""##],
    );
    dump(
        out,
        86,
        &union(vec![string().min(2), string().min(2)]),
        &[r##""a""##],
    );
    dump(out, 87, &string().max(1), &[r##""ab""##]);
    dump(
        out,
        88,
        &object([("k", string().max(1))]),
        &[r##"{"k":"ab"}"##],
    );
    dump(
        out,
        89,
        &union(vec![string().max(1), boolean()]),
        &[r##""ab""##],
    );
    dump(
        out,
        90,
        &union(vec![string().max(1), string().max(1)]),
        &[r##""ab""##],
    );
    dump(out, 91, &string().length(2), &[r##""a""##]);
    dump(
        out,
        92,
        &object([("k", string().length(2))]),
        &[r##"{"k":"a"}"##],
    );
    dump(
        out,
        93,
        &union(vec![string().length(2), boolean()]),
        &[r##""a""##],
    );
    dump(
        out,
        94,
        &union(vec![string().length(2), string().length(2)]),
        &[r##""a""##],
    );
    dump(out, 95, &array(number()).min(1), &[r##"[]"##]);
    dump(
        out,
        96,
        &object([("k", array(number()).min(1))]),
        &[r##"{"k":[]}"##],
    );
    dump(
        out,
        97,
        &union(vec![array(number()).min(1), boolean()]),
        &[r##"[]"##],
    );
    dump(
        out,
        98,
        &union(vec![array(number()).min(1), array(number()).min(1)]),
        &[r##"[]"##],
    );
    dump(out, 99, &array(number()).max(1), &[r##"[1,2]"##]);
    dump(
        out,
        100,
        &object([("k", array(number()).max(1))]),
        &[r##"{"k":[1,2]}"##],
    );
    dump(
        out,
        101,
        &union(vec![array(number()).max(1), boolean()]),
        &[r##"[1,2]"##],
    );
    dump(
        out,
        102,
        &union(vec![array(number()).max(1), array(number()).max(1)]),
        &[r##"[1,2]"##],
    );
    dump(out, 103, &array(number()).length(1), &[r##"[1,2]"##]);
    dump(
        out,
        104,
        &object([("k", array(number()).length(1))]),
        &[r##"{"k":[1,2]}"##],
    );
    dump(
        out,
        105,
        &union(vec![array(number()).length(1), boolean()]),
        &[r##"[1,2]"##],
    );
    dump(
        out,
        106,
        &union(vec![array(number()).length(1), array(number()).length(1)]),
        &[r##"[1,2]"##],
    );
    dump(out, 107, &number().gt(5), &[r##"5"##]);
    dump(
        out,
        108,
        &object([("k", number().gt(5))]),
        &[r##"{"k":5}"##],
    );
    dump(
        out,
        109,
        &union(vec![number().gt(5), boolean()]),
        &[r##"5"##],
    );
    dump(
        out,
        110,
        &union(vec![number().gt(5), number().gt(5)]),
        &[r##"5"##],
    );
    dump(out, 111, &number().lte(1), &[r##"2"##]);
    dump(
        out,
        112,
        &object([("k", number().lte(1))]),
        &[r##"{"k":2}"##],
    );
    dump(
        out,
        113,
        &union(vec![number().lte(1), boolean()]),
        &[r##"2"##],
    );
    dump(
        out,
        114,
        &union(vec![number().lte(1), number().lte(1)]),
        &[r##"2"##],
    );
    dump(out, 115, &number().positive(), &[r##"0"##]);
    dump(
        out,
        116,
        &object([("k", number().positive())]),
        &[r##"{"k":0}"##],
    );
    dump(
        out,
        117,
        &union(vec![number().positive(), boolean()]),
        &[r##"0"##],
    );
    dump(
        out,
        118,
        &union(vec![number().positive(), number().positive()]),
        &[r##"0"##],
    );
    dump(out, 119, &number().multiple_of(3), &[r##"4"##]);
    dump(
        out,
        120,
        &object([("k", number().multiple_of(3))]),
        &[r##"{"k":4}"##],
    );
    dump(
        out,
        121,
        &union(vec![number().multiple_of(3), boolean()]),
        &[r##"4"##],
    );
    dump(
        out,
        122,
        &union(vec![number().multiple_of(3), number().multiple_of(3)]),
        &[r##"4"##],
    );
    dump(
        out,
        123,
        &tuple(vec![string(), number()]),
        &[r##"["a"]"##, r##"["a",1,2]"##],
    );
    dump(
        out,
        124,
        &object([("k", tuple(vec![string(), number()]))]),
        &[r##"{"k":["a"]}"##, r##"{"k":["a",1,2]}"##],
    );
    dump(
        out,
        125,
        &union(vec![tuple(vec![string(), number()]), boolean()]),
        &[r##"["a"]"##, r##"["a",1,2]"##],
    );
    dump(
        out,
        126,
        &union(vec![
            tuple(vec![string(), number()]),
            tuple(vec![string(), number()]),
        ]),
        &[r##"["a",1,2]"##],
    );
    dump(out, 127, &string().email(), &[r##""x""##]);
    dump(
        out,
        128,
        &object([("k", string().email())]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        129,
        &union(vec![string().email(), boolean()]),
        &[r##""x""##],
    );
    dump(
        out,
        130,
        &union(vec![string().email(), string().email()]),
        &[r##""x""##],
    );
    dump(out, 131, &string().url(), &[r##""x""##]);
    dump(
        out,
        132,
        &object([("k", string().url())]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        133,
        &union(vec![string().url(), boolean()]),
        &[r##""x""##],
    );
    dump(
        out,
        134,
        &union(vec![string().url(), string().url()]),
        &[r##""x""##],
    );
    dump(out, 135, &string().uuid(), &[r##""x""##]);
    dump(
        out,
        136,
        &object([("k", string().uuid())]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        137,
        &union(vec![string().uuid(), boolean()]),
        &[r##""x""##],
    );
    dump(
        out,
        138,
        &union(vec![string().uuid(), string().uuid()]),
        &[r##""x""##],
    );
    dump(out, 139, &string().datetime(), &[r##""x""##]);
    dump(
        out,
        140,
        &object([("k", string().datetime())]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        141,
        &union(vec![string().datetime(), boolean()]),
        &[r##""x""##],
    );
    dump(
        out,
        142,
        &union(vec![string().datetime(), string().datetime()]),
        &[r##""x""##],
    );
    dump(out, 143, &string().regex(re("^a+$")), &[r##""b""##]);
    dump(
        out,
        144,
        &object([("k", string().regex(re("^a+$")))]),
        &[r##"{"k":"b"}"##],
    );
    dump(
        out,
        145,
        &union(vec![string().regex(re("^a+$")), boolean()]),
        &[r##""b""##],
    );
    dump(
        out,
        146,
        &union(vec![string().regex(re("^a+$")), string().regex(re("^a+$"))]),
        &[r##""b""##],
    );
    dump(out, 147, &string().starts_with("a"), &[r##""b""##]);
    dump(
        out,
        148,
        &object([("k", string().starts_with("a"))]),
        &[r##"{"k":"b"}"##],
    );
    dump(
        out,
        149,
        &union(vec![string().starts_with("a"), boolean()]),
        &[r##""b""##],
    );
    dump(
        out,
        150,
        &union(vec![string().starts_with("a"), string().starts_with("a")]),
        &[r##""b""##],
    );
    dump(out, 151, &string().ends_with("a"), &[r##""b""##]);
    dump(
        out,
        152,
        &object([("k", string().ends_with("a"))]),
        &[r##"{"k":"b"}"##],
    );
    dump(
        out,
        153,
        &union(vec![string().ends_with("a"), boolean()]),
        &[r##""b""##],
    );
    dump(
        out,
        154,
        &union(vec![string().ends_with("a"), string().ends_with("a")]),
        &[r##""b""##],
    );
    dump(out, 155, &string().includes("a"), &[r##""b""##]);
    dump(
        out,
        156,
        &object([("k", string().includes("a"))]),
        &[r##"{"k":"b"}"##],
    );
    dump(
        out,
        157,
        &union(vec![string().includes("a"), boolean()]),
        &[r##""b""##],
    );
    dump(
        out,
        158,
        &union(vec![string().includes("a"), string().includes("a")]),
        &[r##""b""##],
    );
    dump(out, 159, &string().lowercase(), &[r##""A""##]);
    dump(
        out,
        160,
        &object([("k", string().lowercase())]),
        &[r##"{"k":"A"}"##],
    );
    dump(
        out,
        161,
        &union(vec![string().lowercase(), boolean()]),
        &[r##""A""##],
    );
    dump(
        out,
        162,
        &union(vec![string().lowercase(), string().lowercase()]),
        &[r##""A""##],
    );
    dump(
        out,
        163,
        &strict_object([("a", string())]),
        &[r##"{"a":"x","c":1,"b":2}"##, r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        164,
        &object([("k", strict_object([("a", string())]))]),
        &[
            r##"{"k":{"a":"x","c":1,"b":2}}"##,
            r##"{"k":{"a":1,"b":2}}"##,
        ],
    );
    dump(
        out,
        165,
        &union(vec![strict_object([("a", string())]), boolean()]),
        &[r##"{"a":"x","c":1,"b":2}"##, r##"{"a":1,"b":2}"##],
    );
    dump(
        out,
        166,
        &union(vec![
            strict_object([("a", string())]),
            strict_object([("a", string())]),
        ]),
        &[r##"{"a":"x","c":1,"b":2}"##],
    );
    dump(
        out,
        167,
        &record(string().min(2), number()),
        &[r##"{"a":1,"bb":"x"}"##],
    );
    dump(
        out,
        168,
        &object([("k", record(string().min(2), number()))]),
        &[r##"{"k":{"a":1,"bb":"x"}}"##],
    );
    dump(
        out,
        169,
        &union(vec![record(string().min(2), number()), boolean()]),
        &[r##"{"a":1,"bb":"x"}"##],
    );
    dump(out, 170, &union(vec![string(), number()]), &[r##"true"##]);
    dump(
        out,
        171,
        &object([("k", union(vec![string(), number()]))]),
        &[r##"{"k":true}"##],
    );
    dump(
        out,
        172,
        &union(vec![union(vec![string(), number()]), boolean()]),
        &[r##"true"##],
    );
    dump(
        out,
        173,
        &union(vec![
            union(vec![string(), number()]),
            union(vec![string(), number()]),
        ]),
        &[r##"true"##],
    );
    dump(
        out,
        174,
        &discriminated_union(
            "t",
            vec![
                object([("t", literal("x"))]),
                object([("t", literal("y")), ("n", number())]),
            ],
        ),
        &[r##"{"t":"z"}"##, r##"{}"##, r##"{"t":"y"}"##, r##"1"##],
    );
    dump(
        out,
        175,
        &object([(
            "k",
            discriminated_union(
                "t",
                vec![
                    object([("t", literal("x"))]),
                    object([("t", literal("y")), ("n", number())]),
                ],
            ),
        )]),
        &[
            r##"{"k":{"t":"z"}}"##,
            r##"{"k":{}}"##,
            r##"{"k":{"t":"y"}}"##,
            r##"{"k":1}"##,
        ],
    );
    dump(
        out,
        176,
        &union(vec![
            discriminated_union(
                "t",
                vec![
                    object([("t", literal("x"))]),
                    object([("t", literal("y")), ("n", number())]),
                ],
            ),
            boolean(),
        ]),
        &[r##"{"t":"z"}"##, r##"{}"##, r##"{"t":"y"}"##, r##"1"##],
    );
    dump(out, 177, &intersection(number(), string()), &[r##"1"##]);
    dump(
        out,
        178,
        &object([("k", intersection(number(), string()))]),
        &[r##"{"k":1}"##],
    );
    dump(
        out,
        179,
        &union(vec![intersection(number(), string()), boolean()]),
        &[r##"1"##],
    );
    dump(out, 180, &string().refine(|_| false, "msg"), &[r##""x""##]);
    dump(
        out,
        181,
        &object([("k", string().refine(|_| false, "msg"))]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        182,
        &union(vec![string().refine(|_| false, "msg"), boolean()]),
        &[r##""x""##],
    );
    dump(
        out,
        183,
        &union(vec![
            string().refine(|_| false, "msg"),
            string().refine(|_| false, "msg"),
        ]),
        &[r##""x""##],
    );
    dump(out, 184, &string().refine(|_| false, None), &[r##""x""##]);
    dump(
        out,
        185,
        &object([("k", string().refine(|_| false, None))]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        186,
        &union(vec![string().refine(|_| false, None), boolean()]),
        &[r##""x""##],
    );
    dump(
        out,
        187,
        &union(vec![
            string().refine(|_| false, None),
            string().refine(|_| false, None),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        188,
        &string().refine(
            |_| false,
            RefineParams::new()
                .message("m")
                .path(vec!["p".into()])
                .params(json!({"k": 1})),
        ),
        &[r##""x""##],
    );
    dump(
        out,
        189,
        &object([(
            "k",
            string().refine(
                |_| false,
                RefineParams::new()
                    .message("m")
                    .path(vec!["p".into()])
                    .params(json!({"k": 1})),
            ),
        )]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        190,
        &union(vec![
            string().refine(
                |_| false,
                RefineParams::new()
                    .message("m")
                    .path(vec!["p".into()])
                    .params(json!({"k": 1})),
            ),
            boolean(),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        191,
        &union(vec![
            string().refine(
                |_| false,
                RefineParams::new()
                    .message("m")
                    .path(vec!["p".into()])
                    .params(json!({"k": 1})),
            ),
            string().refine(
                |_| false,
                RefineParams::new()
                    .message("m")
                    .path(vec!["p".into()])
                    .params(json!({"k": 1})),
            ),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        192,
        &string()
            .super_refine(|_, ctx| ctx.add_issue(IssueSpec::custom("m").path(vec!["p".into()]))),
        &[r##""x""##],
    );
    dump(
        out,
        193,
        &object([(
            "k",
            string().super_refine(|_, ctx| {
                ctx.add_issue(IssueSpec::custom("m").path(vec!["p".into()]))
            }),
        )]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        194,
        &union(vec![
            string().super_refine(|_, ctx| {
                ctx.add_issue(IssueSpec::custom("m").path(vec!["p".into()]))
            }),
            boolean(),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        195,
        &union(vec![
            string().super_refine(|_, ctx| {
                ctx.add_issue(IssueSpec::custom("m").path(vec!["p".into()]))
            }),
            string().super_refine(|_, ctx| {
                ctx.add_issue(IssueSpec::custom("m").path(vec!["p".into()]))
            }),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        196,
        &string().super_refine(|_, ctx| {
            ctx.add_issue(
                IssueSpec::new(IssueCode::Custom)
                    .path(vec!["p".into()])
                    .message("m"),
            )
        }),
        &[r##""x""##],
    );
    dump(
        out,
        197,
        &object([(
            "k",
            string().super_refine(|_, ctx| {
                ctx.add_issue(
                    IssueSpec::new(IssueCode::Custom)
                        .path(vec!["p".into()])
                        .message("m"),
                )
            }),
        )]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        198,
        &union(vec![
            string().super_refine(|_, ctx| {
                ctx.add_issue(
                    IssueSpec::new(IssueCode::Custom)
                        .path(vec!["p".into()])
                        .message("m"),
                )
            }),
            boolean(),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        199,
        &union(vec![
            string().super_refine(|_, ctx| {
                ctx.add_issue(
                    IssueSpec::new(IssueCode::Custom)
                        .path(vec!["p".into()])
                        .message("m"),
                )
            }),
            string().super_refine(|_, ctx| {
                ctx.add_issue(
                    IssueSpec::new(IssueCode::Custom)
                        .path(vec!["p".into()])
                        .message("m"),
                )
            }),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        200,
        &string().super_refine(|_, ctx| ctx.add_message("m")),
        &[r##""x""##],
    );
    dump(
        out,
        201,
        &object([("k", string().super_refine(|_, ctx| ctx.add_message("m")))]),
        &[r##"{"k":"x"}"##],
    );
    dump(
        out,
        202,
        &union(vec![
            string().super_refine(|_, ctx| ctx.add_message("m")),
            boolean(),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        203,
        &union(vec![
            string().super_refine(|_, ctx| ctx.add_message("m")),
            string().super_refine(|_, ctx| ctx.add_message("m")),
        ]),
        &[r##""x""##],
    );
    dump(
        out,
        204,
        &object([("d", unknown())]).super_refine(|v, ctx| {
            if let Some(e) = string().safe_parse(&v["d"]).error {
                for issue in e.issues {
                    let mut path = vec![PathSegment::from("d")];
                    path.extend(issue.path.iter().cloned());
                    ctx.add_issue(IssueSpec::from_issue(&issue).path(path));
                }
            }
        }),
        &[r##"{"d":1}"##],
    );
    dump(
        out,
        205,
        &object([(
            "k",
            object([("d", unknown())]).super_refine(|v, ctx| {
                if let Some(e) = string().safe_parse(&v["d"]).error {
                    for issue in e.issues {
                        let mut path = vec![PathSegment::from("d")];
                        path.extend(issue.path.iter().cloned());
                        ctx.add_issue(IssueSpec::from_issue(&issue).path(path));
                    }
                }
            }),
        )]),
        &[r##"{"k":{"d":1}}"##],
    );
    dump(
        out,
        206,
        &union(vec![
            object([("d", unknown())]).super_refine(|v, ctx| {
                if let Some(e) = string().safe_parse(&v["d"]).error {
                    for issue in e.issues {
                        let mut path = vec![PathSegment::from("d")];
                        path.extend(issue.path.iter().cloned());
                        ctx.add_issue(IssueSpec::from_issue(&issue).path(path));
                    }
                }
            }),
            boolean(),
        ]),
        &[r##"{"d":1}"##],
    );
    dump(
        out,
        207,
        &union(vec![
            object([("d", unknown())]).super_refine(|v, ctx| {
                if let Some(e) = string().safe_parse(&v["d"]).error {
                    for issue in e.issues {
                        let mut path = vec![PathSegment::from("d")];
                        path.extend(issue.path.iter().cloned());
                        ctx.add_issue(IssueSpec::from_issue(&issue).path(path));
                    }
                }
            }),
            object([("d", unknown())]).super_refine(|v, ctx| {
                if let Some(e) = string().safe_parse(&v["d"]).error {
                    for issue in e.issues {
                        let mut path = vec![PathSegment::from("d")];
                        path.extend(issue.path.iter().cloned());
                        ctx.add_issue(IssueSpec::from_issue(&issue).path(path));
                    }
                }
            }),
        ]),
        &[r##"{"d":1}"##],
    );
    lines
}

#[test]
fn observed_rows_match_both_zods() {
    let lines = observed_lines();
    assert_eq!(lines.len(), OBSERVED_ROWS);
    assert_eq!(
        fnv1a(&lines),
        OBSERVED_DIGEST,
        "diff `./x js lanes/r1/order_probe.mjs observed` against the print_rows test"
    );
}

/// Prints the outcome lines in the probe's `observed` format (for diffing).
#[test]
#[ignore = "diagnostic dump, run with --ignored --nocapture"]
fn print_rows() {
    for line in observed_lines() {
        println!("{line}");
    }
}

/// `(schema, input, zod 3 outcome, zod 4 outcome)`; `=` in the zod 3 column is the zod 4 text.
fn pasted(schema: &Schema, rows: &[(&str, &str, &str)]) {
    for (text, z3, z4) in rows {
        let z3 = if *z3 == "=" { z4 } else { z3 };
        if *z3 != "-" {
            assert_eq!(outcome3(schema, text), *z3, "zod 3, input {text}");
        }
        assert_eq!(outcome4(schema, text), *z4, "zod 4, input {text}");
    }
}

#[test]
fn pasted_object_output_order() {
    pasted(
        &object([("b", string()), ("a", string())]).passthrough(),
        &[(
            r#"{"z":1,"2":"x","a":"1","1":"y","b":"2"}"#,
            "=",
            r#"ok:{"1":"y","2":"x","b":"2","a":"1","z":1}"#,
        )],
    );
    pasted(
        &object([("b", string()), ("a", string())]).strict(),
        &[(
            r#"{"y":1,"a":"1","x":2,"b":"2"}"#,
            r#"err:[{"code":"unrecognized_keys","keys":["y","x"],"path":[],"message":"Unrecognized key(s) in object: 'y', 'x'"}]"#,
            r#"err:[{"code":"unrecognized_keys","keys":["y","x"],"path":[],"message":"Unrecognized keys: \"y\", \"x\""}]"#,
        )],
    );
    pasted(
        &object([
            ("x", number()),
            ("a", string().default_("d")),
            ("b", string().optional().default_("e")),
            ("c", string().default_("f").optional()),
        ]),
        &[(
            r#"{"x":1}"#,
            r#"ok:{"x":1,"a":"d","b":"e"}"#,
            r#"ok:{"x":1,"a":"d","b":"e","c":"f"}"#,
        )],
    );
    pasted(
        &object([(
            "o",
            object([("b", number()), ("a", number())]).default_(json!({"a": 1, "b": 2})),
        )]),
        &[(
            "{}",
            r#"ok:{"o":{"b":2,"a":1}}"#,
            r#"ok:{"o":{"a":1,"b":2}}"#,
        )],
    );
    pasted(
        &record(enum_(&["b", "a"]), number()),
        &[(
            r#"{"a":1,"b":2}"#,
            r#"ok:{"a":1,"b":2}"#,
            r#"ok:{"b":2,"a":1}"#,
        )],
    );
    pasted(
        &intersection(
            object([("b", number())]).passthrough(),
            object([("a", number())]).passthrough(),
        ),
        &[(r#"{"z":0,"a":1,"b":2}"#, "=", r#"ok:{"b":2,"z":0,"a":1}"#)],
    );
    pasted(
        &unknown(),
        &[(
            r#"{"b":1,"1":2,"a":{"y":0,"0":1}}"#,
            "=",
            r#"ok:{"1":2,"b":1,"a":{"0":1,"y":0}}"#,
        )],
    );
}

#[test]
fn pasted_issue_layouts() {
    pasted(
        &string(),
        &[(
            "1",
            r#"err:[{"code":"invalid_type","expected":"string","received":"number","path":[],"message":"Expected string, received number"}]"#,
            r#"err:[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received number"}]"#,
        )],
    );
    pasted(
        &literal("x"),
        &[(
            r#""y""#,
            r#"err:[{"received":"y","code":"invalid_literal","expected":"x","path":[],"message":"Invalid literal value, expected \"x\""}]"#,
            r#"err:[{"code":"invalid_value","values":["x"],"path":[],"message":"Invalid input: expected \"x\""}]"#,
        )],
    );
    pasted(
        &number().int(),
        &[(
            "1.5",
            r#"err:[{"code":"invalid_type","expected":"integer","received":"float","message":"Expected integer, received float","path":[]}]"#,
            r#"err:[{"expected":"int","format":"safeint","code":"invalid_type","path":[],"message":"Invalid input: expected int, received number"}]"#,
        )],
    );
    pasted(
        &string().min(2),
        &[(
            r#""a""#,
            r#"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":[]}]"#,
            r#"err:[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected string to have >=2 characters"}]"#,
        )],
    );
    pasted(
        &tuple(vec![string(), number()]),
        &[(
            r#"["a"]"#,
            r#"err:[{"code":"too_small","minimum":2,"inclusive":true,"exact":false,"type":"array","path":[],"message":"Array must contain at least 2 element(s)"}]"#,
            r#"err:[{"code":"too_small","minimum":2,"inclusive":true,"origin":"array","path":[],"message":"Too small: expected array to have >=2 items"}]"#,
        )],
    );
    pasted(
        &number().multiple_of(3),
        &[(
            "4",
            r#"err:[{"code":"not_multiple_of","multipleOf":3,"message":"Number must be a multiple of 3","path":[]}]"#,
            r#"err:[{"origin":"number","code":"not_multiple_of","divisor":3,"path":[],"message":"Invalid number: must be a multiple of 3"}]"#,
        )],
    );
    pasted(
        &string().regex(re("^a+$")),
        &[(
            r#""b""#,
            r#"err:[{"validation":"regex","code":"invalid_string","message":"Invalid","path":[]}]"#,
            r#"err:[{"origin":"string","code":"invalid_format","format":"regex","pattern":"/^a+$/","path":[],"message":"Invalid string: must match pattern /^a+$/"}]"#,
        )],
    );
    pasted(
        &record(string().min(2), number()),
        &[(
            r#"{"a":1,"bb":"x"}"#,
            r#"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":["a"]},{"code":"invalid_type","expected":"number","received":"string","path":["bb"],"message":"Expected number, received string"}]"#,
            r#"err:[{"code":"invalid_key","origin":"record","issues":[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected string to have >=2 characters"}],"path":["a"],"message":"Invalid key in record"},{"expected":"number","code":"invalid_type","path":["bb"],"message":"Invalid input: expected number, received string"}]"#,
        )],
    );
    pasted(
        &discriminated_union(
            "t",
            vec![
                object([("t", literal("x"))]),
                object([("t", literal("y")), ("n", number())]),
            ],
        ),
        &[
            (
                r#"{"t":"z"}"#,
                r#"err:[{"code":"invalid_union_discriminator","options":["x","y"],"path":["t"],"message":"Invalid discriminator value. Expected 'x' | 'y'"}]"#,
                r#"err:[{"code":"invalid_union","errors":[],"note":"No matching discriminator","discriminator":"t","options":["x","y"],"path":["t"],"message":"Invalid discriminator value. Expected 'x' | 'y'"}]"#,
            ),
            (
                "1",
                r#"err:[{"code":"invalid_type","expected":"object","received":"number","path":[],"message":"Expected object, received number"}]"#,
                r#"err:[{"code":"invalid_type","expected":"object","path":[],"message":"Invalid input: expected object, received number"}]"#,
            ),
        ],
    );
    pasted(
        &string().refine(
            |_| false,
            RefineParams::new()
                .message("m")
                .path(vec!["p".into()])
                .params(json!({"k": 1})),
        ),
        &[(
            r#""x""#,
            r#"err:[{"code":"custom","message":"m","path":["p"],"params":{"k":1}}]"#,
            r#"err:[{"code":"custom","path":["p"],"params":{"k":1},"message":"m"}]"#,
        )],
    );
    pasted(
        &string().super_refine(|_, ctx| ctx.add_message("m")),
        &[(
            r#""x""#,
            "-",
            r#"err:[{"message":"m","code":"custom","path":[]}]"#,
        )],
    );
}

/// The zod 4 issues of a failing union option pass through unwrapped when that option is the
/// only one that did not abort; otherwise they nest under `errors` with their own layout.
#[test]
fn pasted_issues_inside_unions() {
    pasted(
        &union(vec![string().min(2), boolean()]),
        &[(
            r#""a""#,
            r#"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":[]}]"#,
            r#"err:[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected string to have >=2 characters"}]"#,
        )],
    );
    pasted(
        &union(vec![string().min(2), string().min(2)]),
        &[(
            r#""a""#,
            r#"err:[{"code":"too_small","minimum":2,"type":"string","inclusive":true,"exact":false,"message":"String must contain at least 2 character(s)","path":[]}]"#,
            r#"err:[{"code":"invalid_union","errors":[[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected string to have >=2 characters"}],[{"origin":"string","code":"too_small","minimum":2,"inclusive":true,"path":[],"message":"Too small: expected string to have >=2 characters"}]],"path":[],"message":"Invalid input"}]"#,
        )],
    );
    pasted(
        &union(vec![string(), number()]),
        &[(
            "true",
            r#"err:[{"code":"invalid_union","unionErrors":[{"issues":[{"code":"invalid_type","expected":"string","received":"boolean","path":[],"message":"Expected string, received boolean"}],"name":"ZodError"},{"issues":[{"code":"invalid_type","expected":"number","received":"boolean","path":[],"message":"Expected number, received boolean"}],"name":"ZodError"}],"path":[],"message":"Invalid input"}]"#,
            r#"err:[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received boolean"}],[{"expected":"number","code":"invalid_type","path":[],"message":"Invalid input: expected number, received boolean"}]],"path":[],"message":"Invalid input"}]"#,
        )],
    );
}

/// `ctx.addIssue({ ...issue, path: ["d", ...issue.path] })` keeps the spread issue's key order
/// (the case of lanes/q2/REQUESTS.md item 4): `IssueSpec::from_issue`.
#[test]
fn pasted_spread_issue_keeps_its_layout() {
    let schema = object([("d", unknown())]).super_refine(|value, ctx| {
        if let Some(error) = string().safe_parse(&value["d"]).error {
            for issue in error.issues {
                let mut path = vec![PathSegment::from("d")];
                path.extend(issue.path.iter().cloned());
                ctx.add_issue(IssueSpec::from_issue(&issue).path(path));
            }
        }
    });
    pasted(
        &schema,
        &[(
            r#"{"d":1}"#,
            "-",
            r#"err:[{"expected":"string","code":"invalid_type","path":["d"],"message":"Invalid input: expected string, received number"}]"#,
        )],
    );
}
