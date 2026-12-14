//! Our INDI integration against real libindi drivers: an `indiserver` per test running
//! `indi_simulator_ccd` (and later `indi_simulator_telescope`), each on its own port, local
//! socket and `HOME`, so the developer's 7624 and `~/.indi` are never touched.
//!
//! Ignored by default: `cargo test --test indi_simulator -- --ignored` runs it, and fails
//! (never skips) without `indiserver` (`apt install indi-bin`, or `NA_INDISERVER=<path>`).
//! CI's `rust-indi-simulator` job runs it against the current libindi and Ubuntu's.
//! The scripted `FakeCcd` keeps the edge cases a real driver will not produce on demand;
//! `fake_contract_tests` holds its shapes to the simulator's.

#![cfg(unix)]

mod indi_sim;
