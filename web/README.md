# Bastion web UI

Gotham-grade analytical SPA for Bastion, formerly `os-int` (Vite + React 19 + TypeScript + Tailwind).

## Develop

```bash
# Terminal A — API + embedded UI (or `bastion serve`)
cargo run --bin bastion -- ui --bind 127.0.0.1:8787 --no-open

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

`npm run build` writes `dist/`, which `rust-embed` packages into the `bastion` binary (`os-int` remains a compatibility alias). CI builds the frontend before `cargo test`.
