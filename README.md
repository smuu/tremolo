# Tremolo

Pay-per-use news wire service for AI agents, built on MPP (Machine Payments Protocol). Agents connect with a wallet and pay per headline, search, or article — no signup, no subscription, no API keys.

**Live endpoint:** `https://tremolo.fly.dev`

## Quickstart (testnet)

Get headlines in under 2 minutes — no signup, no API keys.

```bash
# 1. Install the Tempo CLI
curl -fsSL https://tempo.xyz/install | bash

# 2. Create a wallet and get testnet funds
tempo wallet login --network testnet
tempo wallet fund --network testnet

# 3. Search headlines ($0.001)
tempo request --network testnet "https://tremolo.fly.dev/v1/headlines/search?q=climate"

# 4. Stream live headlines ($0.0001/headline)
tempo request --network testnet "https://tremolo.fly.dev/v1/headlines/stream"

# 5. Fetch a full article ($0.005)
tempo request --network testnet "https://tremolo.fly.dev/v1/articles/<id>"
```

The testnet deployment runs a demo headline generator (satirical headlines every 60 seconds). Use it to test the full payment flow — search, stream, and article retrieval all work end-to-end.

### Stream with topic filters

Filter the stream to specific topics:

```bash
tempo request --network testnet "https://tremolo.fly.dev/v1/headlines/stream?topics=climate"
```

The stream emits one headline per minute in demo mode. The server sends SSE keep-alive comments every 15 seconds to prevent idle timeouts.

### Discover available filters

Call the free metadata endpoint to see valid topics, sources, and regions:

```bash
curl https://tremolo.fly.dev/v1/meta
```

### Check pricing

Endpoint pricing is published in the free MPP service discovery endpoint:

```bash
curl https://tremolo.fly.dev/.well-known/payment
```

### Headless mode (scripts, CI, agents)

Bypass passkey login with a raw private key:

```bash
export TEMPO_PRIVATE_KEY=0x<hex_private_key>
tempo request --network testnet "https://tremolo.fly.dev/v1/headlines/search?q=climate"
```

The key's derived address must hold pathUSD. Fund it via the [Tempo faucet](https://docs.tempo.xyz/quickstart/faucet#faucet) for testnet.

## API Endpoints

### Paid (MPP-gated)

| Endpoint | Method | Price | Description |
|---|---|---|---|
| `/v1/headlines/stream` | GET | $0.0001/headline | SSE headline stream, metered per headline |
| `/v1/headlines/search` | GET | $0.001/search | Full-text search across ingested headlines |
| `/v1/articles/{id}` | GET | $0.005/article | Retrieve full article content by ID |

#### `GET /v1/headlines/search`

| Parameter | Required | Default | Description |
|---|---|---|---|
| `q` | Yes | — | Search query (max 500 characters) |
| `topics` | No | — | Comma-separated topic filter (e.g. `politics,tech`) |
| `region` | No | — | Region filter |
| `sources` | No | — | Comma-separated source ID filter |
| `from` | No | — | Start date filter (ISO 8601, e.g. `2026-03-01T00:00:00Z`) |
| `to` | No | — | End date filter (ISO 8601) |
| `limit` | No | `20` | Results per page (1–100) |
| `offset` | No | `0` | Pagination offset (0–10000) |

#### `GET /v1/headlines/stream`

SSE stream that emits headlines as they are ingested. Supports optional filters:

| Parameter | Required | Default | Description |
|---|---|---|---|
| `topics` | No | — | Comma-separated topic filter |
| `region` | No | — | Region filter |
| `sources` | No | — | Comma-separated source ID filter |

#### `GET /v1/articles/{id}`

Returns full article content. The `id` is the article ID returned by search or stream results.

### Free (no payment required)

| Endpoint | Description |
|---|---|
| `/v1/meta` | Valid filter values: available sources, topics, and regions |

Agents should call `/v1/meta` to discover valid values for `topics`, `sources`, and `region` parameters before making paid requests.

### Service Discovery

| Endpoint | Description |
|---|---|
| `/.well-known/payment` | MPP service discovery: pricing, network info, endpoint descriptions |

### Operational (internal port only)

These endpoints are served on a separate internal port (`TREMOLO_INTERNAL_ADDR`, default `0.0.0.0:9090`) and are not publicly routed through Fly.io. Access them via `fly proxy 9090` or the Fly private network.

| Endpoint | Description |
|---|---|
| `/livez` | Liveness probe — always 200 if the process is running |
| `/readyz` | Readiness probe — 200 when DB is reachable |
| `/healthz` | Detailed health: DB status, feed freshness, MPP status, metrics |
| `/metrics` | Application counters (articles ingested/served, searches, payments) |

## Environment Variables

All configuration is via environment variables. No CLI flags or config files.

| Variable | Required | Default | Description |
|---|---|---|---|
| `TREMOLO_DATABASE_URL` | Yes | — | PostgreSQL connection string |
| `TREMOLO_MODE` | No | `all` | Run mode: `all`, `aggregator`, or `server` |
| `TREMOLO_PAID` | No | `false` | Set to `true` to enable paid mode (MPP payments required). |
| `TREMOLO_RECIPIENT` | When paid | — | Payment recipient address on Tempo. **Required when `TREMOLO_PAID=true`.** |
| `TREMOLO_SECRET_KEY` | When paid | — | Hex-encoded secret key (generate with `openssl rand -hex 32`). Signs payment challenges. **Required when `TREMOLO_PAID=true`.** Also used as fee payer signer when `TREMOLO_FEE_PAYER=true`. |
| `TREMOLO_FEE_PAYER` | No | `false` | Set to `true` to enable fee sponsorship — the server pays gas fees on behalf of clients. Requires `TREMOLO_PAID=true`. The address derived from `TREMOLO_SECRET_KEY` must hold pathUSD for gas. |
| `TREMOLO_ADDR` | No | `0.0.0.0:3000` | Address the public API server binds to |
| `TREMOLO_INTERNAL_ADDR` | No | `0.0.0.0:9090` | Address for internal endpoints (health, metrics) |
| `TREMOLO_RPC_URL` | No | `https://rpc.moderato.tempo.xyz` | Tempo RPC endpoint |
| `TREMOLO_CHAIN_ID` | No | `42431` | Tempo chain ID |
| `TREMOLO_ESCROW_ADDRESS` | No | `0xe1c4...a336` | Tempo escrow contract address |
| `TREMOLO_PRICE_SEARCH` | No | `0.001` | Search query price in pathUSD |
| `TREMOLO_PRICE_ARTICLE` | No | `0.005` | Article fetch price in pathUSD |
| `TREMOLO_PRICE_HEADLINE` | No | `100` | Headline stream price per tick in base units (6 decimals: 100 = $0.0001). Must be an integer. |
| `RUST_LOG` | No | — | Log filter (e.g. `tremolo=debug,sqlx=warn`) |

> **Pricing format:** Search and article prices are pathUSD decimal strings (passed to MPP's `charge()` which converts internally). The headline stream price is in base units because MPP's session metering layer (`tick_cost`) expects an integer. With 6 decimal places: 1000000 = $1.00, 1000 = $0.001, 100 = $0.0001.

### Payment Modes

| Mode | Config | Behavior |
|---|---|---|
| **Free** | default | All endpoints return data without payment |
| **Paid** | `TREMOLO_PAID=true` + `TREMOLO_RECIPIENT` | Endpoints return 402 with MPP challenge; clients pay per request |
| **Paid + fee sponsorship** | above + `TREMOLO_FEE_PAYER=true` + `TREMOLO_SECRET_KEY` | Same as paid, but the server covers gas fees for clients |

## Fee Sponsorship

When fee sponsorship is enabled, the server pays Tempo gas fees so clients only pay the content price. The `TREMOLO_SECRET_KEY` derives a signer address that must hold pathUSD tokens for gas.

### Setup

1. Generate a private key:

   ```bash
   openssl rand -hex 32
   ```

2. Derive the signer address (requires [Foundry](https://book.getfoundry.sh/)):

   ```bash
   cast wallet address --private-key <your_key>
   ```

3. Fund the signer address with pathUSD. On the Moderato testnet, use the [Tempo faucet](https://docs.tempo.xyz/quickstart/faucet#faucet) or fund programmatically with `viem/tempo`:

   ```js
   import { createClient, http, defineChain } from 'viem';
   import { privateKeyToAccount } from 'viem/accounts';
   import { Actions } from 'viem/tempo';

   const moderato = defineChain({
     id: 42431, name: 'Tempo Moderato',
     nativeCurrency: { name: 'Tempo', symbol: 'TEMPO', decimals: 18 },
     rpcUrls: { default: { http: ['https://rpc.moderato.tempo.xyz'] } },
   });

   const account = privateKeyToAccount('0x<your_key>');
   const client = createClient({ chain: moderato, transport: http() });
   await Actions.faucet.fund(client, { account });
   ```

4. Set the environment variables:

   ```bash
   TREMOLO_SECRET_KEY=<your_key>
   TREMOLO_FEE_PAYER=true
   ```

The server logs the fee payer address on startup so you can verify it is funded.

> **Note:** Fee sponsorship currently only works with charge-based endpoints (search, articles). The SSE headline stream uses session-based payments, and the mpp crate's `SessionMethod` does not yet support fee-payer co-signing. When `TREMOLO_FEE_PAYER=true`, stream requests will fail with a session verification error. This is an upstream limitation in the mpp crate — the charge flow has co-signing support but the session flow does not. Streaming works correctly in paid mode without fee sponsorship.

## Project Structure

Cargo workspace with four crates:

```
crates/
├── tremolo-core/         # Shared types, DB schema, config, queries
├── tremolo-aggregator/   # RSS ingestion pipeline
├── tremolo-server/       # MPP-gated API server
└── tremolo/              # Unified binary (runs both components)
```

## Known Limitations

- **Fee sponsorship + SSE streaming:** The mpp crate's `SessionMethod` does not implement fee-payer co-signing for channel-open transactions. Streaming works in paid mode without fee sponsorship, and charge endpoints (search, articles) work with fee sponsorship. Requires an upstream fix in the mpp crate.
- **mpp-rs session gas limit:** The mpp Rust client hardcodes a 2M gas limit for session channel-open transactions (`channel_ops.rs:265`). On Tempo T1 chains, the actual cost is ~2.1M (SSTORE costs 250K gas). The `tempo wallet` CLI works because it uses `eth_estimateGas`. This causes the devnet session E2E integration test to skip.
- **Session channel persistence:** The mpp crate only provides an in-memory channel store. Open payment channels are lost on server restart — clients must re-open them.
- **Session channel cleanup on shutdown:** The mpp crate's `ChannelStore` trait does not expose a method to enumerate open channels, so the server cannot cooperatively close them on SIGTERM.

## License

MIT OR Apache-2.0
