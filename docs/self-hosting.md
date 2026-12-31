# Self-hosting

For yourself, the [README](../README.md#run-it) is enough. This page is for sharing an instance with people you trust.
Read the [security design](security-design.md) first, and put the server behind a proxy that provides HTTPS.

Set `SIGNUP_ENABLED=false` once everyone has an account. Tractate ships no terms of service or privacy policy, because it
is not offered as a service. If you open an instance to the public, those are yours to write.

## Scaling

One process serves the web app and runs the worker. To scale out, run `tractate serve` with `WORKER=false` and any number
of `tractate worker` processes against the same `DATA_DIR`; the queue hands each run to exactly one worker. The limits are
`MAX_PARALLEL_RUNS` per worker, `MAX_PARALLEL_AGENTS` per run, and a per-provider limit you set next to each API key.
Storage is SQLite, which suits one machine. Past that, the storage layer (`server/src/store.rs`) is the part to move to a
networked database.

## Commands

| Command | Use |
| --- | --- |
| `tractate serve` | The web server and worker |
| `tractate worker` | A worker only |
| `tractate purge` | Apply the retention limits now (the server also does this every six hours) |
| `tractate set-password <email>` | Reset a lost password, read from standard input. There is no reset-by-email. |
| `tractate set-email <email> <new-email>` | Correct an account's email address |
| `tractate delete-account <email>` | Delete an account and everything in it |
| `tractate delete-paper <id>` | Delete one paper and its history |
