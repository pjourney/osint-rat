# Gotham Showcase case

A **full-spectrum** documentation-range fixture for the embedded Gotham SPA. It uses only RFC 2606 domains (`*.example`), RFC 5737 / RFC 3849 addresses, and synthetic people/orgs — zero real-world PII and no live collection.

Opening the UI against this case immediately lights every workbench:

| Workbench | What’s seeded |
| --- | --- |
| Overview / Ontology | Multi-kind entities (`Organization`, `Domain`, `Ip`, `Person`, `Location`, `Asn`, `Certificate`) with mixed provenance (`COL` / `EXT` / `ANL` / `AI`) and TLP markings |
| Graph + Link Prediction | Multi-hop shared neighbors so `graph/predict` returns analytical leads |
| Geospatial Map | WGS-84 `lat`/`lon` points and great-circle arcs |
| Timeline / Triad | Chronological events & findings across multiple days |
| ACH Matrix | ≥2 competing hypotheses with linked evidence |
| Snapshots Studio | ≥2 DNS collector snapshots with distinct content hashes |
| Governance | ≥1 passive watchlist rule |
| Proposals | ≥1 pending HITL agent proposal |
| Audit | Hash-chained governance log that verifies clean |

## Import, then open the UI

From the repository root (after `os-int` is on your `PATH`, or via `cargo run --`):

```bash
mkdir -p /tmp/os-int-gotham
alias os-int-gotham='os-int --data-dir /tmp/os-int-gotham --config /tmp/os-int-gotham/config.toml'

os-int-gotham import examples/gotham-showcase
os-int-gotham doctor
os-int-gotham graph predict "Gotham Showcase"
os-int-gotham ui --case "Gotham Showcase"
```

Equivalent one-liner with Cargo:

```bash
cargo run -- --data-dir /tmp/os-int-gotham --config /tmp/os-int-gotham/config.toml import examples/gotham-showcase
cargo run -- --data-dir /tmp/os-int-gotham --config /tmp/os-int-gotham/config.toml ui --case "Gotham Showcase" --no-open
```

Inside the SPA: press `?` for keyboard chords (`g o` Overview, `g t` Triad, `g g` Graph, …).

## Rebuild the checked-in JSON

Maintainers rewrite the archive from the typed builder:

```bash
cargo test --lib gotham_showcase::tests::write_checked_in_gotham_showcase_archive -- --ignored --nocapture
```

The Example Corp demo under [`examples/demo-case/`](../demo-case/) stays untouched — this showcase is additive.
