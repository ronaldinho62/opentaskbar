use super::*;

#[test]
fn nested_initialization_does_not_unbalance_a_foreign_apartment() {
    // Run on a dedicated thread so the apartment state is deterministic.
    std::thread::spawn(|| {
        let first = ComApartment::sta().expect("fresh thread can initialize COM");
        assert!(first.owns());
        // A second init of the *same* mode returns S_FALSE and owns a
        // reference that must be balanced too.
        let second = ComApartment::sta().expect("same-mode init succeeds");
        assert!(second.owns());
        drop(second);
        drop(first);

        // A different mode returns RPC_E_CHANGED_MODE: usable, but the
        // guard must not uninitialize a foreign apartment.
        let outer = ComApartment::mta().expect("fresh thread can initialize COM");
        assert!(outer.owns());
        let inner = ComApartment::sta().expect("a changed mode is not a failure");
        assert!(
            !inner.owns(),
            "a mismatched-mode init must be a no-op guard"
        );
        drop(inner);
        drop(outer);
    })
    .join()
    .expect("guard drops must not fault");
}
