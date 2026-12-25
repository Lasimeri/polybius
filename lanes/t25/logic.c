/* Run 5, deliverable 1: the browser binding of every LOGIC file of gui.tsv.
 *   tcc -Wall -Werror -run logic.c ROOT GUI_TSV OUT_DIR
 * Writes OUT_DIR/logic-files.tsv, one row per LOGIC file, sorted by path.
 * Counts are of TOKENS of the lexer of census_lib.h, so comments and strings do
 * not count; an import is told by its specifier.
 *
 * page uses: document, window, navigator followed by a member access (window.X
 * with X a timer, crypto or performance is counted apart as `timers`; with X a
 * preload global as `bridge`); every mention of localStorage, sessionStorage,
 * indexedDB; new ResizeObserver / IntersectionObserver / MutationObserver;
 * requestAnimationFrame / cancelAnimationFrame calls; addEventListener calls not
 * on window or document (those are counted there) that are bare or name a DOM
 * event. A name the file declares itself (const window = ..., or a parameter
 * `(window: T`) is not the page and is counted in `shadowed`.
 *
 * KIND, assigned by rule, first match:
 *   BROWSER-BOUND  page >= 10, or page >= 2 and 100*page >= 3*lines
 *   TRANSPORT      talk >= 5, or talk >= 1 and 100*talk >= 2*lines
 *                  talk = fetch + WebSocket + EventSource + ipcRenderer +
 *                         bridge + value imports of @zcode/rpc or @zcode/client
 *   STATE-HOOK     a call of one of React's own hooks, or a definition use<Name>
 *                  in a file that calls some use<Name>
 *   PURE           page 0, talk 0, no value import of react, no electron import
 *   UNCLEAR        the rest; column why says what kept it from PURE */
#include "census_lib.h"

static void rec_call(int from, const char *spec, char kind, int t) { (void)from; (void)spec; (void)kind; (void)t; }

enum { DOC, WIN, NAV, LOCAL, SESSION, IDB, OBS, RAF, LISTEN, TIMERS, SHADOW,
       REACT_IMP, REACT_HOOKS, OTHER_HOOKS, HOOK_DEFS, ELECTRON, IPC, BRIDGE, FETCH, WS, ES, RPC, ELEMENT, NC };
/* element_apis is told beside the kind and is not part of the rule */
static const char *const ELEM_NAMES[] = { "getBoundingClientRect", "querySelector", "querySelectorAll", "getComputedStyle", "classList",
    "scrollTop", "scrollLeft", "scrollIntoView", "offsetWidth", "offsetHeight", "clientWidth", "clientHeight", "DOMRect",
    "documentElement", "createElement", "appendChild", "parentElement", NULL };
static int element_name(const char *s) {
    size_t n = strlen(s);
    if (!strncmp(s, "HTML", 4) && n > 11 && !strcmp(s + n - 7, "Element")) return 1;
    for (const char *const *l = ELEM_NAMES; *l; l++) if (!strcmp(s, *l)) return 1;
    return 0;
}
static const char *CN[NC] = { "document", "window", "navigator", "localStorage", "sessionStorage", "indexedDB", "observers",
    "raf", "listeners", "timers", "shadowed", "react_value_imports", "react_hooks", "other_hooks", "hook_defs",
    "electron_imports", "ipc", "bridge", "fetch", "websocket", "eventsource", "rpc_imports", "element_apis" };

static int in_list(const char *s, const char *const *l) { for (; *l; l++) if (!strcmp(s, *l)) return 1; return 0; }
static const char *const BRIDGE_NAMES[] = { "zcode", "zcodiumDataRootDecision", "resourceManager", "__ZCODE_DEVICE_ID__",
    "zcodePluginSandbox", "cuaPermissionPanel", "zcodeBridge", "__zcodeCodingPlanWebviewNativeBridge__",
    "__zcodeEmbeddedBrowserJavaScriptDialog__", NULL };
static const char *const TIMER_NAMES[] = { "setTimeout", "clearTimeout", "setInterval", "clearInterval", "queueMicrotask", "crypto", "performance", NULL };
static const char *const DOM_EVENTS[] = { "click", "dblclick", "mousedown", "mouseup", "mousemove", "mouseenter", "mouseleave",
    "pointerdown", "pointerup", "pointermove", "pointercancel", "keydown", "keyup", "keypress", "resize", "scroll", "wheel",
    "focus", "blur", "focusin", "focusout", "visibilitychange", "beforeunload", "unload", "pagehide", "online", "offline",
    "storage", "popstate", "hashchange", "paste", "copy", "cut", "drag", "dragstart", "dragover", "drop", "dragend",
    "dragleave", "dragenter", "touchstart", "touchmove", "touchend", "input", "change", "contextmenu", "selectionchange",
    "compositionstart", "compositionend", "fullscreenchange", "transitionend", "animationend", NULL };
static const char *const REACT_OWN[] = { "useState", "useEffect", "useMemo", "useCallback", "useRef", "useReducer", "useContext",
    "useLayoutEffect", "useSyncExternalStore", "useImperativeHandle", "useId", "useTransition", "useDeferredValue",
    "useInsertionEffect", "useEffectEvent", "useOptimistic", "useActionState", NULL };

static int is_use(const char *s) { return !strncmp(s, "use", 3) && isupper((unsigned char)s[3]); }

/* token index of the member name after tk[i], or -1 if tk[i] is not accessed */
static int member(int i) {
    int j = i + 1;
    if (is(j, "as")) { while (j < ntk && j < i + 40 && !is(j, ")")) j++; j++; }
    else if (is(j, "!")) j++;
    if (is(j, "?") && (is(j + 1, ".") || is(j + 1, "["))) j++;
    if (is(j, ".")) return ident(j + 1) ? j + 1 : -1;
    if (is(j, "[")) return j;
    return -1;
}

static int declared(const char *name) {
    for (int i = 1; i < ntk; i++) {
        if (tk[i].t != 'i' || strcmp(tk[i].s, name)) continue;
        if (is(i - 1, "const") || is(i - 1, "let") || is(i - 1, "var")) return 1;
        if (is(i - 1, "(") && is(i + 1, ":")) return 1;
    }
    return 0;
}

/* is the import statement whose specifier is token i an `import type` */
static int type_import(int i) {
    for (int j = i - 1; j >= 0 && j > i - 400; j--)
        if (is(j, "import") || is(j, "export")) return is(j + 1, "type") && !is(j + 2, "from") && !is(j + 2, ",");
    return 0;
}

static void count(int *c) {
    int sh_doc = declared("document"), sh_win = declared("window"), sh_nav = declared("navigator");
    for (int i = 0; i < ntk; i++) {
        const char *s = tk[i].s;
        if (tk[i].t == 's') {
            int spec = is(i - 1, "from") || is(i - 1, "import") || (is(i - 1, "(") && (is(i - 2, "import") || is(i - 2, "require")));
            if (!spec || type_import(i)) continue;
            if (!strcmp(s, "react") || !strcmp(s, "react-dom") || starts(s, "react/") || starts(s, "react-dom/")) c[REACT_IMP]++;
            if (!strcmp(s, "electron") || starts(s, "electron/")) c[ELECTRON]++;
            if (starts(s, "@zcode/rpc") || starts(s, "@zcode/client")) c[RPC]++;
            continue;
        }
        if (tk[i].t != 'i') continue;
        if (element_name(s) || !strcmp(s, "HTMLElement")) c[ELEMENT]++;
        int global_prefix = is(i - 1, ".") && (is(i - 2, "globalThis") || is(i - 2, "window") || is(i - 2, "self"));
        int prop = is(i - 1, ".") && !global_prefix;
        if (!strcmp(s, "addEventListener")) {
            if (!is(i + 1, "(") && !(is(i + 1, "?") && is(i + 2, "."))) continue;
            int r = i - 2;
            if (is(r, "?")) r--;
            int bare = !is(i - 1, ".");
            if (!bare && (is(r, "window") || is(r, "document"))) continue;
            int a = is(i + 1, "(") ? i + 2 : i + 4;
            if (str(a) ? in_list(tk[a].s, DOM_EVENTS) : (bare && !is(i - 1, "function") && !is(a, ")"))) c[LISTEN]++;
            continue;
        }
        if (prop) continue;
        int m = member(i);
        if (!strcmp(s, "document")) { if (m >= 0) c[sh_doc ? SHADOW : DOC]++; }
        else if (!strcmp(s, "navigator")) { if (m >= 0) c[sh_nav ? SHADOW : NAV]++; }
        else if (!strcmp(s, "window")) {
            if (m < 0) continue;
            if (sh_win) c[SHADOW]++;
            else if (ident(m) && in_list(tk[m].s, BRIDGE_NAMES)) c[BRIDGE]++;
            else if (ident(m) && in_list(tk[m].s, TIMER_NAMES)) c[TIMERS]++;
            /* window.localStorage and the like are counted under their own names */
            else if (ident(m) && (!strcmp(tk[m].s, "localStorage") || !strcmp(tk[m].s, "sessionStorage") || !strcmp(tk[m].s, "indexedDB") || !strcmp(tk[m].s, "requestAnimationFrame") || !strcmp(tk[m].s, "cancelAnimationFrame") || !strcmp(tk[m].s, "document") || !strcmp(tk[m].s, "navigator") || !strcmp(tk[m].s, "fetch"))) continue;
            else c[WIN]++;
        }
        else if (!strcmp(s, "localStorage")) { if (!is(i + 1, ":")) c[LOCAL]++; }
        else if (!strcmp(s, "sessionStorage")) { if (!is(i + 1, ":")) c[SESSION]++; }
        else if (!strcmp(s, "indexedDB")) c[IDB]++;
        else if (!strcmp(s, "ResizeObserver") || !strcmp(s, "IntersectionObserver") || !strcmp(s, "MutationObserver")) { if (is(i - 1, "new")) c[OBS]++; }
        else if (!strcmp(s, "requestAnimationFrame") || !strcmp(s, "cancelAnimationFrame")) { if (is(i + 1, "(") && !is(i - 1, "function")) c[RAF]++; }
        else if (!strcmp(s, "ipcRenderer")) { if (m >= 0) c[IPC]++; }
        else if (!strcmp(s, "zcodeBridge")) { if (m >= 0) c[BRIDGE]++; }
        else if (!strcmp(s, "fetch")) { if (is(i + 1, "(") && !is(i - 1, "function") && !is(i - 1, "async")) c[FETCH]++; }
        else if (!strcmp(s, "WebSocket")) { if (is(i - 1, "new") || is(i + 1, ".")) c[WS]++; }
        else if (!strcmp(s, "EventSource")) { if (is(i - 1, "new") || is(i + 1, ".")) c[ES]++; }
        else if (is_use(s)) {
            int call = is(i + 1, "(") || is(i + 1, "<");
            if (is(i - 1, "function") || ((is(i - 1, "const") || is(i - 1, "let")) && is(i + 1, "="))) c[HOOK_DEFS]++;
            else if (call) c[in_list(s, REACT_OWN) ? REACT_HOOKS : OTHER_HOOKS]++;
        }
    }
}

typedef struct { char pkg[40], path[PATHN], area[40]; long lines; } Row_;
static Row_ *lr; static int nlr, clr;
static int by_path(const void *a, const void *b) { return strcmp(((const Row_ *)a)->path, ((const Row_ *)b)->path); }

int main(int argc, char **argv) {
    if (argc != 4) { fprintf(stderr, "usage: ROOT GUI_TSV OUT_DIR\n"); return 2; }
    root = argv[1];
    FILE *g = fopen(argv[2], "r");
    if (!g) { perror(argv[2]); return 2; }
    static char line[65536];
    int first = 1;
    while (fgets(line, sizeof line, g)) {
        if (first) { first = 0; continue; }
        line[strcspn(line, "\n")] = 0;
        char *f[23] = { 0 }, *s = line;
        for (int i = 0; i < 23 && s; i++) { f[i] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        if (!f[18] || strcmp(f[17], "LOGIC")) continue;
        GROW(lr, nlr, clr);
        Row_ *r = &lr[nlr++];
        snprintf(r->pkg, sizeof r->pkg, "%s", f[0]);
        snprintf(r->path, sizeof r->path, "%s", f[1]);
        snprintf(r->area, sizeof r->area, "%s", f[18]);
        r->lines = atol(f[2]);
    }
    fclose(g);
    qsort(lr, (size_t)nlr, sizeof *lr, by_path);
    FILE *o = out_open(argv[3], "logic-files.tsv");
    fprintf(o, "package\tpath\tlines\tarea");
    for (int k = 0; k < NC; k++) fprintf(o, "\t%s", CN[k]);
    fprintf(o, "\tpage\ttalk\tkind\twhy\n");
    for (int n = 0; n < nlr; n++) {
        Row_ *r = &lr[n];
        int c[NC] = { 0 };
        char *src = slurp(r->path, NULL);
        lex(src);
        free(src);
        count(c);
        long page = c[DOC] + c[WIN] + c[NAV] + c[LOCAL] + c[SESSION] + c[IDB] + c[OBS] + c[RAF] + c[LISTEN];
        long talk = c[FETCH] + c[WS] + c[ES] + c[IPC] + c[BRIDGE] + c[RPC];
        const char *kind, *why = "-";
        if (page >= 10 || (page >= 2 && 100 * page >= 3 * r->lines)) kind = "BROWSER-BOUND";
        else if (talk >= 5 || (talk >= 1 && 100 * talk >= 2 * r->lines)) kind = "TRANSPORT";
        else if (c[REACT_HOOKS] || (c[HOOK_DEFS] && c[OTHER_HOOKS])) kind = "STATE-HOOK";
        else if (!page && !talk && !c[REACT_IMP] && !c[ELECTRON]) kind = "PURE";
        else {
            kind = "UNCLEAR";
            why = page ? "page-below" : talk ? "talk-below" : c[ELECTRON] ? "electron" : "react-no-hook";
        }
        fprintf(o, "%s\t%s\t%ld\t%s", r->pkg, r->path, r->lines, r->area);
        for (int k = 0; k < NC; k++) fprintf(o, "\t%d", c[k]);
        fprintf(o, "\t%ld\t%ld\t%s\t%s\n", page, talk, kind, why);
    }
    fclose(o);
    printf("LOGIC files %d\n", nlr);
    return 0;
}
