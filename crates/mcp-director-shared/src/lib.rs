pub mod error;
pub mod events;
pub mod logging;

rust_i18n::i18n!("locales");

#[cfg(test)]
mod tests {
    #[test]
    fn test_i18n() {
        // Check that the macro works and we can get a translation
        // Even if there are no keys, it will return the key itself
        assert_eq!(rust_i18n::t!("test"), "test");
    }
}
