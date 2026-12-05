# Relay 544 RETURN: #189 park fix

Reviewed commit `aa33263d0e9b8748a36a4ebc98e4eb68c3549104` only.

## Checklist

1. **PASS** — In image A, when `arthur_reply::owed()` is true, the park deadline is `min(existing deadline, monotonic_ns() + 10_000_000)` at `userland/neo-init/src/desktop_session.rs:2533-2540`. This applies on every path into `scene.park` at line 2546; `Scene::park` also applies its existing login deadline when enabled (`:469-472`).
2. **PASS** — When no reply is owed, the new conditional leaves the existing deadline untouched (`:2535-2540`), and the surface remains in the wait set (`:2500-2507`).
3. **PASS** — Each tick returns to the loop, where `arthur_reply::flush(None)` runs before another park (`:2449-2454` in the commit). The owed reply is therefore retried without needing another event.
4. **PASS** — Arthur's request is still in flight until its reply is received; the session loop does not read another request while the reply is owed (`:1601-1607`, `:2449-2456`). Omitting his surface from the wait set during that interval cannot discard or reorder a subsequent request from him. Other wait items remain included.
5. **PASS** — Matches the client table pattern: `apps::arthur_owed()` suppresses Arthur's surface wait (`:2496-2507`), while `apps::needs_tick(&apps)` bounds the deadline by `apps::PARK_TICK_NS` (`:2527-2532`; constant at `:3718`). The image-A branch applies the same pattern using `arthur_reply::owed()` and the same 10 ms interval (`:1596-1599`, `:2533-2540`).
6. **PASS** — No test is added in this commit. The scenario covered is an image-A WM parked after a reply send to Arthur is owed: the 10 ms deadline wakes it, `flush(None)` retries, and this repeats until delivery or session failure. This is the interaction introduced by rebasing #108 onto #138.
7. **PASS** — No new feature is added; this is a bounded park/retry correction for the existing owed-reply behavior. No prior-art survey is needed.

## Environment note

The RAG health check at `http://127.0.0.1:8404/health` failed with connection refused. Review used direct source reads.
