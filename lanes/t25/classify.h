/* The class rules of guicat.c (lane t25), applied in this order; first match wins.
 * p: lower-cased path, base: lower-cased file name, ev: ban evidence ("-" if none). */

/* vendor names, counted in text whose comments are removed; the theme ids
 * "zai-dark" and "zai-light" are not a naming of the vendor and are skipped */
static long vendor_hits(const char *s)
{
    long n = 0;
    for (const char *p = s; *p; p++) {
        int c = tolower((unsigned char)*p);
        if (c != 'z' && c != 'b' && c != 'f' && c != 'l' && c != 'w')
            continue;
        if (!strncasecmp(p, "zai", 3)) {
            if (strncasecmp(p, "zai-dark", 8) && strncasecmp(p, "zai-light", 9))
                n++;
        } else if (!strncasecmp(p, "z.ai", 4) || !strncasecmp(p, "zhipu", 5) || !strncasecmp(p, "bigmodel", 8) ||
                   !strncasecmp(p, "feishu", 6) || !strncasecmp(p, "weixin", 6) || !strncasecmp(p, "wechat", 6)) {
            n++;
        } else if (!strncasecmp(p, "lark", 4) && (*p == 'L' || p == s || !isalpha((unsigned char)p[-1]))) {
            n++;
        }
    }
    return n;
}

static int vendor_path(const char *p) { return any(p, "zai|z.ai|zhipu|bigmodel|feishu|/lark|larkbot|weixin|wechat"); }

static const char *account_word(const char *p, const char *base)
{
    static const char *w[] = {"rewards", "highspeed", "offpeak", "off-peak", "marketing", "cloud-content",
                              "cloudcontent", "/feedback/", "web-remote", "webremote", "conversationshare",
                              "codingplan", "coding-plan", "startplan", "start-plan", "quota", "manual-claim-plan",
                              "manualclaimplan", "billing", "subscription"};
    for (size_t i = 0; i < sizeof w / sizeof *w; i++)
        if (strstr(p, w[i]))
            return w[i];
    if (!strncmp(p, "packages/ui/", 12) && strstr(base, "feedback"))
        return "feedback";
    return NULL;
}

static int vendor_import(const struct m *m)
{
    for (const char *s = m->specs; s && *s; s = strchr(s, '\n') + 1) {
        char spec[512];
        size_t n = (size_t)(strchr(s, '\n') - s);
        if (n >= sizeof spec)
            n = sizeof spec - 1;
        for (size_t i = 0; i < n; i++)
            spec[i] = (char)tolower((unsigned char)s[i]);
        spec[n] = 0;
        if (vendor_path(spec))
            return 1;
    }
    return 0;
}

static const char *class_of(const char *p, const char *base, const struct m *m, const char *ev, const char **rule)
{
    int desk = !strncmp(p, "packages/desktop/", 17);
    int ui = !strncmp(p, "packages/ui/", 12);
    int css = ends(base, ".css") || ends(base, ".scss") || ends(base, ".html");
#define IS(r, c) do { *rule = r; return c; } while (0)
    if (any(p, "/test/|/tests/|__tests__|.test.|.spec.|/e2e/"))
        IS("R01-test", "TEST");
    if (any(p, "/i18n/locales/") || (m->lines > 40 && m->strtab * 2 > m->lines && m->fns == 0))
        IS("R02-strings", "STRINGS");
    /* run 4: a ban needs a PATH that names the vendor, or a PATH that names an
     * account feature together with 3 vendor mentions per 100 lines. Text and
     * imports alone never ban a file: main.h marks it "mark:branches" */
    if (vendor_path(p) || (account_word(p, base) && m->vhits && m->vhits * 100 >= 3 * m->lines))
        IS("R03-banned-vendor", "BANNED");
    if (any(base, ".config.|tsup.|build-") || any(p, "/scripts/|/vite/|/packaging/|zcode-server-cli/src/platform/"))
        IS("R04-platform-build", "PLATFORM");
    if (account_word(p, base))
        IS("R05-account-tied", "ACCOUNT-TIED");
    (void)ev;
    if (desk) {
        int feature = any(p, "/scheduler/|cron|automation|remote|sourceserver|mcpuserdirectory|database-startup|databasestartup|storagepreparation|networkpolicy|logretention|/main/logger|botsbridge");
        if (!feature)
            IS("R06-platform-desktop", "PLATFORM");
    }
    if (m->electron > 0)
        IS("R07-platform-electron", "PLATFORM");
    if (ui && any(base, "desktop|windowsc|windowcaption|autoupdate|updatestatus|deeplink"))
        IS("R08-platform-chrome", "PLATFORM");
    if (any(p, "/browser-use/|embeddedbrowser|embedded-browser|webview|/plugin-ui/|/gen-ui/|whiteboard|pdf-viewer|pdfcontent|mediacontent|webelement|/image-preview-editor/|lottie|pptx|/presentation/") ||
        any(p, "ai-elements/canvas|ai-elements/node|ai-elements/edge|ai-elements/audio|ai-elements/mic|ai-elements/speech|ai-elements/voice|ai-elements/persona"))
        IS("R09-html-path", "HTML-ONLY");
    if (m->html > 0)
        IS("R10-html-tag", "HTML-ONLY");
    if (css)
        IS("R11-style-file", "PRESENTATION");
    /* run 4: not a file that holds logic (3 state hooks AND 40 function bodies) */
    if ((any(p, "/components/icons/|/assets/|/components/ui/|/themes/|/fonts/") || any(base, "icon.tsx|icons.tsx|shimmer|animat|skeleton")) &&
        !(m->state >= 3 && m->fns >= 40))
        IS("R12-primitive-path", "PRESENTATION");
    if (m->jsx == 0 && m->fns == 0)
        IS("R13-declarations", "TYPES");
    if (m->jsx == 0)
        IS("R14-no-jsx", "LOGIC");
    if (m->jsx <= 2 && m->handlers == 0 && m->lines >= 80)
        IS("R15-almost-no-jsx", "LOGIC");
    if (m->handlers > 0 || m->state > 0 || m->svc > 0)
        IS("R16-behaviour", "SCREEN");
    if (m->tcalls > 0 || strcmp(m->zc, "-"))
        IS("R17-shows-data", "SCREEN");
    /* added by the repair: data rendered as element children, or a domain library */
    if (m->data > 0 || (m->specs && strstr(m->specs, "@/lib/")))
        IS("R17b-renders-data", "SCREEN");
    IS("R18-pure-markup", "PRESENTATION");
#undef IS
}
