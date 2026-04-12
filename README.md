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
| `TREMOLO_ADDR` | No | `0.0.0.0:3000` | Address the API server binds to |
| `TREMOLO_RPC_URL` | No | `https://rpc.moderato.tempo.xyz` | Tempo RPC endpoint |
| `TREMOLO_CHAIN_ID` | No | `42431` | Tempo chain ID |
| `TREMOLO_ESCROW_ADDRESS` | No | `0xe1c4...a336` | Tempo escrow contract address |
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

## API Endpoints

### Paid (MPP-gated)

| Endpoint | Method | Description |
|---|---|---|
| `/v1/headlines/stream` | GET | SSE headline stream, metered per headline |
| `/v1/headlines/search` | GET | Full-text search across ingested headlines |
| `/v1/articles/{id}` | GET | Retrieve full article content by ID |

### Operational

| Endpoint | Description |
|---|---|
| `/livez` | Liveness probe — always 200 if the process is running |
| `/readyz` | Readiness probe — 200 when DB is reachable |
| `/healthz` | Detailed health: DB status, feed freshness, MPP status, metrics |
| `/metrics` | Application counters (articles ingested/served, searches, payments) |
| `/.well-known/payment` | MPP service discovery: pricing, network info, endpoint descriptions |

## Database

Migrations run automatically on startup of the unified binary (`tremolo`). The schema includes:

- **sources** — curated RSS feed sources (BBC, Deutsche Welle seeded by default)
- **articles** — ingested articles with full-text search (tsvector), topic tagging, and real-time notification via `pg_notify`

## License

MIT OR Apache-2.0
