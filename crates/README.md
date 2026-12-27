# crates/ — open.api Rust workspace

The Rust workspace behind the OpenAPI converter — conversion engine plus the
`.http` client core, consumed by the CLI, MCP server and wasm bindings.

Members of the root Cargo workspace. Clients (CLI, desktop, extensions, landing)
never reimplement shared logic — they consume these crates.

| Crate                             | Kind                | Purpose                                                                       |
| --------------------------------- | ------------------- | ----------------------------------------------------------------------------- |
| [`open-api-cli`](open-api-cli/)   | binary (`open-api`) | Command-line interface for converting OpenAPI specs to API client collections |
| [`open-api-core`](open-api-core/) | library             | Core OpenAPI to API client collection converter                               |
| [`open-api-mcp`](open-api-mcp/)   | library             | MCP server exposing OpenAPI-to-collection conversion as tools over stdio      |
| [`open-api-wasm`](open-api-wasm/) | library             | WebAssembly bindings for open-api-core                                        |

## Layering

```
open-api-cli  ──┐
open-api-mcp  ──┼─▶ open-api-core
open-api-wasm ──┘
```

`open-api-core` owns the shared logic; consumers stay thin shells over it.

## Commands

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo run -p open-api-cli   # run the CLI
```
