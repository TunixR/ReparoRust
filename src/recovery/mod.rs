//! A Recovery's lifecycle: takes an accepted payload to its ending. Hides how it runs,
//! the cancel signal, panics, the shutdown, and the `done` and `error` messages.

mod connection;
