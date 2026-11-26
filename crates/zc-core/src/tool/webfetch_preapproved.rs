//! Port of `apps/zcode-cli/packages/core/src/tool/webfetch-preapproved.ts`: the documentation
//! hosts a WebFetch may reach without approval (whole hosts, or a path prefix of a host).

use zc_net::url::Url;
use zc_regex::JsRegex;

const PREAPPROVED_HOSTS: [&str; 82] = [
    "modelcontextprotocol.io",
    "agentskills.io",
    "docs.python.org",
    "en.cppreference.com",
    "docs.oracle.com",
    "learn.microsoft.com",
    "developer.mozilla.org",
    "go.dev",
    "pkg.go.dev",
    "www.php.net",
    "docs.swift.org",
    "kotlinlang.org",
    "ruby-doc.org",
    "doc.rust-lang.org",
    "www.typescriptlang.org",
    "react.dev",
    "angular.io",
    "vuejs.org",
    "nextjs.org",
    "expressjs.com",
    "nodejs.org",
    "bun.sh",
    "jquery.com",
    "getbootstrap.com",
    "tailwindcss.com",
    "d3js.org",
    "threejs.org",
    "redux.js.org",
    "webpack.js.org",
    "jestjs.io",
    "reactrouter.com",
    "docs.djangoproject.com",
    "flask.palletsprojects.com",
    "fastapi.tiangolo.com",
    "pandas.pydata.org",
    "numpy.org",
    "www.tensorflow.org",
    "pytorch.org",
    "scikit-learn.org",
    "matplotlib.org",
    "requests.readthedocs.io",
    "jupyter.org",
    "laravel.com",
    "symfony.com",
    "docs.spring.io",
    "hibernate.org",
    "tomcat.apache.org",
    "gradle.org",
    "maven.apache.org",
    "asp.net",
    "dotnet.microsoft.com",
    "blazor.net",
    "reactnative.dev",
    "docs.flutter.dev",
    "developer.apple.com",
    "developer.android.com",
    "keras.io",
    "spark.apache.org",
    "www.mongodb.com",
    "redis.io",
    "www.postgresql.org",
    "dev.mysql.com",
    "www.sqlite.org",
    "graphql.org",
    "prisma.io",
    "docs.getdbt.com",
    "docs.aws.amazon.com",
    "cloud.google.com",
    "kubernetes.io",
    "www.docker.com",
    "www.terraform.io",
    "www.ansible.com",
    "docs.stripe.com",
    "docs.netlify.com",
    "devcenter.heroku.com",
    "cypress.io",
    "selenium.dev",
    "docs.unity.com",
    "docs.unrealengine.com",
    "git-scm.com",
    "nginx.org",
    "httpd.apache.org",
];

const PREAPPROVED_PATH_PREFIXES: [(&str, &[&str]); 4] = [
    ("wordpress.org", &["/documentation"]),
    ("huggingface.co", &["/docs"]),
    ("www.kaggle.com", &["/docs"]),
    ("vercel.com", &["/docs"]),
];

/// True for a URL on a preapproved host, or under a preapproved path prefix of a host (an
/// encoded `/`, `\` or `.` in the path disqualifies a prefix match).
pub fn is_web_fetch_preapproved_url(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let hostname = url.hostname();
    if PREAPPROVED_HOSTS.contains(&hostname) {
        return true;
    }
    let Some((_, prefixes)) = PREAPPROVED_PATH_PREFIXES
        .iter()
        .find(|(host, _)| *host == hostname)
    else {
        return false;
    };
    let pathname = url.pathname();
    let encoded_separator =
        JsRegex::new("%(25)*(2f|5c|2e)", "iu").is_ok_and(|pattern| pattern.is_match(pathname));
    if encoded_separator {
        return false;
    }
    prefixes
        .iter()
        .any(|prefix| pathname == *prefix || pathname.starts_with(&format!("{prefix}/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t3/permission_probe.ts, `preapproved` lines.
    #[test]
    fn preapproved_urls_are_the_originals() {
        let cases = [
            ("https://doc.rust-lang.org/std/", true),
            ("https://docs.python.org/3/", true),
            ("https://huggingface.co/docs/x", true),
            ("https://huggingface.co/docsx", false),
            ("https://huggingface.co/docs", true),
            ("https://huggingface.co/docs/%2e%2e/x", false),
            ("https://huggingface.co/models", false),
            ("https://example.com/", false),
            ("http://doc.rust-lang.org/", true),
            ("notaurl", false),
            ("https://DOC.RUST-LANG.ORG/x", true),
            ("https://vercel.com/docs%2Fsecret", false),
        ];
        for (url, expected) in cases {
            assert_eq!(is_web_fetch_preapproved_url(url), expected, "{url}");
        }
    }
}
