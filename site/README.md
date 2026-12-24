# Akkhor website

Live at <https://misbahkhan0009.github.io/akkhor/> once GitHub Pages is on.
A push to `main` that touches the site or the engine builds and deploys it (`.github/workflows/site.yml`).

    rustup target add wasm32-unknown-unknown
    site/build.sh
    python3 -m http.server -d site/dist

- `src/pages/` holds the text, `src/site.css` the look, `src/site.js` the behaviour.
- `build.mjs` holds the chart numbers (from `docs/case-study/data`) and checks the links. It writes `dist/`, one HTML file per page, and `artifact/`, the same site as one page.
- `wasm/` wraps the engine for the browser. The Home page demo uses the engine as it is in this repository.
- `src/assets/books/` are test books written for Akkhor.
