//! Ensure `web/dist` exists so `rust-embed` can compile before the SPA is built.
//!
//! CI builds `web/dist` before `cargo test`. Local Rust-only checkouts get a minimal
//! placeholder `index.html` so `cargo build` / `cargo test` still succeed.

use std::fs;
use std::path::Path;

fn main() {
    let dist = Path::new("web/dist");
    let index = dist.join("index.html");
    println!("cargo:rerun-if-changed=web/dist");
    println!("cargo:rerun-if-changed=web/package.json");
    if index.exists() {
        return;
    }
    fs::create_dir_all(dist).expect("create web/dist for UI embed fallback");
    fs::write(
        &index,
        r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>Bastion — Ontology Workbench</title>
    <style>
      body { margin: 0; background: #0b0f14; color: #d7dee8; font: 14px/1.4 system-ui, sans-serif; }
      main { max-width: 42rem; margin: 12vh auto; padding: 1.5rem; border: 1px solid #242f3d; }
      code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
    </style>
  </head>
  <body>
    <main>
      <h1>Bastion UI not built</h1>
      <p>Run <code>cd web &amp;&amp; npm ci &amp;&amp; npm run build</code>, then rebuild the binary.</p>
      <p>The localhost API under <code>/v1/</code> remains available.</p>
    </main>
  </body>
</html>
"#,
    )
    .expect("write fallback web/dist/index.html");
}
