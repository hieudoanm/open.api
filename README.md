# open.api

[![CI](https://github.com/hieudoanm/open.api/actions/workflows/ci-cli.yaml/badge.svg?branch=master)](https://github.com/hieudoanm/open.api/actions/workflows/ci-cli.yaml?branch=master)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

OpenAPI to API client collections and docs — a Rust CLI that converts OpenAPI
3.x specs (JSON or YAML) into ready-to-import collections for Postman, Bruno,
Insomnia, Hoppscotch, REST Client, Thunder Client, Yaak, Hurl, Kreya and curl,
or into standalone browsable API documentation pages (Swagger UI, ReDoc, Scalar,
Stoplight Elements, RapiDoc).

![open.api — OpenAPI to API client collections](assets/branding/png/og.png)

**Live demo:** <https://hieudoanm.github.io/open.api/app/>

![open.api demo](assets/demo/png/terminal.png)

Topics: `openapi`, `rust`, `cli`, `postman`, `api-clients`, `wasm`, `mcp`

## Features

- **Ten client formats** — Postman, Bruno, Insomnia, Hoppscotch, REST Client,
  Thunder Client, Yaak, Hurl, Kreya and curl, or `all` in one run.
- **Browsable docs** — `open-api preview` emits standalone HTML doc sites
  (Swagger UI, ReDoc, Scalar, Stoplight Elements, RapiDoc).
- **Editor extensions** — VS Code, Zed and JetBrains plugins drive the same
  converter through `@open.api/wasm` / the CLI.
- **MCP server** — `open-api-mcp` exposes the converter tools over stdio
  JSON-RPC for LLM clients.
- **No-install web apps** — `/app/converter` and `/app/previewer` on the landing
  page run the WASM build entirely in the browser.
- **Batch friendly** — reads files or stdin (`-`); `examples/examples.sh`
  regenerates every format from `petstore.yaml`.

## Get Started

### Install the CLI

```bash
./scripts/install.sh [--cli|--vscode|--zed|--jetbrains]   # prebuilt release
./scripts/install-local.sh [--cli|--vscode|--zed|--jetbrains]
```

Or from source:

```bash
cargo install --path crates/open-api-cli
```

Editor extensions live in `packages/extensions/`: `vscode`
(`@open.api/open-api-vscode`, WASM in-editor), `zed` (`open-api-zed`, embeds
`open-api-core`), and `jetbrains` (`io.github.hieudoanm.openapi.idea`, shells
out to the `open-api` CLI).

### Quick start

```bash
cargo run -p open-api-cli -- convert examples/petstore.yaml --format all --out ./collections
# or, after installing the binary:
open-api convert openapi.yaml --format postman --out ./collections
# or generate browsable API docs (HTML):
open-api preview openapi.yaml --format all --out ./docs
```

`open-api convert` supports `postman`, `bruno`, `insomnia`, `hoppscotch`,
`rest-client`, `thunder-client`, `yaak`, `hurl`, `kreya`, `curl` — or `all`.
`open-api preview` supports `swagger-ui`, `redoc`, `scalar`, `stoplight`,
`rapidoc` — or `all`. Inputs are OpenAPI 3.x JSON/YAML files, or `-` for stdin.
No-install browser apps live on the landing page: `/app/converter` and
`/app/previewer` under <https://hieudoanm.github.io/open.api/app/>. See
`packages/landing/docs/` for the full CLI reference.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
