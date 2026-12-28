use super::*;

#[test]
fn permissions_require_a_real_household_or_ownership() {
    let mut me = Device {
        id: Uuid::new_v4(),
        user: Uuid::new_v4(),
        effective: Uuid::new_v4(),
        household: None,
        manager: true,
        shared: false,
        allow: false,
    };
    let mut other = Device {
        user: Uuid::new_v4(),
        shared: true,
        allow: true,
        ..me
    };
    assert!(me.permits(&me, "play"));
    assert!(!me.permits(&other, "stop"));
    me.household = Some(Uuid::new_v4());
    other.household = Some(Uuid::new_v4());
    assert!(!me.permits(&other, "play"));
    other.household = me.household;
    other.shared = false;
    other.allow = false;
    assert!(me.permits(&other, "stop"));
    for op in ["play", "pause", "resume", "seek"] {
        assert!(!me.permits(&other, op));
    }
    me.manager = false;
    assert!(!me.permits(&other, "stop"));
    other.shared = true;
    assert!(me.permits(&other, "play"));
    other.shared = false;
    other.allow = true;
    assert!(me.permits(&other, "seek"));
}

#[test]
fn messages_are_bounded_and_single_line() {
    assert!(text(&"é".repeat(300), 300));
    assert!(!text(&"é".repeat(301), 300));
    assert!(!text("message\nwith control", 300));
}
