//! The order of JavaScript's `localeCompare` (and of `Intl.Collator`), which the original uses for
//! names of files, commands, plugins and models. Written for the port; it stands for no file of the
//! original.
//!
//! PROVEN against real node, row by row, by the record lanes/t23/locale_compare_probe.out (Unicode
//! 17.0, CLDR 48.0, ICU 78.3) for the assigned points of U+0000-06FF, 1100-1112, 1161-1175,
//! 11A8-11C2, 1E00-1EFF, 2000-214F, 3000-30FF, FF01-FF5E, 4E00-9FFF and AC00-D7A3. A point outside
//! these ranges stands behind everything in them, in the order of the code points: NOT PROVEN, and
//! known to be another order than node's. With `numeric` a number of more than 254 digits is not
//! proven either.
//!
//! It is the order of the root, the one node has for `en`, `en-US`, LC_ALL=C and LC_ALL=en_US.UTF-8.
//! RECORDED DEVIATION: a locale that is handed in changes nothing here. Its own order is the same
//! (lanes/t23/locale_handed_probe.out, texts of the record) for `zh-CN` in 1,222 of the 1,229 pairs
//! without ideographs and Arabic letters (the others hold a letter with an accent) and in 399 of 399
//! with Arabic letters, but only in 217 of 475 with ideographs; for `fa` in 1,229 of 1,229, in 367
//! of 399 with Arabic letters and in 474 of 475 with ideographs.
//!
//! HOW IT WORKS. A text is decomposed, its marks are put into their order, and each point (or a
//! letter with a mark that have a rank of their own) gives elements of three ranks: the base letter,
//! the accent, the form (small, wide, raised, capital). The letters of the whole text decide first,
//! then the accents, then the forms.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::OnceLock;

/// `sensitivity`: which differences count. `case` is not here: no call of the original asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sensitivity {
    /// Only another base letter.
    Base,
    /// Another base letter or accent.
    Accent,
    /// Every difference; what `localeCompare` does when nothing is handed in.
    #[default]
    Variant,
}

/// The second and third argument of `localeCompare`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompareOptions<'a> {
    /// The locale the original hands in. It changes nothing: see the deviation at the top.
    pub locale: Option<&'a str>,
    /// A run of digits counts as one number.
    pub numeric: bool,
    /// Which differences count.
    pub sensitivity: Sensitivity,
}

/// `left.localeCompare(right, locale, { numeric, sensitivity })`.
pub fn locale_compare(left: &str, right: &str, options: CompareOptions) -> Ordering {
    if left == right {
        return Ordering::Equal;
    }
    let left = elements(left, options.numeric);
    let right = elements(right, options.numeric);
    let letters = |list: &[Element]| -> Vec<u32> {
        let ranks = list.iter().map(|it| it.letter);
        ranks.filter(|rank| *rank != 0).collect()
    };
    let mut order = letters(&left).cmp(&letters(&right));
    if options.sensitivity != Sensitivity::Base {
        let accents = |it: &Element| it.accent;
        order = order.then_with(|| left.iter().map(accents).cmp(right.iter().map(accents)));
    }
    if options.sensitivity == Sensitivity::Variant {
        let forms = |it: &Element| it.form;
        order = order.then_with(|| left.iter().map(forms).cmp(right.iter().map(forms)));
    }
    order
}

/// What one point of a text counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Element {
    /// The rank of the base letter, 0 for a mark.
    letter: u32,
    /// The rank of the mark, `NO_ACCENT` for a letter.
    accent: u32,
    /// The rank among the forms of one letter or mark.
    form: u32,
}

const NO_ACCENT: u32 = 1;
/// The distance of two marks in the ranks of `SPELLED`.
const MARK_STEP: u32 = 16;
/// The rank of the first point the table does not hold, less its code.
const OUTSIDE: u32 = 0x10_0000;

/// The constants below in the form in which the comparison asks them.
struct Table {
    elements: HashMap<char, Vec<Element>>,
    /// A composed point and its two parts, or the one point it equals.
    parts: HashMap<char, (char, Option<char>)>,
    /// The marks that change places, by group; every other point stays where it is.
    places: HashMap<char, usize>,
    /// Letter and mark with a rank of their own.
    contractions: HashMap<(char, char), Vec<Element>>,
    /// The rank of the digit zero.
    zero: u32,
}

fn hexadecimal(code: &str) -> u32 {
    u32::from_str_radix(code, 16).expect("the generated table holds hexadecimal codes")
}

fn point(code: u32) -> char {
    char::from_u32(code).expect("the generated table holds code points")
}

fn decimal(rank: &str) -> u32 {
    rank.parse().expect("the generated table holds ranks")
}

/// The points of the token `A` or `A-B`.
fn range(token: &str) -> impl Iterator<Item = char> {
    let (from, to) = token.split_once('-').unwrap_or((token, token));
    (hexadecimal(from)..=hexadecimal(to)).map(point)
}

/// The tokens of `LETTERS` or `MARKS`: `A` and `A-B` are points with a new rank each, `A.f` is the
/// form f of the rank before it. Hands every point its rank (from 1) and form.
fn ranked(text: &str, mut each: impl FnMut(char, u32, u32)) -> u32 {
    let mut rank = 0;
    for token in text.split_whitespace() {
        if let Some((code, form)) = token.split_once('.') {
            each(point(hexadecimal(code)), rank, decimal(form));
            continue;
        }
        for one in range(token) {
            rank += 1;
            each(one, rank, 0);
        }
    }
    rank
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut elements = HashMap::new();
        // The ranks of letters are doubled: a number stands between two of them.
        let letter = |rank: u32, form: u32| Element {
            letter: 2 * rank,
            accent: NO_ACCENT,
            form,
        };
        let mut last = ranked(LETTERS, |one, rank, form| {
            elements.insert(one, vec![letter(rank, form)]);
        });
        ranked(MARKS, |one, rank, form| {
            let mark = Element {
                letter: 0,
                accent: MARK_STEP * rank,
                form,
            };
            elements.insert(one, vec![mark]);
        });
        // `A=letter.accent.form+...`
        for token in SPELLED.split_whitespace() {
            let (code, list) = token.split_once('=').unwrap_or((token, ""));
            let element = |text: &str| {
                let mut ranks = text.split('.').map(decimal);
                let mut next = || ranks.next().unwrap_or(0);
                Element {
                    letter: 2 * next(),
                    accent: next(),
                    form: next(),
                }
            };
            let list = list.split('+').map(element).collect();
            elements.insert(point(hexadecimal(code)), list);
        }
        for one in IGNORED.split_whitespace().flat_map(range) {
            elements.insert(one, Vec::new());
        }
        // `A` or `A+n`: the point and the n behind it.
        for token in IDEOGRAPHS.split_whitespace() {
            let (from, more) = token.split_once('+').unwrap_or((token, "0"));
            let from = hexadecimal(from);
            for code in from..=from + decimal(more) {
                last += 1;
                elements.insert(point(code), vec![letter(last, 0)]);
            }
        }
        let pair = |token: &str| {
            let (one, other) = token.split_once('=').unwrap_or((token, token));
            (point(hexadecimal(one)), point(hexadecimal(other)))
        };
        for (one, ideograph) in IDEOGRAPH_FORMS.split_whitespace().map(pair) {
            let form = |it: &Element| Element { form: 1, ..*it };
            let list = elements[&ideograph].iter().map(form).collect();
            elements.insert(one, list);
        }

        // `+M`, then `A=B` for every A that is B with the mark M.
        let mut parts = HashMap::new();
        let mut mark = None;
        for token in COMPOSED.split_whitespace() {
            if let Some(code) = token.strip_prefix('+') {
                mark = Some(point(hexadecimal(code)));
                continue;
            }
            let (one, first) = pair(token);
            parts.insert(one, (first, mark));
        }
        for (one, other) in EQUAL.split_whitespace().map(pair) {
            parts.insert(one, (other, None));
        }
        let groups = PLACES.split('/').enumerate();
        let places = groups
            .flat_map(|(at, group)| {
                let points = group.split_whitespace().flat_map(range);
                points.map(move |one| (one, at + 1))
            })
            .collect();
        let contractions = CONTRACTIONS
            .split_whitespace()
            .flat_map(range)
            .filter_map(|one| {
                let (first, mark) = *parts.get(&one)?;
                Some(((first, mark?), elements[&one].clone()))
            })
            .collect();
        let zero = elements[&'0'][0].letter;
        Table {
            elements,
            parts,
            places,
            contractions,
            zero,
        }
    })
}

/// The canonical decomposition, with the marks in their order.
fn decompose(text: &str, table: &Table) -> Vec<char> {
    fn add(one: char, table: &Table, out: &mut Vec<char>) {
        if let Some((first, mark)) = table.parts.get(&one) {
            add(*first, table, out);
            out.extend(mark);
            return;
        }
        // A syllable is two or three letters, by the arithmetic of the Unicode standard.
        if let '\u{ac00}'..='\u{d7a3}' = one {
            let index = one as u32 - 0xac00;
            out.push(point(0x1100 + index / 588));
            out.push(point(0x1161 + index % 588 / 28));
            out.extend((!index.is_multiple_of(28)).then(|| point(0x11a7 + index % 28)));
            return;
        }
        out.push(one);
    }
    let mut out = Vec::with_capacity(text.len());
    for one in text.chars() {
        add(one, table, &mut out);
    }
    let place = |one: &char| table.places.get(one).copied().unwrap_or(0);
    for marks in out.chunk_by_mut(|left, right| place(left) != 0 && place(right) != 0) {
        marks.sort_by_key(place);
    }
    out
}

/// The decimal digits of the proven ranges.
fn digit(one: char) -> Option<u32> {
    let zero = match one {
        '0'..='9' => '0',
        '\u{660}'..='\u{669}' => '\u{660}',
        '\u{6f0}'..='\u{6f9}' => '\u{6f0}',
        '\u{ff10}'..='\u{ff19}' => '\u{ff10}',
        _ => return None,
    };
    Some(one as u32 - zero as u32)
}

fn elements(text: &str, numeric: bool) -> Vec<Element> {
    let table = table();
    let mut points = decompose(text, table);
    let mut out = Vec::with_capacity(points.len());
    let plain = |letter: u32| Element {
        letter,
        accent: NO_ACCENT,
        form: 0,
    };
    let mut at = 0;
    while at < points.len() {
        let first = points[at];
        if numeric && digit(first).is_some() {
            // A number: before every digit, by the count of its digits, then by the digits.
            let digits: Vec<u32> = points[at..].iter().map_while(|it| digit(*it)).collect();
            at += digits.len();
            let zeros = digits.iter().take_while(|it| **it == 0).count();
            let digits = &digits[zeros..];
            out.push(plain(table.zero - 1));
            out.push(plain(digits.len() as u32 + 1));
            out.extend(digits.iter().map(|it| plain(it + 1)));
            continue;
        }
        at += 1;
        let mut own = table.elements.get(&first);
        // A mark that has a rank of its own with this letter, also behind marks of lower groups.
        let mut last = 0;
        for index in at..points.len() {
            let mark = points[index];
            let place = table.places.get(&mark).copied().unwrap_or(0);
            if place == 0 {
                break;
            }
            if place == last {
                continue;
            }
            if let Some(both) = table.contractions.get(&(first, mark)) {
                own = Some(both);
                points.remove(index);
                break;
            }
            last = place;
        }
        match own {
            Some(own) => out.extend(own),
            None => out.push(plain(OUTSIDE + first as u32)),
        }
    }
    out
}

// BEGIN GENERATED by lanes/t23/locale_compare_table.mjs from locale_compare_probe.out
/// The base letters in their order.
const LETTERS: &str = "\
    9-D 85 2028-2029 20 3000.16 2002.32 2003.32 2004.32 2005.32 2006.32 2008.32 2009.32 200A.32 \
    205F.32 A0.48 2007.48 202F.48 203E 5F FF3F.16 2017 2D FF0D.16 58A 2010 2011.16 2012-2015 2053 \
    301C 3030 30A0 30FB 2C FF0C.16 55D 60C-60D 66B-66C 3001 3B FF1B.16 61B 204F 3A FF1A.16 589 61E \
    21 FF01.16 A1 55C 3F FF1F.16 BF 55E 61F 203D 2E FF0E.16 2024.32 6D4 3002 B7 61D 2055-2056 \
    2058-205E 27 FF07.16 2039-203A 22 FF02.16 AB BB 28 FF08.16 207D.32 208D.48 29 FF09.16 207E.32 \
    208E.48 5B FF3B.16 5D FF3D.16 7B FF5B.16 7D FF5D.16 2045-2046 3008-3011 3014-301B 2016 A7 B6 \
    204B 40 FF20.16 2A FF0A.16 204E 2051 66D 2F FF0F.16 5C FF3C.16 26 FF06.16 204A 23 FF03.16 25 \
    FF05.16 66A 2030 609 2031 60A 2020-2023 2027 2043 204C-204D 2032 2035 3003 303D 2038 203B 203F \
    2054 2040 2050 2041-2042 55A-55B 55F 5BE 5C0 5C3 5C6 60 FF40.16 B4 384.0 2DC 5E FF3E.16 AF \
    2D8-2D9 A8 2DA 2DD B8 2DB 309B-309C 2B9 375 2BA 2C2-2CF 2D2-2D7 2DE-2DF 2E5-2ED 2EF-2FF B0 482 \
    58D-58E 608 60E-60F 6DE 6E9 A9 AE 2104 2108 2114 2117-2118 211E-211F 2123 2125 2127 2129 212E \
    213A 2141-2144 214A 214C 214F 3F6 2140 2B FF0B.16 207A.32 208A.48 B1 F7 D7 3C FF1C.16 3D \
    FF1D.16 207C.32 208C.48 3E FF1E.16 AC 7C FF5C.16 A6 7E FF5E.16 207B 208B.16 2052 2044 606-607 \
    214B 3004 3012 3036.16 3013 3020 3037 303E-303F 2D0-2D1 3005 303B 3031 3033 3035 309D \
    30FC-30FD A4 A2 24 FF04.16 A3 A5 58F 60B 20A0-20A6 20A9-20C1 30 660.0 6F0.0 3007.0 FF10.16 \
    2070.32 2080.48 31 661.0 6F1.0 3021.0 FF11.16 B9.32 2081.48 32 662.0 6F2.0 3022.0 FF12.16 \
    B2.32 2082.48 33 663.0 6F3.0 3023.0 FF13.16 B3.32 2083.48 34 664.0 6F4.0 3024.0 FF14.16 \
    2074.32 2084.48 35 665.0 6F5.0 3025.0 FF15.16 2075.32 2085.48 36 666.0 6F6.0 3026.0 FF16.16 \
    2076.32 2086.48 37 667.0 6F7.0 3027.0 FF17.16 2077.32 2087.48 38 668.0 6F8.0 3028.0 FF18.16 \
    2078.32 2088.48 39 669.0 6F9.0 3029.0 FF19.16 2079.32 2089.48 61 FF41.16 363.32 41.48 FF21.64 \
    AA.80 2090.96 23A 250-252 62 FF42.16 42.32 FF22.48 212C.64 299 180 243.16 253 181.16 183 \
    182.16 63 FF43.16 368.32 43.48 FF23.64 2102.80 212D.80 23C 23B.16 188 187.16 255 64 FF44.16 \
    369.32 2146.48 44.64 FF24.80 2145.96 256 189.16 257 18A.16 18C 18B.16 221 1E9F 65 FF45.16 \
    364.32 212F.48 2147.48 45.64 FF25.80 2130.96 2091.112 247 246.16 1DD 18E.16 259 18F.16 2094.32 \
    25B 190.16 2107.32 258 25A 25C-25E 29A 264 66 FF46.16 46.32 FF26.48 2131.64 192 191.16 214E \
    2132.16 67 FF47.16 210A.32 47.48 FF27.64 261-262 1E5 1E4.16 260 193.16 29B 263 194.16 2E0.32 \
    1A3 1A2.16 68 FF48.16 36A.32 210E.48 48.64 FF28.80 210B.96 210C.96 210D.96 2B0.112 2095.128 \
    29C 195 1F6.16 266 2B1.16 267 2BB 2BD 69 FF49.16 365.32 2139.48 2148.48 49.64 FF29.80 2110.96 \
    2111.96 2071.112 131 26A 268 197.16 269 196.16 6A FF4A.16 2149.32 4A.48 FF2A.64 2B2.80 237 249 \
    248.16 29D 25F 284 6B FF4B.16 4B.32 FF2B.48 2096.64 199 198.16 29E 6C FF4C.16 2113.32 4C.48 \
    FF2C.64 2112.80 2E1.96 2097.112 29F 19A 23D.16 26B-26D 234 26E 19B 28E 6D FF4D.16 36B.32 4D.48 \
    FF2D.64 2133.80 2098.96 271 6E FF4E.16 4E.32 FF2E.48 2115.64 207F.80 2099.96 274 272 19D.16 \
    19E 220.16 273 235 14B 14A.16 6F FF4F.16 366.32 2134.48 4F.64 FF2F.80 BA.96 2092.112 276 254 \
    186.16 275 19F.16 277 223 222.16 70 FF50.16 50.32 FF30.48 2119.64 209A.80 1A5 1A4.16 278 71 \
    FF51.16 51.32 FF31.48 211A.64 2A0 24B 24A.16 138 72 FF52.16 36C.32 52.48 FF32.64 211B.80 \
    211C.80 211D.80 2B3.96 280 1A6.16 24D 24C.16 279 2B4.16 27A-27B 2B5.16 27C-27F 281 2B6.16 73 \
    FF53.16 53.32 FF33.48 2E2.64 209B.80 282 23F 1E9C-1E9D 283 1A9.16 1AA 285-286 74 FF54.16 \
    36D.32 54.48 FF34.64 209C.80 167 166.16 23E 1AB 1AD 1AC.16 288 1AE.16 236 287 75 FF55.16 \
    367.32 55.48 FF35.64 289 244.16 265 2AE-2AF 26F 19C.16 270 28A 1B1.16 76 FF56.16 36E.32 56.48 \
    FF36.64 28B 1B2.16 1EFD 1EFC.16 28C 245.16 77 FF57.16 57.32 FF37.48 2B7.64 28D 78 FF58.16 \
    36F.32 58.48 FF38.64 2E3.80 2093.96 79 FF59.16 59.32 FF39.48 2B8.64 28F 24F 24E.16 1B4 1B3.16 \
    1EFF 1EFE.16 21D 21C.16 7A FF5A.16 5A.32 FF3A.48 2124.64 2128.64 1B6 1B5.16 225 224.16 290-291 \
    240 292 1B7.16 1B9 1B8.16 1BA 293 FE DE.16 1BF 1F7.16 1BB 1A8 1A7.16 1BD 1BC.16 185 184.16 294 \
    242 241.16 2C0 2BC 2EE 2BE 295 2E4.16 2BF 2C1 2A1-2A2 296 1C0-1C3 297-298 2AC-2AD 3B1 391.16 \
    3B2 3D0.16 392.32 3B3 213D.16 393.32 213E.48 3B4 394.16 3B5 3F5.16 395.32 3DD 3DC.16 377 \
    376.16 3DB 3DA.16 3B6 396.16 371 370.16 3B7 397.16 3B8 3D1.16 398.32 3F4.48 3B9 37A.16 399.32 \
    3F3 37F.16 3BA 3F0.16 39A.32 3BB 39B.16 3BC B5.16 39C.32 3BD 39D.16 3BE 39E.16 3BF 39F.16 3C0 \
    3D6.16 213C.32 3A0.48 213F.64 3FB 3FA.16 3DF 3DE.16 3D9 3D8.16 3C1 3F1.16 3A1.32 3FC 3C3 \
    3F2.16 3A3.32 3F9.48 3C2.64 37C 3FE.16 37B 3FD.16 37D 3FF.16 3C4 3A4.16 3C5 3A5.16 3D2.32 3C6 \
    3D5.16 3A6.32 3C7 3A7.16 3C8 3A8.16 3C9 3A9.16 3E1 3E0.16 373 372.16 3F8 3F7.16 3E3 3E2.16 3E5 \
    3E4.16 3E7 3E6.16 3E9 3E8.16 3EB 3EA.16 3ED 3EC.16 3EF 3EE.16 430 410.16 4D9 4D8.16 4D5 4D4.16 \
    431 411.16 432 412.16 433 413.16 493 492.16 4FB 4FA.16 495 494.16 4F7 4F6.16 434 414.16 501 \
    500.16 452 402.16 503 502.16 499 498.16 435 415.16 454 404.16 436 416.16 52B 52A.16 497 496.16 \
    437 417.16 505 504.16 511 510.16 455 405.16 4E1 4E0.16 507 506.16 438 418.16 48B 48A.16 456 \
    406.16 439 419.16 458 408.16 43A 41A.16 49B 49A.16 4C4 4C3.16 4A1 4A0.16 49F 49E.16 49D 49C.16 \
    51F 51E.16 51B 51A.16 43B 41B.16 4C6 4C5.16 52F 52E.16 513 512.16 521 520.16 459 409.16 509 \
    508.16 515 514.16 43C 41C.16 4CE 4CD.16 43D 41D.16 529 528.16 4CA 4C9.16 4A3 4A2.16 4C8 4C7.16 \
    523 522.16 4A5 4A4.16 45A 40A.16 50B 50A.16 43E 41E.16 4E9 4E8.16 43F 41F.16 525 524.16 4A7 \
    4A6.16 481 480.16 440 420.16 48F 48E.16 517 516.16 441 421.16 50D 50C.16 4AB 4AA.16 442 422.16 \
    50F 50E.16 4AD 4AC.16 45B 40B.16 443 423.16 4AF 4AE.16 4B1 4B0.16 479 478.16 444 424.16 445 \
    425.16 4FD 4FC.16 4FF 4FE.16 4B3 4B2.16 4BB 4BA.16 527 526.16 461 460.16 47F 47E.16 47D 47C.16 \
    47B 47A.16 446 426.16 4B5 4B4.16 447 427.16 52D 52C.16 4B7 4B6.16 4CC 4CB.16 4B9 4B8.16 4BD \
    4BC.16 4BF 4BE.16 45F 40F.16 448 428.16 449 429.16 44A 42A.16 44B 42B.16 44C 42C.16 48D 48C.16 \
    463 462.16 44D 42D.16 44E 42E.16 44F 42F.16 519 518.16 465 464.16 467 466.16 46B 46A.16 469 \
    468.16 46D 46C.16 46F 46E.16 471 470.16 473 472.16 475 474.16 4A9 4A8.16 51D 51C.16 4CF 4C0.16 \
    561 531.16 560 562 532.16 563 533.16 564 534.16 565 535.16 566 536.16 567 537.16 568 538.16 \
    569 539.16 56A 53A.16 56B 53B.16 56C 53C.16 56D 53D.16 56E 53E.16 56F 53F.16 570 540.16 571 \
    541.16 572 542.16 573 543.16 574 544.16 575 545.16 588 576 546.16 577 547.16 578 548.16 579 \
    549.16 57A 54A.16 57B 54B.16 57C 54C.16 57D 54D.16 57E 54E.16 57F 54F.16 580 550.16 581 551.16 \
    582 552.16 583 553.16 584 554.16 585 555.16 586 556.16 559 5D0 2135.16 5D1 2136.16 5D2 2137.16 \
    5D3 2138.16 5D4-5D9 5DB 5DA.16 5DC 5DE 5DD.16 5E0 5DF.16 5E1-5E2 5E4 5E3.16 5E6 5E5.16 5E7-5EA \
    621 674.16 622-623 672 671 624-625 673 626-627 66E 628 67B 67E 680 629-62B 679-67A 67C-67D 67F \
    62C 683-684 686 6BF 687 62D-62E 681-682 685 62F-630 688-690 6EE 631-632 691-699 6EF 633-634 \
    69A-69C 6FA 635-636 69D-69E 6FB 637-638 69F 639-63A 6A0 6FC 641 6A1-6A6 66F 642 6A7-6A8 643 \
    6A9-6B4 63B-63C 644 6B5-6B8 645-646 6BA-6BD 6B9 647 6BE 6C1 6C3 6FF 6D5 648 6E5.16 6C4-6CB 6CF \
    649-64A 6E6.16 6CC-6CE 6D0-6D1 63D-63F 620 6D2 1100-1112 1161-1175 11A8-11C2 3041 3042.16 \
    30A1.32 30A2.48 3043 3044.16 30A3.32 30A4.48 3045 3046.16 30A5.32 30A6.48 3047 3048.16 30A7.32 \
    30A8.48 3049 304A.16 30A9.32 30AA.48 3095 304B.16 30F5.32 30AB.48 304D 30AD.16 304F 30AF.16 \
    3096 3051.16 30F6.32 30B1.48 3053 30B3.16 3055 30B5.16 3057 30B7.16 3059 30B9.16 305B 30BB.16 \
    305D 30BD.16 305F 30BF.16 3061 30C1.16 3063 3064.16 30C3.32 30C4.48 3066 30C6.16 3068 30C8.16 \
    306A 30CA.16 306B 30CB.16 306C 30CC.16 306D 30CD.16 306E 30CE.16 306F 30CF.16 3072 30D2.16 \
    3075 30D5.16 3078 30D8.16 307B 30DB.16 307E 30DE.16 307F 30DF.16 3080 30E0.16 3081 30E1.16 \
    3082 30E2.16 3083 3084.16 30E3.32 30E4.48 3085 3086.16 30E5.32 30E6.48 3087 3088.16 30E7.32 \
    30E8.48 3089 30E9.16 308A 30EA.16 308B 30EB.16 308C 30EC.16 308D 30ED.16 308E 308F.16 30EE.32 \
    30EF.48 3090 30F0.16 3091 30F1.16 3092 30F2.16 3093 30F3.16";

/// Points spelled with several elements.
const SPELLED: &str = "\
    BC=311.1.56+250.1.0+314.1.0 BD=311.1.56+250.1.0+312.1.0 BE=313.1.56+250.1.0+314.1.0 \
    C6=320.1.16+0.1681.0+340.1.0 D0=334.1.16+0.1681.0 D8=403.1.64+0.240.0 \
    DF=427.1.0+0.1681.0+427.1.0 E6=320.1.0+0.1681.0+340.1.0 F0=334.1.0+0.1681.0 F8=403.1.0+0.240.0 \
    110=334.1.64+0.400.0 111=334.1.0+0.400.0 126=363.1.64+0.400.0 127=363.1.0+0.400.0 \
    132=370.1.88+375.1.0 133=370.1.32+375.1.24 13F=384.1.16+0.1681.0 140=384.1.0+0.1681.0 \
    141=384.1.48+0.400.0 142=384.1.0+0.400.0 149=484.1.8+396.1.0 152=403.1.16+0.1681.0+340.1.0 \
    153=403.1.0+0.1681.0+340.1.0 17F=427.1.0+0.1681.0 18D=465.1.24+456.1.0 1BE=436.1.32+427.1.24 \
    1C4=334.1.89+465.1.0+0.128.0 1C5=334.1.88+465.1.0+0.128.0 1C6=334.1.32+465.1.24+0.128.0 \
    1C7=384.1.73+375.1.0 1C8=384.1.72+375.1.0 1C9=384.1.24+375.1.0 1CA=396.1.57+375.1.0 \
    1CB=396.1.56+375.1.0 1CC=396.1.24+375.1.0 1F1=334.1.89+465.1.0 1F2=334.1.88+465.1.0 \
    1F3=334.1.32+465.1.24 238=334.1.32+325.1.24 239=412.1.24+409.1.0 2A3=334.1.32+465.1.24 \
    2A4=334.1.32+471.1.8 2A5=334.1.40+469.1.0 2A6=436.1.32+427.1.24 2A7=436.1.32+432.1.8 \
    2A8=436.1.40+333.1.0 2A9=352.1.24+402.1.0 2AA=384.1.24+427.1.0 2AB=384.1.24+465.1.0 \
    3CF=515.1.40+501.1.0+513.1.0 3D7=515.1.16+501.1.8+513.1.0 490=552.1.16+0.1681.0 \
    491=552.1.0+0.1681.0 587=674.1.8+704.1.0 5EF=719.1.8+714.1.0+715.1.0+714.1.0 \
    5F0=715.1.8+715.1.0 5F1=715.1.8+719.1.0 5F2=719.1.8+719.1.0 5F3=60.1.0+0.1685.0 \
    5F4=63.1.0+0.1688.0 675=732.1.24+741.1.0 676=732.1.16+852.1.16 677=732.1.24+856.1.0 \
    678=732.1.16+863.1.16 6FD=732.1.0+0.1681.0 6FE=839.1.0+0.1681.0 1E9A=320.1.40+486.1.0 \
    1E9E=427.1.16+0.1681.0+427.1.0 1EFA=384.1.72+384.1.0 1EFB=384.1.24+384.1.0 \
    2018=60.1.0+0.1681.0 2019=60.1.0+0.1682.0 201A=60.1.0+0.1683.0 201B=60.1.0+0.1684.0 \
    201C=63.1.0+0.1681.0 201D=63.1.0+0.1682.0 201E=63.1.0+0.1683.0 201F=63.1.0+0.1684.0 \
    2025=46.1.32+46.1.32 2026=46.1.32+46.1.32+46.1.32 2033=120.1.8+120.1.0 \
    2034=120.1.8+120.1.0+120.1.0 2036=121.1.8+121.1.0 2037=121.1.8+121.1.0+121.1.0 \
    203C=38.1.24+38.1.0 2047=41.1.24+41.1.0 2048=41.1.24+38.1.0 2049=38.1.24+41.1.0 \
    2057=120.1.8+120.1.0+120.1.0+120.1.0 20A7=409.1.56+436.1.0+427.1.0 20A8=416.1.72+427.1.0 \
    2100=320.1.40+101.1.0+330.1.0 2101=320.1.40+101.1.0+427.1.0 2103=204.1.8+330.1.0 \
    2105=330.1.40+101.1.0+403.1.0 2106=330.1.40+101.1.0+444.1.0 2109=204.1.8+352.1.0 \
    210F=363.1.0+0.400.0 2116=396.1.56+403.1.0 2120=427.1.64+394.1.88 \
    2121=436.1.72+340.1.0+384.1.0 2122=436.1.72+394.1.0 213B=352.1.56+320.1.0+458.1.0 \
    214D=320.1.72+101.1.0+427.1.0 3006=952.1.0+974.1.0 301D=63.1.0+0.1685.0 301E=63.1.0+0.1686.0 \
    301F=63.1.0+0.1687.0 3032=265.1.0+0.368.0 3034=266.1.0+0.368.0 303C=971.1.0+953.1.0 \
    309F=978.1.56+980.1.0 30FF=950.1.24+960.1.0";

/// The marks in their order.
const MARKS: &str = "\
    332 313 486.0 314 485.0 301 300 306 302 30C 30A 342 308 30B 303 307 338 327-328 304 30D 30E.0 \
    312.0 315.0 31A.0 33D.0 33E.0 33F.0 346.0 34A.0 34B.0 34C.0 350.0 351.0 352.0 357.0 35B.0 \
    35D.0 35E.0 484.0 487.0 20F0.0 316 317.0 318.0 319.0 31C.0 31D.0 31E.0 31F.0 320.0 329.0 32A.0 \
    32B.0 32C.0 32F.0 333.0 33A.0 33B.0 33C.0 347.0 348.0 349.0 34D.0 34E.0 353.0 354.0 355.0 \
    356.0 359.0 35A.0 35C.0 35F.0 362.0 20EC.0 20ED.0 20EE.0 20EF.0 336 337.0 20D8.0 20D9.0 20DA.0 \
    20E5.0 20EA.0 20EB.0 20DD 20DE.0 20DF.0 20E0.0 20E2.0 20E3.0 20E4.0 3099-309A 335 305 309 \
    30F-311 31B 321-326 32D-32E 330-331 334 339 345 358 360-361 483 5B0-5B8 5C7.0 5B9 5BA.0 5BB \
    5C2 5C1 5BC 5BF 64B-655 65F 656-65E 670 302A-302F 20D0-20D2 20D3.0 20D4-20D7 20DB-20DC 20E1 \
    20E6-20E9";

/// Points that count for nothing.
const IGNORED: &str = "\
    0-8 E-1F 7F-84 86-9F AD 34F 488-489 591-5AF 5BD 5C4-5C5 600-605 610-61A 61C 640 6D6-6DD \
    6DF-6E4 6E7-6E8 6EA-6ED 200B-200F 202A-202E 2060-2064 2066-206F";

/// Letters composed with a mark.
const COMPOSED: &str = "\
    +300 C0=41 C8=45 CC=49 D2=4F D9=55 E0=61 E8=65 EC=69 F2=6F F9=75 1DB=DC 1DC=FC 1F8=4E 1F9=6E \
    400=415 40D=418 450=435 45D=438 1E14=112 1E15=113 1E50=14C 1E51=14D 1E80=57 1E81=77 1EA6=C2 \
    1EA7=E2 1EB0=102 1EB1=103 1EC0=CA 1EC1=EA 1ED2=D4 1ED3=F4 1EDC=1A0 1EDD=1A1 1EEA=1AF 1EEB=1B0 \
    1EF2=59 1EF3=79 +301 C1=41 C9=45 CD=49 D3=4F DA=55 DD=59 E1=61 E9=65 ED=69 F3=6F FA=75 FD=79 \
    106=43 107=63 139=4C 13A=6C 143=4E 144=6E 154=52 155=72 15A=53 15B=73 179=5A 17A=7A 1D7=DC \
    1D8=FC 1F4=47 1F5=67 1FA=212B 1FB=E5 1FC=C6 1FD=E6 1FE=D8 1FF=F8 344=308 385=A8 386=391 \
    388=395 389=397 38A=399 38C=39F 38E=3A5 38F=3A9 390=3CA 3AC=3B1 3AD=3B5 3AE=3B7 3AF=3B9 \
    3B0=3CB 3CC=3BF 3CD=3C5 3CE=3C9 3D3=3D2 403=413 40C=41A 453=433 45C=43A 1E08=C7 1E09=E7 \
    1E16=112 1E17=113 1E2E=CF 1E2F=EF 1E30=4B 1E31=6B 1E3E=4D 1E3F=6D 1E4C=D5 1E4D=F5 1E52=14C \
    1E53=14D 1E54=50 1E55=70 1E78=168 1E79=169 1E82=57 1E83=77 1EA4=C2 1EA5=E2 1EAE=102 1EAF=103 \
    1EBE=CA 1EBF=EA 1ED0=D4 1ED1=F4 1EDA=1A0 1EDB=1A1 1EE8=1AF 1EE9=1B0 +302 C2=41 CA=45 CE=49 \
    D4=4F DB=55 E2=61 EA=65 EE=69 F4=6F FB=75 108=43 109=63 11C=47 11D=67 124=48 125=68 134=4A \
    135=6A 15C=53 15D=73 174=57 175=77 176=59 177=79 1E90=5A 1E91=7A 1EAC=1EA0 1EAD=1EA1 1EC6=1EB8 \
    1EC7=1EB9 1ED8=1ECC 1ED9=1ECD +303 C3=41 D1=4E D5=4F E3=61 F1=6E F5=6F 128=49 129=69 168=55 \
    169=75 1E7C=56 1E7D=76 1EAA=C2 1EAB=E2 1EB4=102 1EB5=103 1EBC=45 1EBD=65 1EC4=CA 1EC5=EA \
    1ED6=D4 1ED7=F4 1EE0=1A0 1EE1=1A1 1EEE=1AF 1EEF=1B0 1EF8=59 1EF9=79 +304 100=41 101=61 112=45 \
    113=65 12A=49 12B=69 14C=4F 14D=6F 16A=55 16B=75 1D5=DC 1D6=FC 1DE=C4 1DF=E4 1E0=226 1E1=227 \
    1E2=C6 1E3=E6 1EC=1EA 1ED=1EB 22A=D6 22B=F6 22C=D5 22D=F5 230=22E 231=22F 232=59 233=79 \
    4E2=418 4E3=438 4EE=423 4EF=443 1E20=47 1E21=67 1E38=1E36 1E39=1E37 1E5C=1E5A 1E5D=1E5B +306 \
    102=41 103=61 114=45 115=65 11E=47 11F=67 12C=49 12D=69 14E=4F 14F=6F 16C=55 16D=75 40E=423 \
    419=418 439=438 45E=443 4C1=416 4C2=436 4D0=410 4D1=430 4D6=415 4D7=435 1E1C=228 1E1D=229 \
    1EB6=1EA0 1EB7=1EA1 +307 10A=43 10B=63 116=45 117=65 120=47 121=67 130=49 17B=5A 17C=7A 226=41 \
    227=61 22E=4F 22F=6F 1E02=42 1E03=62 1E0A=44 1E0B=64 1E1E=46 1E1F=66 1E22=48 1E23=68 1E40=4D \
    1E41=6D 1E44=4E 1E45=6E 1E56=50 1E57=70 1E58=52 1E59=72 1E60=53 1E61=73 1E64=15A 1E65=15B \
    1E66=160 1E67=161 1E68=1E62 1E69=1E63 1E6A=54 1E6B=74 1E86=57 1E87=77 1E8A=58 1E8B=78 1E8E=59 \
    1E8F=79 1E9B=17F +308 C4=41 CB=45 CF=49 D6=4F DC=55 E4=61 EB=65 EF=69 F6=6F FC=75 FF=79 178=59 \
    3AA=399 3AB=3A5 3CA=3B9 3CB=3C5 3D4=3D2 401=415 407=406 451=435 457=456 4D2=410 4D3=430 \
    4DA=4D8 4DB=4D9 4DC=416 4DD=436 4DE=417 4DF=437 4E4=418 4E5=438 4E6=41E 4E7=43E 4EA=4E8 \
    4EB=4E9 4EC=42D 4ED=44D 4F0=423 4F1=443 4F4=427 4F5=447 4F8=42B 4F9=44B 1E26=48 1E27=68 \
    1E4E=D5 1E4F=F5 1E7A=16A 1E7B=16B 1E84=57 1E85=77 1E8C=58 1E8D=78 1E97=74 +309 1EA2=41 1EA3=61 \
    1EA8=C2 1EA9=E2 1EB2=102 1EB3=103 1EBA=45 1EBB=65 1EC2=CA 1EC3=EA 1EC8=49 1EC9=69 1ECE=4F \
    1ECF=6F 1ED4=D4 1ED5=F4 1EDE=1A0 1EDF=1A1 1EE6=55 1EE7=75 1EEC=1AF 1EED=1B0 1EF6=59 1EF7=79 \
    +30A C5=41 E5=61 16E=55 16F=75 1E98=77 1E99=79 212B=41 +30B 150=4F 151=6F 170=55 171=75 \
    4F2=423 4F3=443 +30C 10C=43 10D=63 10E=44 10F=64 11A=45 11B=65 13D=4C 13E=6C 147=4E 148=6E \
    158=52 159=72 160=53 161=73 164=54 165=74 17D=5A 17E=7A 1CD=41 1CE=61 1CF=49 1D0=69 1D1=4F \
    1D2=6F 1D3=55 1D4=75 1D9=DC 1DA=FC 1E6=47 1E7=67 1E8=4B 1E9=6B 1EE=1B7 1EF=292 1F0=6A 21E=48 \
    21F=68 +30F 200=41 201=61 204=45 205=65 208=49 209=69 20C=4F 20D=6F 210=52 211=72 214=55 \
    215=75 476=474 477=475 +311 202=41 203=61 206=45 207=65 20A=49 20B=69 20E=4F 20F=6F 212=52 \
    213=72 216=55 217=75 +31B 1A0=4F 1A1=6F 1AF=55 1B0=75 +323 1E04=42 1E05=62 1E0C=44 1E0D=64 \
    1E24=48 1E25=68 1E32=4B 1E33=6B 1E36=4C 1E37=6C 1E42=4D 1E43=6D 1E46=4E 1E47=6E 1E5A=52 \
    1E5B=72 1E62=53 1E63=73 1E6C=54 1E6D=74 1E7E=56 1E7F=76 1E88=57 1E89=77 1E92=5A 1E93=7A \
    1EA0=41 1EA1=61 1EB8=45 1EB9=65 1ECA=49 1ECB=69 1ECC=4F 1ECD=6F 1EE2=1A0 1EE3=1A1 1EE4=55 \
    1EE5=75 1EF0=1AF 1EF1=1B0 1EF4=59 1EF5=79 +324 1E72=55 1E73=75 +325 1E00=41 1E01=61 +326 \
    218=53 219=73 21A=54 21B=74 +327 C7=43 E7=63 122=47 123=67 136=4B 137=6B 13B=4C 13C=6C 145=4E \
    146=6E 156=52 157=72 15E=53 15F=73 162=54 163=74 228=45 229=65 1E10=44 1E11=64 1E28=48 1E29=68 \
    +328 104=41 105=61 118=45 119=65 12E=49 12F=69 172=55 173=75 1EA=4F 1EB=6F +32D 1E12=44 \
    1E13=64 1E18=45 1E19=65 1E3C=4C 1E3D=6C 1E4A=4E 1E4B=6E 1E70=54 1E71=74 1E76=55 1E77=75 +32E \
    1E2A=48 1E2B=68 +330 1E1A=45 1E1B=65 1E2C=49 1E2D=69 1E74=55 1E75=75 +331 1E06=42 1E07=62 \
    1E0E=44 1E0F=64 1E34=4B 1E35=6B 1E3A=4C 1E3B=6C 1E48=4E 1E49=6E 1E5E=52 1E5F=72 1E6E=54 \
    1E6F=74 1E94=5A 1E95=7A 1E96=68 +653 622=627 +654 623=627 624=648 626=64A 6C0=6D5 6C2=6C1 \
    6D3=6D2 +655 625=627 +3099 304C=304B 304E=304D 3050=304F 3052=3051 3054=3053 3056=3055 \
    3058=3057 305A=3059 305C=305B 305E=305D 3060=305F 3062=3061 3065=3064 3067=3066 3069=3068 \
    3070=306F 3073=3072 3076=3075 3079=3078 307C=307B 3094=3046 309E=309D 30AC=30AB 30AE=30AD \
    30B0=30AF 30B2=30B1 30B4=30B3 30B6=30B5 30B8=30B7 30BA=30B9 30BC=30BB 30BE=30BD 30C0=30BF \
    30C2=30C1 30C5=30C4 30C7=30C6 30C9=30C8 30D0=30CF 30D3=30D2 30D6=30D5 30D9=30D8 30DC=30DB \
    30F4=30A6 30F7=30EF 30F8=30F0 30F9=30F1 30FA=30F2 30FE=30FD +309A 3071=306F 3074=3072 \
    3077=3075 307A=3078 307D=307B 30D1=30CF 30D4=30D2 30D7=30D5 30DA=30D8 30DD=30DB";

/// Points that are another point.
const EQUAL: &str = "\
    340=300 341=301 343=313 374=2B9 37E=3B 387=B7 2000=2002 2001=2003 2126=3A9 212A=4B";

/// The groups of marks that change places.
const PLACES: &str = "\
    334-338 20D2-20D3 20D8-20DA 20E5-20E6 20EA-20EB / 3099-309A / 5B0 / 5B1 / 5B2 / 5B3 / 5B4 / \
    5B5 / 5B6 / 5B7 / 5B8 5C7 / 5B9-5BA / 5BB / 5BC / 5BD / 5BF / 5C1 / 5C2 / 64B / 64C / 64D / \
    618 64E / 619 64F / 61A 650 / 651 / 652 / 670 / 321-322 327-328 / 31B / 302A / 316-319 31C-320 \
    323-326 329-333 339-33C 347-349 34D-34E 353-356 359-35A 591 596 59B 5A2-5A7 5AA 5C5 655-656 \
    65C 65F 6E3 6EA 6ED 20E8 20EC-20EF / 59A 5AD 302D / 302E-302F / 5AE 302B / 300-314 33D-33F 342 \
    346 34A-34C 350-352 357 35B 363-36F 483-487 592-595 597-599 59C-5A1 5A8-5A9 5AB-5AC 5AF 5C4 \
    610-617 653-654 657-65B 65D-65E 6D6-6DC 6DF-6E2 6E4 6E7-6E8 6EB-6EC 20D0-20D1 20D4-20D7 \
    20DB-20DC 20E1 20E7 20E9 20F0 / 315 31A 358 302C / 35C 35F 362 / 35D-35E 360-361 / 345";

/// Composed points whose letter and mark have a rank of their own.
const CONTRACTIONS: &str = "\
    419 439 622 623 624 625 626";

/// Points that are another form of an ideograph.
const IDEOGRAPH_FORMS: &str = "\
    3038=5341 3039=5344 303A=5345";

/// The ideographs in their order.
const IDEOGRAPHS: &str = "\
    4E00+12 4E90 5344 4E0D+6 4E17 4E14+2 4E18+13 4E3D 9FD6 4E26+1 9FD7 4E28+3 4E2D+11 4E49 4E39+3 \
    4E3E+10 4E4A+2 5C39 4E4D+16 9FB4 4E5E+2 4E63+44 4E91+284 9FC7 4FAE+140 503C+3 503B 5040+105 \
    9FD8 50AA+35 9FD9 50CE+35 50F3+1 50F2 50F5+41 512B 9FDA 511F+11 512C+60 6C3D 5169+11 9FB9 \
    5175+4 517B 517A 517C+16 56D8 518D+8 6700 5196+37 9FD1 51BC+35 9FDB 51E0+136 526A+7 5276 5269 \
    5272+3 5277+59 52B4 52B3 52B5+33 52D8+83 9FA8 532C+23 5345+5 534C 534B 534D+9 9FBA 5357+38 \
    537F 537E 5380+31 8652 53A0+3 53A9 53A4+4 53AA+1 53AF 53AC+2 53B0+50 58E1 53E3+373 555A+4 \
    5560+10 556C+13 5559 556B 557A+18 558E+48 558D 55BF+54 9FFD 55F6+40 5621+6 5651 5653 561F+1 \
    5628+40 5652 5654 5656+7 5674 565E+21 5675+30 56BA 5694+37 56BB+9 56CD 56C5+6 56CE 56CC 56CF+8 \
    56D9+3 9FB1 56DD+46 570F 570C+2 5710+17 9FB6 5722+147 57CE 9FCD 57B6+23 57CF+26 57EB+41 57EA \
    5815+39 583E+4 5844+4 9FFE 583D 5843 5849+94 58A9+35 9FB3 58CD+10 9FBC 58D8+8 58E2+38 590A+2 \
    5909 590D+4 5913 5912 5914+53 594B+2 5954 594E+5 5955+1 594A 5957+53 598E+73 598D 59D8+19 \
    59ED+22 5A05+3 59EC 5A09+34 5A2D+7 5A3D 5A2C 5A35+7 5A3E+81 5A91+30 5ACF 5A90 5AB0+30 5AD0+82 \
    5B34 5B23+16 5B35+3 5B3A+3 5B39 5B3E+50 5B72 5B71 5B73+51 5BA8+3 5BA7 5BAC+41 5BEA 5BD6+19 \
    5BEB+23 5C06 5C03+2 5C07+14 9FB8 5C16+34 5C3A+55 4E62 5C72+26 5C8E+55 5C8D 5CC6+131 5D4B+18 \
    5D4A 5D5E+92 5DBC+6 5DBB 5DC3+10 5DCF+1 5DCE 5DD1+4 5DD7 5DD6 5DD8+8 5DE2+101 5E49+6 5E48 \
    5E51+8 5E5B 5E5A 5E5C+29 4E61 5E7A+26 5E98 5E95+2 5E99+42 5ECA 5EC5+4 5ECB+1 9FEE 5EC4 5ECD+32 \
    9F90 5EEE+123 5F6B+16 9FC8+1 5F7C+17 5F94 5F8E+5 5F95+4 5F9B+8 5F9A 5FA4+13 5FB3+1 5FB2 \
    5FB5+369 6168 6127+64 6169+81 61BC+24 61BB 61D5+74 6226 6220+5 6227+8 6231 6230 6232 6234 6233 \
    6235+24 9FB5 624E 6250+6 624F 6257+7 6260+12 625F 626D+10 6279+44 6278 62A6+267 63B3+10 63B2 \
    63BE+6 63C6+63 641C 6406+21 641D+19 6432+24 63C5 644B+10 6457+45 6487 6431 6456 6485+1 6488+50 \
    64C6 64BB+10 64C7+29 64E6+11 64E5 64F2+30 6512 6511 6513+17 6526+1 9FDC 6525 6528+36 555F \
    654D+29 656D 656B+1 656E+21 8D01 6584+66 65CA 65C7+2 65CB+139 52D7 6657+18 66FD 666A+25 6691 \
    6684+12 6692+59 9FA7 66CE+9 66DA 66D8+1 66DB+29 66FA 66F9 66FB+1 66FE+1 6701+15 6712+14 6722 \
    81A4 6723+1 6726+67 6781 676A+22 6782+232 9FC4 686B+286 698B+1 6994 6998 698A 698D+6 6995+2 \
    6999+72 69E9 6A2E 69E2+6 69EA+67 6A2F+2 6A65 6A74 6A32+50 6A66+13 6A75+113 6AEB 6AED 6AE7+3 \
    6AEC 6AEE+8 6AF8+13 6B0C 6AF7 6B06+5 6B0D+16 9FDD 6B1E+4 6B24 6B23 6B25+61 9FB0 6B63+78 9FDE \
    6BB2+129 9FEB 6C34+1 6C3A 6C36+3 6C3B+1 6C3E+38 6C77 6C65+17 6C78+97 6CDB+25 6CF6+8 6CDA \
    6CFF+13 6D0E+7 6D17+62 6D0D 6D16 6D56+66 6D9A+15 6D99 6DAA+88 6E04+19 6E1A 6E74 6E03 6E18+1 \
    6E1B+88 6E75+11 6E82+10 6ECB 6EDE 9FCC 9FFF 6E81 6E8D+61 6ECD+12 6EDB+2 6EDF+11 6F13 6ECC 6EDA \
    6EEB+31 6F0C+6 6F14+40 6F3E+15 6F0B 6F3D 6F4E+49 6F81+23 6F9A+3 6FD0 9FF0 6F99 6F9E+49 6FD1+2 \
    6FD6 6F80 6FD4+1 6FD7+27 6FF4+32 6FF3 7015+56 704F+20 704E 7064+15 7087 7074+18 7088+139 \
    7115+3 7114 7119+39 716E 7141+25 715C+17 716F+9 717A 715B 7179 717B+30 71A6 84B8 719A+11 \
    71A7+14 9ED9 9FA6 9FBD 71B6+65 9FEA 71F8+18 720C+2 7215 720B 720F+5 7216+29 5655 7234+10 4E2C \
    723F+64 7281 7280 7282+159 732A 7322+7 732B+14 7341 733A+6 7342+1 7345+5 7344 734C+9 734B \
    7356+51 738B 738A 738C+37 9FF1 73B2+64 7409 73F3+3 73F8+16 740A+9 73F7 7414+9 741F+29 741E \
    743D+79 748E 7493 748D 748F+3 7494+13 74A3+1 74A2 74A5+149 753C 753B 753D+34 7561+6 7569 7570 \
    756A+5 7572+8 7571 757B+52 75BA 75B0+9 75BB+93 761F 7627 7619+5 7620+6 7628+23 764A 7640+9 \
    764B+22 7663 7662 7664+36 7560 7689+44 9FBE 76B6+34 76DB 76D9+1 76DC+80 773F 772D+17 7741 7740 \
    7742+15 9FC3 7752+14 7762+11 7761 776E+103 77D7+2 77D6 77DA+39 6CF5 7802+63 9FEC 7842+25 9FCE \
    785C+33 787F+29 78B0 787E 789D+18 78B1+8 78C1 78BA+6 78C2+23 78DC 78E4 78DA+1 78DD+6 78E5+105 \
    89C6 9FC6 794F+22 7967+8 7966 7970+8 7984 8996 7979+10 7985+42 9FC5 79B0+13 842C 79BE+64 7A06 \
    79FF+6 7A07+7 9FDF 7A0F+36 7A4A 7A34+20 7A4B+7 7A49 7A53+28 9FE0 7A70 7A73 7A71+1 7A74+106 \
    7AE1+12 7AEF+1 7AEE 7AF1+18 7B05+57 7B04 7B3F+65 7BC0 7B81+62 7BC1+7 7BCA+9 7BC9 7BD4+27 7C11 \
    7C15 7BF0+32 7C12+2 7C16+57 7C55+1 7C50+4 7C57+17 7C6A 7C69 7C6B+11 5A04 7C77+26 7568 7C92+11 \
    7CA3 7C9E+4 7CA4+17 7CC0 7CB6+9 7CC1+23 9FEF 7CD9+9 7CE8 7CE3+4 7CE9+7 7CF2 7CF1 7CF3+6 7E9F \
    7CFA+5 7EA0 7D00+9 7EA1+10 7EB6 7D0A+29 7EAC+9 7EB7+7 7D28+36 7EBF+17 7D4D+13 7D5C+27 7ED1+14 \
    7D5B 7D78+35 7EE0+8 7D9C+54 7DD4+1 7EE9+24 7DD3 7DD6+49 7F02+22 7E08+32 7F19+11 7E29+30 7E49+1 \
    7E4C+1 7F25+6 7E48 7E4E+23 7E67 7E71 7F2C+3 7E4B 7E66 7E68+8 7E72+8 7F30+4 7E7B+23 7F35 \
    7E93+11 7F36+4 7F3C 7F3B 7F3D+49 7F72 7F6F+2 7F73+22 9FE1 7F8A+10 7F96+3 7F95 7F9A+92 7FFC \
    7FF7+4 7FFD+87 8060 8055+10 8061+2 9FE2 8064+7 9FE3 806C+1 806F+4 806E 8074+3 9FE4 8078+73 \
    6711 80C2+42 8109 80ED+27 810A+80 5E50 6721 815B+72 6725 81A5+48 81D7+1 81D6 81D9+44 8207+1 \
    8206 8209+104 9FE5 8272+8 9FB7 827B+67 82C0+15 833E 82BF 82D0+65 8313+2 8312 8316+6 831E+4 \
    8324+25 833F+19 8354+22 836C+3 9FD2 831D 8323 836B 8370+60 83AE+15 9FCA 8353 83BE+106 8457 \
    9FBF 83AD 8429+2 842D+41 8458+55 9FD3 8490+39 84B9+239 85AA+2 85AE 9FA9 85A9 85AD 85AF+36 8624 \
    85D4+25 85EF+6 85EE 85F6+27 8613+1 8622 8612 8615+12 8623 8625+11 8632+5 9FC0 9FE6 8631 \
    8638+25 8653+1 5F6A 8655+50 8689+33 86AC 86AB 86AD+34 8688 86D0+5 86D7+29 86D6 86F5+34 872B \
    8746 8718+18 872C+25 8747+49 877A+6 87E1 8779 8781+95 87E2+19 8801 880E 87F6+10 8802+11 \
    880F+21 8834 8825+14 8835+121 88B0 88AF 88B1+52 88E7+29 88E6 8905+45 8934 8933 8935+16 8954 \
    8946+13 8955 9FCB 8956+30 897D 8975+7 897E+13 89C1 898C 8999 89C2 898D+1 89C3 898F+5 89C4+1 \
    8995 8997+1 899A 89C7+2 899B+1 89CA 899D+4 89CB 89A2+3 89CC+1 89A6+4 89CE 89AB+4 89CF 89B0+3 \
    89D0+1 89B4+12 89D2+9 89DD+1 89DC 89DF+21 9D64 89F5+12 8BA0 8A02+6 8BA1+4 8A09+17 8BA6+11 \
    8A1B+24 8BB2+14 8A34+44 8BC1+17 8A61+41 8AA0 9FC1 8BD3+22 8A8B+20 8AA1+13 8BEA+12 8AAF+43 8AE9 \
    8BF7+19 8ADB+13 8AEA+25 8C0B+19 8B04+30 8C1F+8 8B23+27 8C28+4 8B3F+13 8B4E+14 9FBB 8C2D+5 8B4D \
    8B5D+21 8C33+2 8B73+35 8C36 8B97+8 8C37+20 9FF2 8C4C+41 8C77 8C76 8C78+37 8D1D 8C9E+2 8D1E+2 \
    8CA1+3 8D21+1 8CA5+9 8D23+12 8CAF+18 8D30+11 8CC2+12 8D3C+10 8CCF+9 8D47+3 8CD9+19 8D4B+10 \
    8CED+8 8D56+1 8CF6+7 8D58+3 8CFE+2 8D02+3 8D5C 8D06+6 8D5D+3 8D0D+2 8D61+1 8D10+11 8D63 8D1C \
    8D64+17 9FAA 8D76+69 8DBD+33 8DF5 8DBC 8DDF+21 8DF6+52 8E2C+3 8E3A 8E2B 8E30+9 8E3B+44 8E6E \
    8E80 8E68+5 8E6F+16 8E81+38 8EA9+1 8EA8 8EAB+31 8F66 8ECB 8F67 8ECC+1 8F68 8ECE+7 8F69+2 \
    8ED6+13 8F6C+4 8EE4+8 8EEE+15 9FAB 8F71+10 8EED 8EFE+14 8F7C+7 8F0D+8 8F84+2 8F16+22 8F87+7 \
    8F2D+15 8F8F+5 8F3D+8 8F95+2 8F46+6 9FC2 8F98 8F4D+7 8F99+1 8F55+16 8F9B+34 5DE1 8FBE+33 8FEC \
    8FE0+11 8FED+132 9073 9072 9074+8 9086 907D+8 9089 9087+1 908A+71 90D3 90D2 90D4+108 9142 9141 \
    9143+143 9485 91D3+1 9486+1 91D5+13 9488+4 91E3+25 948D+10 91FD+47 9498+23 922D+71 928F 9FAF \
    94B0+30 9FED 9275+6 927D+17 9290+33 94CF+40 92B2+68 94F8+29 9FCF 927C 92F7+48 9329+29 9348 \
    9FAC 9516+27 9328 9347 9349+62 9532+19 9388+32 93AA+21 9FB2 9546+15 9FD4 93A9 93C0+50 93F9 \
    9556+10 93F3 93F5+3 93FA+46 9561+10 93F4 9429+24 956C+5 9442+18 9467 9572 9455+17 9573+1 \
    9468+11 9575+1 9474+16 9577+1 957F 9579+5 9580 95E8 9581+1 95E9 9583+2 95EA 9586+4 95EB+4 \
    958B+12 95F0+7 9598+8 95F8+1 95A1+9 95FA+8 95AB+9 9603+3 95B5+1 95B8+10 9607+9 95B7 95C3+12 \
    9611+4 95D0+8 9616+3 95D9+4 961A 95DE+8 961B 95E7 961C+61 965B+14 965A 966A+36 9690 968F \
    9691+36 9FE7 96B6+152 9FE8 974F+124 97E6 97CC 97E7 97CD+1 97E8 97CF+6 97E9 97D6+4 97EA+1 \
    97DC+3 97EC 97DB 97E0+5 97ED+6 7ADF+1 97F4+13 9875 9802+2 9876+1 9805+4 9878+3 980A+9 987C+8 \
    9814+6 9885+3 981B+8 9826+6 9889+6 9824+1 982D+16 9890+6 983F+11 9897 983E 984B+10 9898+5 \
    9856+8 989E+3 985F+9 98A2+1 9869+2 98A4 986C+3 98A5 9870 98A6 9871+1 98A7 9873+1 98A8 98CE \
    98A9+1 98CF 98AB+6 98D0+2 98B2+5 98D3 98B8+2 98D4 98D6 98BB+5 98D5 98D7 98C1+3 98D8 98C5+5 \
    98D9+1 98CB+2 98DB 98DE 98DC+1 98DF+1 9963 98E1+3 9964+1 98E5+3 9966+1 98E9+9 9968+6 98F3+6 \
    98FB+4 996F+5 98FA 9900+15 9975+7 9910+9 991D 997D+5 991A+2 991E+11 9983+3 992A+11 9937 9987+1 \
    998A+1 9936 9938+10 9989 998C+4 9943+6 9991+1 994A+9 9993+1 9954+14 9995+23 9A6C 99AD+1 9A6D \
    99AF+6 9A6E+2 99B6+17 9A71+3 99C8+24 9A75+11 99E1+17 9A81+8 99F4+15 9A8A+5 99F3 9A04+15 9A90+6 \
    9A14+20 9A97+4 9A29+15 9A9C+3 9A39+14 9FAD 9AA0+2 9A48+13 9AA3 9A56+9 9AA4 9A60+3 9AA5 9A64+3 \
    9FAE 9AA6+1 9A68+3 9AA8+83 9B07 9AFC+10 9B08+16 9B1D 9B19+3 9B1E+60 9C7C 9B5B+3 9C7D 9B5F+3 \
    9C7E 9B63+22 9C7F+4 9FD5 9B7A+30 9BA3 9C84+12 9FF4 9B99+9 9BA4+16 9BBA 9C91+14 9BB5+4 9BBB+24 \
    9BFD 9CA0+12 9FF5+1 9BD4+33 9BFB 9CAD+14 9BF6+4 9BFC 9BFE+29 9C20 9CBC+1 9CBF+12 9FF7 9C1C+3 \
    9C21+15 9FD0 9CBE 9CCC+6 9C31+23 9DE0 9FF3 9CD3+8 9FF8+1 9C49+18 9CDC+3 9C5C+11 9C69+2 9CE0+3 \
    9C68 9C6C+4 9CE4 9C71+8 9FE9 9C7A+1 9CE5 9E1F 9CE6+10 9E20+1 9CF1+5 9E22+2 9CF7+18 9D0B+3 \
    9E25+4 9D0A 9D0F+29 9E2A+12 9D2D+28 9E37+8 9D4A+25 9D65 9E40+8 9FFA 9D66+41 9D91 9E49+11 9D90 \
    9D92+25 9E55+2 9E59+3 9DAC+30 9DCC+3 9E58 9E5D+7 9DCB 9DD0+15 9E65+3 9DE1+23 9DFA+2 9E69+3 \
    9DF9 9DFD+13 9E6D+3 9E0B+7 9E71+1 9E13+7 9E73+1 9E1B+3 9E75+4 9E7E 9E7A+3 9E7F+44 9EB8 9EAC+8 \
    9EB9 9EB5 9EBA 9EB6+1 9EBB+23 58A8 9ED3+5 9EDA+37 9F0B 9F00+2 9F0C 9F03+6 9F0D 9F0A 9F0E+30 \
    9FFB+1 9F2D+29 9F50 9F4B+4 9F51+1 9F7F 9F53+1 9F80 9F55 9F81 9F56+2 9F82 9F59+8 9F63 9F83+3 \
    9F62 9F64+5 9F87+1 9F6A+2 9F89+1 9F6D+10 9F8B+1 9F78+6 9F8D 9F99 9F8E+1 9F91+4 9F9A+1 9F96+2 \
    9F9C 9F9F 9F9D+1 9FA0+5";
// END GENERATED

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const RECORD: &str = include_str!("../../../lanes/t23/locale_compare_probe.out");

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row of the record"))
            .filter(|row| row["kind"] == kind)
            .collect()
    }

    fn items(kind: &str) -> Vec<String> {
        let split = |row: &Value| -> Vec<String> {
            let text = row["items"].as_str().expect("items");
            text.split(' ').map(String::from).collect()
        };
        rows(kind).iter().flat_map(split).collect()
    }

    fn point(code: &str) -> char {
        u32::from_str_radix(code, 16)
            .ok()
            .and_then(char::from_u32)
            .expect("a code point")
    }

    fn with(sensitivity: Sensitivity) -> CompareOptions<'static> {
        CompareOptions {
            sensitivity,
            ..CompareOptions::default()
        }
    }

    /// Fails with the number of differences and the first five.
    fn settle(what: &str, wrong: &[String]) {
        let first = &wrong[..wrong.len().min(5)];
        assert!(
            wrong.is_empty(),
            "{what}: {} differ: {first:?}",
            wrong.len()
        );
    }

    /// The names of a row, or its answer.
    fn names(value: &Value) -> Vec<String> {
        let list = value.as_array().expect("names");
        let text = |name: &Value| name.as_str().expect("a name").to_string();
        list.iter().map(text).collect()
    }

    #[test]
    fn every_single_point_stands_where_node_puts_it() {
        let order: Vec<(char, char)> = items("order")
            .iter()
            .map(|item| (item.as_bytes()[0] as char, point(&item[1..])))
            .collect();
        assert_eq!(order.len(), 2724);
        let mut wrong = Vec::new();
        for pair in order.windows(2) {
            let (left, right) = (pair[0].1.to_string(), pair[1].1.to_string());
            let signs = [Sensitivity::Base, Sensitivity::Accent, Sensitivity::Variant]
                .map(|it| locale_compare(&left, &right, with(it)));
            let expected = match pair[1].0 {
                '<' => [Ordering::Less; 3],
                ';' => [Ordering::Equal, Ordering::Less, Ordering::Less],
                ',' | '.' => [Ordering::Equal, Ordering::Equal, Ordering::Less],
                _ => [Ordering::Equal; 3],
            };
            if signs != expected {
                wrong.push(format!("{:x} {:x}", pair[0].1 as u32, pair[1].1 as u32));
            }
        }
        settle("neighbours", &wrong);
        let mut sorted: Vec<char> = order.iter().map(|it| it.1).collect();
        sorted.sort_unstable();
        sorted.sort_by(|left, right| {
            let options = CompareOptions::default();
            locale_compare(&left.to_string(), &right.to_string(), options)
        });
        assert!(sorted.iter().eq(order.iter().map(|it| &it.1)), "the sort");
    }

    #[test]
    fn ideographs_and_syllables_stand_where_node_puts_them() {
        let mut order = Vec::new();
        for run in items("han") {
            let (from, to) = run.split_once('-').unwrap_or((&run, &run));
            order.extend(point(from)..=point(to));
        }
        assert_eq!(order.len(), 20_992);
        assert_eq!(rows("hangul")[0]["wrong"], 0);
        let syllables: Vec<char> = ('\u{ac00}'..='\u{d7a3}').collect();
        let mut wrong = Vec::new();
        for pair in order.windows(2).chain(syllables.windows(2)) {
            let (left, right) = (pair[0].to_string(), pair[1].to_string());
            if locale_compare(&left, &right, with(Sensitivity::Base)) != Ordering::Less {
                wrong.push(format!("{:x} {:x}", pair[0] as u32, pair[1] as u32));
            }
        }
        settle("ideographs and syllables", &wrong);
    }

    #[test]
    fn a_composed_point_equals_its_parts() {
        let all = items("nfd");
        assert_eq!(all.len(), 650);
        let mut wrong = Vec::new();
        for item in all {
            let (composed, parts) = item.split_once('=').expect("a decomposition");
            let whole = point(composed).to_string();
            let split: String = parts.split('+').map(point).collect();
            let behind = format!("{split}a");
            if locale_compare(&whole, &split, CompareOptions::default()) != Ordering::Equal
                || locale_compare(&whole, &behind, CompareOptions::default()) != Ordering::Less
            {
                wrong.push(item);
            }
        }
        settle("decompositions", &wrong);
    }

    #[test]
    fn every_recorded_pair_has_the_signs_of_node() {
        let all = rows("pair");
        assert_eq!(all.len(), 2103);
        // The third sign is that of `case`, which the function does not offer.
        let ways = [
            (0, Sensitivity::Base, false),
            (1, Sensitivity::Accent, false),
            (3, Sensitivity::Variant, false),
            (4, Sensitivity::Base, true),
            (5, Sensitivity::Variant, true),
        ];
        let mut wrong = Vec::new();
        for (number, row) in all.iter().enumerate() {
            let text = |key: &str| row[key].as_str().expect("a text");
            for (index, sensitivity, numeric) in ways {
                let options = CompareOptions {
                    numeric,
                    ..with(sensitivity)
                };
                let sign = locale_compare(text("left"), text("right"), options) as i64;
                let back = locale_compare(text("right"), text("left"), options) as i64;
                if row["signs"][index] != sign || back != -sign {
                    wrong.push(format!("{number} {} sign {index}: {sign}", row["set"]));
                }
            }
        }
        settle("pairs", &wrong);
    }

    /// Fails with the key of a row and the first place that differs, never with the row.
    fn same(key: &str, own: &[String], node: &[String]) {
        assert_eq!(own.len(), node.len(), "{key}: the number of names");
        let place = own.iter().zip(node).position(|(own, node)| own != node);
        assert_eq!(place, None, "{key}: the first place that differs");
    }

    #[test]
    fn a_stable_sort_keeps_what_compares_equal() {
        let all = rows("sort");
        assert_eq!(all.len(), 4);
        for (number, row) in all.iter().enumerate() {
            let options = CompareOptions {
                numeric: row["options"]["numeric"] == true,
                ..with(match row["options"]["sensitivity"].as_str() {
                    Some("base") => Sensitivity::Base,
                    _ => Sensitivity::Variant,
                })
            };
            let mut sorted = names(&row["names"]);
            sorted.sort_by(|left, right| match row["sign"] == 1 {
                true => locale_compare(left, right, options),
                false => locale_compare(right, left, options),
            });
            same(&format!("sort {number}"), &sorted, &names(&row["out"]));
        }
        // The two listings that sort bare names, as node lists them: by their bytes.
        let listings = rows("listing");
        let bare = |row: &&Value| row["site"] == "list" || row["site"] == "workflow";
        let bare: Vec<&Value> = listings.iter().filter(bare).collect();
        assert_eq!(bare.len(), 6);
        for row in bare {
            let mut sorted = names(&row["names"]);
            sorted.sort_unstable();
            sorted.sort_by(|left, right| locale_compare(left, right, CompareOptions::default()));
            same(&row["case"].to_string(), &sorted, &names(&row["out"]));
        }
    }
}
