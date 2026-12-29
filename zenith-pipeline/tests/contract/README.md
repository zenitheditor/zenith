# Zenith Public Integration Contract Tests

> **RED HERE = YOU BREAK HOST APPLICATIONS.**
>
> Failing a test in this folder means a promise in
> [`docs/integration-contract.md`](../../../docs/integration-contract.md) was
> violated. A breaking change requires a new major version and an explicit
> migration note in `CHANGELOG.md`.

Each test uses only the public API that an embedding host application sees, and
is named after its contract ID (`contract_01_...` through `contract_11_...`).

Run just this suite with:

```bash
cargo test -p zenith-pipeline --test integration_contract --locked
```
