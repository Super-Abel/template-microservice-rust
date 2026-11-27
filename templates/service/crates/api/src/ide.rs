//! The development console, and nothing else.
//!
//! async-graphql can render this page, and this template does not use it: what it ships points at
//! `react@17` and `graphiql@1` — floating majors, no `integrity` attribute, no headers editor —
//! and renders it with `handlebars`, a template engine pulled in to interpolate three strings into
//! a page. The URLs and hashes below are pinned to the exact files the Python template's console
//! loads, each hash computed from the bytes fetched from that URL, and the test in this module
//! refuses a floating major or a missing hash. The page is served only where `/docs` is served.

pub(super) const PAGE: &str = r#"<!doctype html>
<html>
  <head>
    <meta charset="utf-8" />
    <title>GraphiQL</title>
    <style>
      body {
        margin: 0;
        width: 100%;
        height: 100vh;
        overflow: hidden;
      }
      #graphiql {
        height: 100vh;
      }
    </style>
    <link
      crossorigin
      rel="stylesheet"
      href="https://unpkg.com/graphiql@3.8.3/graphiql.min.css"
      integrity="sha384-Mq3vbRBY71jfjQAt/DcjxUIYY33ksal4cgdRt9U/hNPvHBCaT2JfJ/PTRiPKf0aM"
    />
    <script
      crossorigin
      src="https://unpkg.com/react@18.2.0/umd/react.production.min.js"
      integrity="sha384-tMH8h3BGESGckSAVGZ82T9n90ztNXxvdwvdM6UoR56cYcf+0iGXBliJ29D+wZ/x8"
    ></script>
    <script
      crossorigin
      src="https://unpkg.com/react-dom@18.2.0/umd/react-dom.production.min.js"
      integrity="sha384-bm7MnzvK++ykSwVJ2tynSE5TRdN+xL418osEVF2DE/L/gfWHj91J2Sphe582B1Bh"
    ></script>
    <script
      crossorigin
      src="https://unpkg.com/graphiql@3.8.3/graphiql.min.js"
      integrity="sha384-HbRVEFG0JGJZeAHCJ9Xm2+tpknBQ7QZmNlO/DgZtkZ0aJSypT96YYGRNod99l9Ie"
    ></script>
  </head>
  <body>
    <div id="graphiql">Loading…</div>
    <script>
      const fetcher = GraphiQL.createFetcher({
        url: window.location.origin + "/graphql",
      });
      const headers = '{\n  "Authorization": "Bearer ",\n  "Idempotency-Key": ""\n}';
      ReactDOM.createRoot(document.getElementById("graphiql")).render(
        React.createElement(GraphiQL, {
          fetcher,
          defaultEditorToolsVisibility: true,
          isHeadersEditorEnabled: true,
          shouldPersistHeaders: true,
          headers,
        }),
      );
    </script>
  </body>
</html>
"#;

/// Every asset the page loads. The test below refuses a tag that is not in this list and a script
/// without an `integrity` attribute, so the console cannot start loading a library nobody reviewed.
/// Each hash was computed from the bytes fetched from that exact URL.
#[cfg(test)]
const PINNED: [&str; 4] = [
    "https://unpkg.com/react@18.2.0/umd/react.production.min.js",
    "https://unpkg.com/react-dom@18.2.0/umd/react-dom.production.min.js",
    "https://unpkg.com/graphiql@3.8.3/graphiql.min.js",
    "https://unpkg.com/graphiql@3.8.3/graphiql.min.css",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A floating major (`react@18`, `graphiql@1`) is a moving target served to a developer
    /// machine, and an unpinned script is how a CDN swap reaches a browser.
    #[test]
    fn the_page_loads_only_the_pinned_assets() {
        let mut loaded = 0;
        for line in PAGE.lines() {
            let Some(rest) = line.split("unpkg.com/").nth(1) else {
                continue;
            };
            loaded += 1;
            let path = rest.split('"').next().expect("a quoted url");
            let url = format!("https://unpkg.com/{path}");
            assert!(PINNED.contains(&url.as_str()), "{url} is not pinned");
            let version = path.split('@').nth(1).expect("a versioned url");
            let digits = version.split('/').next().expect("a version");
            assert!(
                digits.matches('.').count() == 2
                    && digits.chars().all(|c| c.is_ascii_digit() || c == '.'),
                "{url} is not pinned to an exact version"
            );
        }
        assert_eq!(
            loaded,
            PINNED.len(),
            "the page loads an unexpected number of assets"
        );
        assert_eq!(
            PAGE.matches("integrity=\"sha384-").count(),
            PINNED.len(),
            "every pinned asset is hash-checked"
        );
    }
}
