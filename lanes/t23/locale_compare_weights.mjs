// Lane t23 run 22: finds the weights behind node's comparer by asking the comparer alone (Intl does
// not hand out sort keys). Used by locale_compare_probe.mjs (which records them) and by
// locale_compare_scout.mjs. No fact comes from anywhere but Intl.Collator, String.normalize and the
// general categories of the regular expressions.
//
// THE MODEL. A text is decomposed (NFD). Every point of it, or a contraction (letter and mark with
// an order of their own), gives elements { p, s, t }:
//   p  the rank of the base letter (0: a mark, it has none); compared first, over the whole text;
//   s  1 for a letter, the rank of the mark otherwise; compared second, over the whole text;
//   t  the form (small, wide, raised, capital ...), a rank among the forms of one letter or mark.
// The rank of a form is even, the rank of a mark a multiple of STEP; every other one is a value that
// no single point of the range has, found between two that have one.
// With `numeric` a run of decimal digits is one number: p of "0" less a half, the count of its digits
// without the leading zeros, then the digits.
const STEP = 16;
export const RANGES = [
  [0x0000, 0x06ff], [0x1100, 0x1112], [0x1161, 0x1175], [0x11a8, 0x11c2], [0x1e00, 0x1eff],
  [0x2000, 0x214f], [0x3000, 0x30ff], [0xff01, 0xff5e],
];
export const HAN = [0x4e00, 0x9fff];
export const HANGUL = [0xac00, 0xd7a3];
const HIGH = "\uffff"; // Behind every letter, whatever follows it.

export const collators = (locale) => ({
  base: new Intl.Collator(locale, { sensitivity: "base" }),
  accent: new Intl.Collator(locale, { sensitivity: "accent" }),
  case: new Intl.Collator(locale, { sensitivity: "case" }),
  variant: new Intl.Collator(locale),
  numericBase: new Intl.Collator(locale, { numeric: true, sensitivity: "base" }),
  numericVariant: new Intl.Collator(locale, { numeric: true }),
});

export function derive(by) {
  const points = [];
  for (const [from, to] of RANGES)
    for (let at = from; at <= to; at += 1) {
      const text = String.fromCodePoint(at);
      if (!/\p{Cn}/u.test(text)) points.push(text);
    }
  const byCode = (left, right) => left.codePointAt(0) - right.codePointAt(0);
  const nfd = new Map();
  for (const text of points) if (text.normalize("NFD") !== text) nfd.set(text, text.normalize("NFD"));
  const contractions = [...nfd.keys()].filter((text) => {
    const first = [...nfd.get(text)][0];
    return by.base.compare(text, first) !== 0 && by.base.compare(first, "") !== 0;
  });
  const atoms = points.filter((text) => !nfd.has(text) || contractions.includes(text));

  // Marks: no base letter. Those equal to nothing at all are left out wholly.
  const ignored = atoms.filter((text) => by.variant.compare(text, "") === 0);
  const weights = new Map(ignored.map((text) => [text, []]));
  const marks = atoms.filter((text) => !weights.has(text) && by.base.compare(text, "") === 0);
  marks.sort((left, right) => by.variant.compare(left, right) || byCode(left, right));
  const markGroups = [];
  for (const text of marks) {
    const last = markGroups.at(-1);
    if (last && by.accent.compare(last[0], text) === 0) last.push(text);
    else markGroups.push([text]);
  }
  const rank = (group, text) => {
    let value = 0;
    for (let at = 1; at < group.length; at += 1) {
      if (by.variant.compare(group[at - 1], group[at]) !== 0) value += 2;
      if (group[at] === text) return value;
    }
    return 0;
  };
  markGroups.forEach((group, index) => {
    for (const text of group) weights.set(text, [{ p: 0, s: STEP * (index + 1), t: rank(group, text) }]);
  });

  // The ideographs in their order, as runs [first, last] of points that follow each other.
  const han = [];
  for (let at = HAN[0]; at <= HAN[1]; at += 1) han.push(String.fromCharCode(at));
  han.sort(by.variant.compare);
  const runs = [];
  for (const text of han) {
    const at = text.charCodeAt(0);
    if (runs.length && runs.at(-1)[1] === at - 1) runs.at(-1)[1] = at;
    else runs.push([at, at]);
  }
  // Points that are another form of an ideograph: [point, ideograph].
  const formsOfHan = atoms
    .filter((text) => !weights.has(text) && by.base.compare(text, han[0]) >= 0)
    .map((text) => [text, han.find((own) => by.base.compare(own, text) === 0)]);
  for (const [text, own] of formsOfHan)
    if (!own || by.accent.compare(own, text) !== 0 || by.variant.compare(own, text) >= 0) throw new Error("not a form of an ideograph");

  // Letters with a rank of their own, and the ones written with several.
  const letters = atoms.filter((text) => !weights.has(text) && !formsOfHan.some(([own]) => own === text));
  letters.sort((left, right) => by.variant.compare(left, right) || byCode(left, right));
  const classes = [];
  const expansions = [];
  for (const text of letters) {
    const last = classes.at(-1);
    if (last && by.base.compare(last[0], text) === 0) last.push(text);
    else if (last && by.base.compare(last[0] + HIGH, text) > 0) expansions.push(text);
    else classes.push([text]);
  }
  const forms = classes.map((group) => group.filter((text) => by.accent.compare(group[0], text) === 0));
  const spell = (text) => {
    const found = [];
    let prefix = "";
    for (;;) {
      let low = 0;
      let high = classes.length - 1;
      while (low < high) {
        const middle = (low + high + 1) >> 1;
        if (by.base.compare(prefix + classes[middle][0], text) <= 0) low = middle;
        else high = middle - 1;
      }
      found.push(low);
      prefix += classes[low][0];
      if (by.base.compare(prefix, text) === 0) return found;
      if (found.length > 8) throw new Error(`no spelling for ${text.codePointAt(0).toString(16)}`);
    }
  };
  const solve = (text) => {
    const spelling = spell(text);
    const parts = spelling.map((at) => ({ letter: at, mark: "", extra: 0 }));
    const write = (upTo = parts.length, tail = "", pick = (at) => forms[at][0]) =>
      parts.map((part, index) => pick(part.letter, index) + part.mark + (index === upTo - 1 ? tail : "")).join("");
    // The marks inside: the first place where the text is behind its bare spelling with the lowest mark.
    if (by.accent.compare(write(), text) !== 0) {
      const place = parts.findIndex((_, index) => by.accent.compare(write(index + 1, markGroups[0][0]), text) <= 0);
      if (place < 0) throw new Error(`no place for the mark of ${text.codePointAt(0).toString(16)}`);
      let below = -1;
      markGroups.forEach((group, index) => {
        if (by.accent.compare(write(place + 1, group[0]), text) <= 0) below = index;
      });
      const same = by.accent.compare(write(place + 1, markGroups[below][0]), text) === 0;
      parts[place].extra = STEP * (below + 1) + (same ? 0 : 1);
      if (same) parts[place].mark = markGroups[below][0];
    }
    // The forms, letter by letter, as long as each is the form of a single point.
    const chosen = parts.map(() => null);
    const values = parts.map(() => 0);
    const settled = parts.every((part) => part.extra % STEP === 0);
    for (let place = 0; settled && place < parts.length; place += 1) {
      const own = forms[parts[place].letter];
      const lowest = (at, index) => (index < place ? chosen[index] : index > place ? forms[at][0] : null);
      const highest = (at, index) => (index < place ? chosen[index] : index > place ? forms[at].at(-1) : null);
      let below = 0;
      own.forEach((form, index) => {
        if (by.variant.compare(write(0, "", (at, i) => lowest(at, i) ?? form), text) <= 0) below = index;
      });
      const within = by.variant.compare(write(0, "", (at, i) => highest(at, i) ?? own[below]), text) >= 0;
      values[place] = rank(own, own[below]) + (within ? 0 : 1);
      if (!within) break;
      chosen[place] = own[below];
    }
    return parts.flatMap((part, index) => {
      const letter = { p: part.letter + 1, s: 1, t: values[index] };
      return part.extra ? [letter, { p: 0, s: part.extra, t: 0 }] : [letter];
    });
  };
  classes.forEach((group, index) => {
    for (const text of group)
      if (forms[index].includes(text)) weights.set(text, [{ p: index + 1, s: 1, t: rank(forms[index], text) }]);
  });
  for (const text of letters) if (!weights.has(text)) weights.set(text, solve(text));
  // Several points of one spelling whose marks fall into one gap: ranked among themselves.
  const gaps = new Map();
  for (const text of letters) {
    const own = weights.get(text);
    if (!own.some((it) => it.s > 1 && it.s % STEP)) continue;
    const key = own.map((it) => `${it.p}.${it.s}`).join(" ");
    gaps.set(key, [...(gaps.get(key) ?? []), text]);
  }
  for (const group of gaps.values()) {
    let sub = 0;
    let form = 0;
    group.forEach((text, index) => {
      if (index && by.accent.compare(group[index - 1], text) !== 0) [sub, form] = [sub + 1, 0];
      else if (index && by.variant.compare(group[index - 1], text) !== 0) form += 2;
      if (sub > STEP - 2) throw new Error("a gap is too small");
      const own = weights.get(text);
      own.find((it) => it.s % STEP && it.s > 1).s += sub;
      own[0].t = form;
    });
  }
  // The same for forms: points of one spelling whose first own form falls into one gap.
  const same = new Map();
  for (const text of letters) {
    const own = weights.get(text);
    if (!own.some((it) => it.t % 2)) continue;
    const key = JSON.stringify(own);
    same.set(key, [...(same.get(key) ?? []), text]);
  }
  for (const group of same.values()) {
    let sub = 0;
    group.forEach((text, index) => {
      if (index && by.variant.compare(group[index - 1], text) !== 0) sub += 1;
      weights.get(text).find((it) => it.t % 2).t += sub / 8;
    });
    if (sub > 7) throw new Error("a gap of forms is too small");
  }

  // The groups of marks that change places in NFD, lowest first.
  const combining = points.filter((text) => /\p{M}/u.test(text) && !nfd.has(text));
  const before = (left, right) => (right + left).normalize("NFD") === left + right && left !== right;
  const moving = combining.filter((text) => combining.some((other) => before(text, other) || before(other, text)));
  moving.sort((left, right) => (before(left, right) ? -1 : before(right, left) ? 1 : 0) || byCode(left, right));
  const places = [];
  for (const text of moving) {
    if (places.length && !before(places.at(-1)[0], text)) places.at(-1).push(text);
    else places.push([text]);
  }
  return { formsOfHan, points, nfd, contractions, ignored, marks, letters, classes, expansions, weights, places, runs, moving };
}

export function model(found) {
  const { weights, nfd, contractions, classes, places, runs } = found;
  const pairs = new Map(contractions.map((text) => [nfd.get(text), weights.get(text)]));
  const place = new Map(places.flatMap((group, index) => group.map((text) => [text, index + 1])));
  const han = new Map();
  let next = classes.length + 1;
  for (const [from, to] of runs) for (let at = from; at <= to; at += 1) han.set(String.fromCharCode(at), next++);
  const zero = weights.get("0")[0].p;
  const digit = (text) => (/^\p{Nd}$/u.test(text ?? "") && weights.has(text) ? weights.get(text)[0].p - zero : -1);
  for (const [text, own] of found.formsOfHan) weights.set(text, [{ p: han.get(own), s: 1, t: 2 }]);
  const elements = (text, numeric) => {
    const points = [...text.normalize("NFD")];
    const out = [];
    while (points.length) {
      if (numeric && digit(points[0]) >= 0) {
        const digits = [];
        while (digit(points[0]) >= 0) digits.push(digit(points.shift()));
        while (digits[0] === 0) digits.shift();
        out.push(...[zero - 0.5, digits.length + 1, ...digits.map((it) => it + 1)].map((p) => ({ p, s: 1, t: 0 })));
        continue;
      }
      const first = points.shift();
      let own = han.has(first) ? [{ p: han.get(first), s: 1, t: 0 }] : weights.get(first);
      let last = 0;
      for (let at = 0; at < points.length; at += 1) {
        const here = place.get(points[at]) ?? 0;
        if (at > 0 && (here === 0 || here <= last)) { if (here === 0) break; continue; }
        const pair = pairs.get(first + points[at]);
        if (pair) { own = pair; points.splice(at, 1); break; }
        if (here === 0) break;
        last = here;
      }
      out.push(...(own ?? []));
    }
    return out;
  };
  const level = (left, right) => {
    for (let at = 0; at < Math.max(left.length, right.length); at += 1) {
      const step = (left[at] ?? -1) - (right[at] ?? -1);
      if (step) return Math.sign(step);
    }
    return 0;
  };
  return (left, right, strength = 3, numeric = false) => {
    const [one, two] = [elements(left, numeric), elements(right, numeric)];
    const take = (list, key) => (key === "p" ? list.filter((it) => it.p).map((it) => it.p) : list.map((it) => it[key]));
    for (const key of ["p", "s", "t"].slice(0, strength)) {
      const step = level(take(one, key), take(two, key));
      if (step) return step;
    }
    return 0;
  };
}

// A small generator of numbers with a fixed start: the same texts in every run.
export function* numbers(seed) {
  let state = seed >>> 0;
  for (;;) {
    state = (state + 0x6d2b79f5) >>> 0;
    let mixed = Math.imul(state ^ (state >>> 15), state | 1);
    mixed ^= mixed + Math.imul(mixed ^ (mixed >>> 7), mixed | 61);
    yield (mixed ^ (mixed >>> 14)) >>> 0;
  }
}
