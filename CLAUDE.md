# tablero

Privacy-first web analytics for Spanish SMBs. Rust, axum, DuckDB, askama (Spanish-only).

## Commands

| Command | Description |
|---------|-------------|
| `cargo build` | Build all workspace crates |
| `cargo test` | Run all tests |
| `cargo clippy --all-targets -- -D warnings` | Lint with pedantic warnings |
| `cargo fmt --check` | Check formatting |
| `cargo run -p tablero-server -- -c tablero.toml` | Start server |

## Architecture

```
tablero/
├── tablero-core/     # Library: config, events, ingestion, session, analytics, auth, storage
├── tablero-server/   # Binary: axum routes, askama templates (Spanish), middleware
├── tablero-widget/   # WASM: embeddable public analytics widget (v1.1)
├── snippet/          # Tracking JS (<1KB, no cookies)
└── benches/          # Criterion benchmarks
```

## Key Patterns

- **Privacy**: SHA-256(IP+UA+daily_salt) → visitor_hash. Raw IP/UA never stored.
- **Storage**: DuckDB (analytics events), SQLite (auth, config, state)
- **Ingestion**: async mpsc buffer → batch DuckDB inserts (500 events or 5s)
- **Sessions**: In-memory HashMap with 30-min TTL, no cookies
- **Multi-tenant**: site_id in every query, middleware enforces ownership
- **Auth**: Argon2id passwords, session cookies (HttpOnly, Secure, SameSite=Lax)
- **Dashboard**: askama templates, Spanish-only v1.0, htmx for partial updates
- **Rate limiting**: governor crate, 50 req/s per-site, 10K global
- **Error handling**: thiserror in lib, anyhow in binary, Spanish error messages
- **Logging**: tracing to stderr
- **Edition 2024**, clippy::pedantic, conventional commits

## Cross-references

- Product definition: /home/krtffl/Documents/product-portfolio/products/P6-tablero.md
- Tech specification: /home/krtffl/Documents/product-portfolio/products/P6-tablero-tech.md
- Portfolio plan: /home/krtffl/Documents/product-portfolio/04-execution-plan.md
