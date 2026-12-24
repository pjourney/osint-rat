# os-int web UI

Gotham-grade analytical SPA for `os-int` (Vite + React 19 + TypeScript + Tailwind).

## Develop

```bash
# Terminal A — API + embedded UI (or `os-int serve`)
cargo run -- ui --bind 127.0.0.1:8787 --no-open

# Terminal B — Vite with proxy to the API
npm ci
npm run dev
```

## Verify

```bash
npm run typecheck
npm test
npm run build
```

`npm run build` writes `dist/`, which `rust-embed` packages into the `os-int` binary. CI builds the frontend before `cargo test`.
