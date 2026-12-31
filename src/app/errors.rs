use std::fmt::Display;

pub fn report<T, E: Display>(context: &str, result: Result<T, E>) -> Option<T> {
    result
        .inspect_err(|error| eprintln!("{context}: {error}"))
        .ok()
}
