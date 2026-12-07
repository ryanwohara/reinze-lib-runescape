//! Fixed mIRC colours for values whose colour carries meaning.
//!
//! These bypass the c1/c2 palette on purpose: those two colours are per-user
//! configurable and carry no meaning, so a themed colour cannot say "this
//! loses money" (`+chef`) or "this player is behind" (`+compare`).

pub const GREEN: &str = "\x0303";
pub const RED: &str = "\x0304";
pub const YELLOW: &str = "\x0308";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yellow_is_mirc_yellow() {
        assert_eq!(YELLOW, "\x0308");
    }
}
