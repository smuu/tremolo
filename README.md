# Tremolo

Pay-per-use news wire service for AI agents, built on MPP (Machine Payments Protocol). Agents connect with a wallet and pay per headline, search, or article — no signup, no subscription, no API keys.

**Live endpoint:** `https://tremolo.fly.dev` (No frontend)

---

## Why I built this

I wanted to get my hands dirty with Tempo's stack rather than just read the docs. So I built something real.

I've always been bad at following the news, but I'm trying to change that. The problem is I don't enjoy traditional media formats — TV feels slow, long articles feel like a time commitment I can't always afford. So I started using Claude and ChatGPT to get news summaries, and it actually worked pretty well.

Then I hit a wall. Most major outlets block agent scraping — which is fair, it's their content. For the ones that don't, I started worrying about source quality, editorial bias, censorship, propaganda. I wanted a clean signal I could trust.

I also didn't want a subscription. I wanted to pay for what I use, when I use it.

Then the MPP 402 spec dropped. The idea clicked immediately: a news wire where agents pay per headline, per search, per article — no accounts, no API keys, just a wallet. I built a prototype. That prototype became Tremolo.

---

## What Tremolo is

Tremolo aggregates headlines from curated sources and serves them over a pay-per-use API gated by Tempo's Machine Payments Protocol. Agents connect with a Tempo wallet and pay per interaction — there's no authentication, no rate limits, no billing setup.

The service runs on the Tempo Moderato testnet (chain ID 42431, pathUSD) and is deployed at `https://tremolo.fly.dev`.

---

## Use cases

**Ad-hoc topic search** — An agent queries for recent headlines on a topic, then fetches the linked articles to do deeper research. Useful for building context before drafting a report, answering a question, or briefing a user.

```
agent → search?q=iran+nuclear → headlines → fetch articles → summarize
```

**Session streaming with conditions** — An agent opens a live headline stream and applies its own logic on top. Examples:

- "Notify me when there's a major development in the Iran situation"
- "Alert me when a new game release gets announced"
- "Send me a digest of climate headlines every hour"

The agent pays per headline received; the server handles the metering. The agent handles the logic.

---

## Current state and production path

Tremolo currently uses **free BBC RSS feeds** as its data source. These provide headlines only — no full article text. The architecture supports full articles, but the content isn't available through public RSS.

To turn this into a production service, you'd need a commercial content agreement with a wire service like Reuters or AP. That's out of scope for this prototype, but the ingestion pipeline is designed for it: swap in a paid feed, set `body_type: "full"`, done.

---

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

```bash
tempo request --network testnet "https://tremolo.fly.dev/v1/headlines/stream?topics=climate"
```

### Discover available filters

```bash
curl https://tremolo.fly.dev/v1/meta
```

### Check pricing

```bash
curl https://tremolo.fly.dev/.well-known/payment
```

### Headless mode (scripts, CI, agents)

```bash
export TEMPO_PRIVATE_KEY=0x<hex_private_key>
tempo request --network testnet "https://tremolo.fly.dev/v1/headlines/search?q=climate"
```

The key's derived address must hold pathUSD. Fund it via the [Tempo faucet](https://docs.tempo.xyz/quickstart/faucet#faucet) for testnet.

---

## API reference

| Endpoint | Price | Description |
|---|---|---|
| `GET /v1/headlines/search` | $0.001/query | Full-text headline search |
| `GET /v1/headlines/stream` | $0.0001/headline | Live SSE headline stream |
| `GET /v1/articles/{id}` | $0.005/article | Full article content |
| `GET /v1/meta` | free | Available sources, topics, regions |
| `GET /.well-known/payment` | free | MPP service discovery |

Full parameter reference, environment variables, fee sponsorship setup, and known limitations are in [API.md](API.md).

For local development, see [DEVELOPMENT.md](DEVELOPMENT.md).

---

## Project structure

Cargo workspace with four crates:

```
crates/
├── tremolo-core/         # Shared types, DB schema, config, queries
├── tremolo-aggregator/   # RSS ingestion pipeline
├── tremolo-server/       # MPP-gated API server
└── tremolo/              # Unified binary (runs both components)
```

---

## License

MIT OR Apache-2.0
