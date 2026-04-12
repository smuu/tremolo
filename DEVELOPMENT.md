# Local Development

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

By default the server runs in **free mode** — all endpoints are accessible without payment.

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

## Testing Locally with Tempo Wallet

Install the [Tempo wallet CLI](https://github.com/tempoxyz/wallet):

```bash
curl -fsSL https://tempo.xyz/install | bash
```

Log in and fund your wallet:

```bash
tempo wallet login --network testnet
tempo wallet fund --network testnet
```

### Free mode (default)

Endpoints return data without payment. Use `curl` directly:

```bash
curl http://localhost:3000/v1/headlines/search?q=climate
curl http://localhost:3000/v1/articles/<article_id>
curl http://localhost:3000/v1/headlines/stream
```

### Paid mode

Enable paid mode by setting environment variables:

```bash
TREMOLO_PAID=true
TREMOLO_RECIPIENT=<your_tempo_address>
TREMOLO_SECRET_KEY=$(openssl rand -hex 32)
```

Then use the Tempo wallet CLI to make requests:

```bash
tempo request --network testnet "http://localhost:3000/v1/headlines/search?q=climate"
tempo request --network testnet "http://localhost:3000/v1/articles/<article_id>"
tempo request --network testnet "http://localhost:3000/v1/headlines/stream"
```

Preview cost without paying:

```bash
tempo request --network testnet --dry-run "http://localhost:3000/v1/headlines/search?q=AI"
```

### Using a raw private key (no login required)

For scripts and CI:

```bash
export TEMPO_PRIVATE_KEY=0x<hex_private_key>
tempo request --network testnet "http://localhost:3000/v1/headlines/search?q=climate"
```

The key's derived address must hold pathUSD. Fund it via the [Tempo faucet](https://docs.tempo.xyz/quickstart/faucet#faucet) for testnet.

## Testing

### Unit and integration tests

```bash
cargo test --workspace
```

### Integration tests with Tempo devnet

These tests exercise the full paid payment flow (charge and session) against a local Tempo blockchain node. They require the `tempo` binary and a running PostgreSQL instance.

Install the Tempo node binary (same as the wallet CLI):

```bash
curl -fsSL https://tempo.xyz/install | bash
```

Start the devnet alongside Postgres using the `test` profile:

```bash
docker compose --profile test up -d
```

Run the tests:

```bash
# Against the docker-compose devnet
TEMPO_RPC_URL=http://localhost:8545 \
  cargo test -p tremolo-server --features integration --test integration_devnet

# Or auto-spawn a local node (requires tempo binary)
TEMPO_BIN=~/.tempo/bin/tempo \
  cargo test -p tremolo-server --features integration --test integration_devnet
```

The devnet starts with `--dev --dev.block-time 200ms`, pre-deploys pathUSD as a precompile, and pre-funds test accounts. Tests skip gracefully if neither `TEMPO_BIN` nor `TEMPO_RPC_URL` is set. The escrow contract is deployed automatically on the devnet during the first session test run.

## Linting and Formatting

```bash
# Lint
cargo clippy --workspace

# Format
cargo fmt

# Check formatting
cargo fmt --check
```

## Database

Migrations run automatically on startup. The schema includes:

- **sources** — curated RSS feed sources (BBC, Deutsche Welle seeded by default)
- **articles** — ingested articles with full-text search (tsvector), topic tagging, and real-time notification via `pg_notify`

To reset the database:

```bash
docker compose down -v
docker compose up -d
```

## Health Checks

```bash
curl http://localhost:3000/livez     # Liveness — always 200
curl http://localhost:3000/readyz    # Readiness — 200 when DB is reachable
curl http://localhost:3000/healthz   # Detailed health status
curl http://localhost:3000/metrics   # Application counters
```
