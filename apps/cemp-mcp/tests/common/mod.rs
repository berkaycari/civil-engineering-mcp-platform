use std::sync::Once;

pub fn configure_test_signing_key() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        #[cfg(debug_assertions)]
        cemp_project::security::set_test_approval_signing_key(Some(vec![0x42; 32]))
            .expect("set integration test signing key");
        #[cfg(not(debug_assertions))]
        std::env::set_var(
            cemp_project::security::ENV_PLATFORM_APPROVAL_KEY,
            "cemp-integration-test-only-signing-key",
        );
    });
}
