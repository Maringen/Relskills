# Tear models for the Relskills API

A [tear](https://github.com/anomalyco/tear) model test that drives the real
`relskills` binary over HTTP: each trial starts a fresh process on an in-memory
store (`RELATE_DATABASE=:memory:`, `RELSKILLS_SEED=0`) and replays a seeded
sequence of writes. Failures shrink to a minimal case and print a
`tpbt1_…` replay token.

```sh
cargo build --bin relskills                  # the host starts this binary
tear test tear-host/Cargo.toml --runs 200
tear test tear-host/Cargo.toml --test relskills-api --runs 200
tear test tear-host/Cargo.toml --replay tpbt1_…
```

`RELSKILLS_BIN` points the host at another build of the server.

Two tests share the host:

- `relskills-api` — create employees, refuse an unauthenticated write, relate
  two existing employees. Invariants: a 200 create adds exactly one node with
  the submitted name, a 401 write changes nothing, and an edge reported as
  created is visible in `GET /graph`.
- `relskills-api-padded` — the same writes with surrounding whitespace in the
  name, which the API normalises for the id but not for the stored name.

Property tests for the natural-language translator live in `src/nl.rs`
(`tear_*` tests) and run with `cargo test --bin relskills tear_`.
