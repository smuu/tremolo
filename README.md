# Tremolo

Pay-per-use news wire service for AI agents, built on MPP (Machine Payments Protocol). Agents connect with a wallet and pay per headline, search, or article — no signup, no subscription, no API keys.

## Prerequisites

- Rust stable (1.85+)
- Docker and Docker Compose
- PostgreSQL 16 (provided via Docker)

## Quick Start

```bash
# Start PostgreSQL
docker compose up -d

# Copy and edit environment variables
cp .env.example .env
# Edit .env — at minimum set TREMOLO_DATABASE_URL

# Build the workspace
cargo build --workspace

# Run (applies migrations automatically, seeds sources, then starts)
TREMOLO_DATABASE_URL=postgres://tremolo:tremolo@localhost:5432/tremolo cargo run -p tremolo
```

## Environment Variables

All configuration is via environment variables. No CLI flags or config files.

| Variable | Required | Default | Description |
|---|---|---|---|
| `TREMOLO_DATABASE_URL` | Yes | — | PostgreSQL connection string |
| `TREMOLO_MODE` | No | `all` | Run mode: `all`, `aggregator`, or `server` |
| `MPP_SECRET_KEY` | No* | — | MPP payment secret key (required for payment features) |
| `TREMOLO_RECIPIENT` | No* | — | Payment recipient address on Tempo |
| `RUST_LOG` | No | — | Log filter (e.g. `tremolo=debug,sqlx=warn`) |

*Required once payment integration is enabled (Phase 4).

## Project Structure

Cargo workspace with four crates:

```
crates/
├── tremolo-core/         # Shared types, DB schema, config, queries
├── tremolo-aggregator/   # RSS ingestion pipeline
├── tremolo-server/       # MPP-gated API server
└── tremolo/              # Unified binary (runs both components)
```

## Running Individual Components

```bash
# Run everything (default)
cargo run -p tremolo

# Run only the aggregator
TREMOLO_MODE=aggregator cargo run -p tremolo

# Run only the API server
TREMOLO_MODE=server cargo run -p tremolo

# Or as separate binaries
cargo run -p tremolo-aggregator
cargo run -p tremolo-server
```

## Development

```bash
# Lint
cargo clippy --workspace

# Format
cargo fmt

# Test
cargo test --workspace

# Check formatting
cargo fmt --check
```

## Database

Migrations run automatically on startup of the unified binary (`tremolo`). The schema includes:

- **sources** — curated RSS feed sources (BBC, Deutsche Welle seeded by default)
- **articles** — ingested articles with full-text search (tsvector), topic tagging, and real-time notification via `pg_notify`

## License

MIT OR Apache-2.0
