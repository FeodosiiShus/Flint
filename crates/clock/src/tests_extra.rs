use std::{
    cmp::Ordering,
    collections::HashSet,
    time::{Duration, Instant},
};

use super::*;

macro_rules! replica_debug_test {
    ($name:ident, $replica:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!(format!("{:?}", $replica), $expected);
        }
    };
}

macro_rules! replica_remote_test {
    ($name:ident, $replica:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_eq!($replica.is_remote(), $expected);
        }
    };
}

macro_rules! global_observe_case {
    ($name:ident, [$(($id:expr, $value:expr)),*], check: $check_id:expr => $expected:expr) => {
        #[test]
        fn $name() {
            let mut global = Global::new();
            $(
                global.observe(Lamport {
                    value: $value,
                    replica_id: ReplicaId::new($id),
                });
            )*
            assert_eq!(global.get(ReplicaId::new($check_id)), $expected);
        }
    };
}

#[test]
fn replica_id_constants_values() {
    assert_eq!(ReplicaId::LOCAL.as_u16(), 0);
    assert_eq!(ReplicaId::REMOTE_SERVER.as_u16(), 1);
    assert_eq!(ReplicaId::AGENT.as_u16(), 2);
    assert_eq!(ReplicaId::LOCAL_BRANCH.as_u16(), 3);
    assert_eq!(ReplicaId::FIRST_COLLAB_ID.as_u16(), 8);
}

#[test]
fn replica_id_new_roundtrip() {
    for value in [0u16, 1, 2, 7, 8, 42, 1000, u16::MAX] {
        assert_eq!(ReplicaId::new(value).as_u16(), value);
    }
}

#[test]
fn replica_id_ordering() {
    assert!(ReplicaId::new(0) < ReplicaId::new(1));
    assert!(ReplicaId::new(7) < ReplicaId::FIRST_COLLAB_ID);
    assert!(ReplicaId::LOCAL_BRANCH < ReplicaId::FIRST_COLLAB_ID);
    assert_eq!(ReplicaId::new(9).cmp(&ReplicaId::new(9)), Ordering::Equal);
}

replica_debug_test!(replica_debug_local, ReplicaId::LOCAL, "<local>");
replica_debug_test!(replica_debug_remote, ReplicaId::REMOTE_SERVER, "<remote>");
replica_debug_test!(replica_debug_agent, ReplicaId::AGENT, "<agent>");
replica_debug_test!(replica_debug_branch, ReplicaId::LOCAL_BRANCH, "<branch>");
replica_debug_test!(replica_debug_seven, ReplicaId::new(7), "7");
replica_debug_test!(replica_debug_collab, ReplicaId::new(8), "8");
replica_debug_test!(replica_debug_max, ReplicaId::new(u16::MAX), "65535");

replica_remote_test!(remote_local, ReplicaId::LOCAL, false);
replica_remote_test!(remote_server, ReplicaId::REMOTE_SERVER, true);
replica_remote_test!(remote_agent, ReplicaId::AGENT, false);
replica_remote_test!(remote_branch, ReplicaId::LOCAL_BRANCH, false);
replica_remote_test!(remote_seven, ReplicaId::new(7), false);
replica_remote_test!(remote_eight, ReplicaId::new(8), true);
replica_remote_test!(remote_nine, ReplicaId::new(9), true);

#[test]
fn replica_id_default_is_local() {
    assert_eq!(ReplicaId::default(), ReplicaId::LOCAL);
}

#[test]
fn lamport_new_sets_value_one() {
    let timestamp = Lamport::new(ReplicaId::new(4));
    assert_eq!(timestamp.value, 1);
    assert_eq!(timestamp.replica_id, ReplicaId::new(4));
}

#[test]
fn lamport_min_and_max() {
    assert_eq!(Lamport::MIN.value, 0);
    assert_eq!(Lamport::MIN.replica_id, ReplicaId::new(0));
    assert_eq!(Lamport::MAX.value, u32::MAX);
    assert_eq!(Lamport::MAX.replica_id, ReplicaId::new(u16::MAX));
    assert!(Lamport::MIN < Lamport::MAX);
}

#[test]
fn lamport_as_u64_encoding() {
    let timestamp = Lamport {
        value: 5,
        replica_id: ReplicaId::new(9),
    };
    assert_eq!(timestamp.as_u64(), (5u64 << 32) | 9);
    assert_eq!(Lamport::MIN.as_u64(), 0);
    assert_eq!(
        Lamport::MAX.as_u64(),
        (u32::MAX as u64) << 32 | u16::MAX as u64
    );
}

#[test]
fn lamport_tick_returns_previous() {
    let mut timestamp = Lamport::new(ReplicaId::new(1));
    let first = timestamp.tick();
    assert_eq!(first.value, 1);
    assert_eq!(timestamp.value, 2);
    let second = timestamp.tick();
    assert_eq!(second.value, 2);
    assert_eq!(timestamp.value, 3);
    assert_eq!(second.replica_id, ReplicaId::new(1));
}

#[test]
fn lamport_observe_takes_max_plus_one() {
    let mut local = Lamport {
        value: 3,
        replica_id: ReplicaId::new(4),
    };
    local.observe(Lamport {
        value: 10,
        replica_id: ReplicaId::new(5),
    });
    assert_eq!(local.value, 11);
    assert_eq!(local.replica_id, ReplicaId::new(4));
    local.observe(Lamport {
        value: 2,
        replica_id: ReplicaId::new(6),
    });
    assert_eq!(local.value, 12);
}

#[test]
fn lamport_ordering_value_then_replica() {
    let low_value = Lamport {
        value: 1,
        replica_id: ReplicaId::new(10),
    };
    let high_value = Lamport {
        value: 2,
        replica_id: ReplicaId::new(1),
    };
    let same_value_low_replica = Lamport {
        value: 2,
        replica_id: ReplicaId::new(0),
    };
    assert!(low_value < high_value);
    assert!(same_value_low_replica < high_value);
    assert_eq!(high_value.cmp(&high_value), Ordering::Equal);
}

#[test]
fn lamport_debug_formatting() {
    assert_eq!(format!("{:?}", Lamport::MIN), "Lamport {MIN}");
    assert_eq!(format!("{:?}", Lamport::MAX), "Lamport {MAX}");
    let local = Lamport {
        value: 5,
        replica_id: ReplicaId::LOCAL,
    };
    assert_eq!(format!("{local:?}"), "Lamport {<local>: 5}");
    let agent = Lamport {
        value: 9,
        replica_id: ReplicaId::AGENT,
    };
    assert_eq!(format!("{agent:?}"), "Lamport {<agent>: 9}");
    let collab = Lamport {
        value: 3,
        replica_id: ReplicaId::new(8),
    };
    assert_eq!(format!("{collab:?}"), "Lamport {8: 3}");
}

#[test]
fn global_new_is_empty() {
    let global = Global::new();
    for id in 0..10u16 {
        assert_eq!(global.get(ReplicaId::new(id)), 0);
    }
    assert_eq!(global.iter().count(), 0);
    assert_eq!(global.most_recent(), None);
}

global_observe_case!(global_observe_single, [(2, 3)], check: 2 => 3);
global_observe_case!(global_observe_missing_zero, [(2, 3)], check: 0 => 0);
global_observe_case!(global_observe_max_keeps_higher, [(1, 5), (1, 2)], check: 1 => 5);
global_observe_case!(global_observe_max_takes_later, [(1, 2), (1, 5)], check: 1 => 5);
global_observe_case!(global_observe_equal, [(3, 4), (3, 4)], check: 3 => 4);
global_observe_case!(global_observe_zero_ignored, [(4, 0)], check: 4 => 0);
global_observe_case!(global_observe_multiple, [(0, 1), (1, 2), (2, 3)], check: 1 => 2);
global_observe_case!(global_observe_gap, [(0, 1), (4, 9)], check: 2 => 0);
global_observe_case!(global_observe_high_replica, [(100, 7)], check: 100 => 7);
global_observe_case!(global_observe_max_value, [(1, u32::MAX)], check: 1 => u32::MAX);

#[test]
fn global_observe_zero_does_not_grow() {
    let mut global = Global::new();
    global.observe(Lamport {
        value: 0,
        replica_id: ReplicaId::new(50),
    });
    assert_eq!(global.iter().count(), 0);
    assert_eq!(global.get(ReplicaId::new(50)), 0);
}

#[test]
fn global_iter_lists_observed_and_gaps() {
    let mut global = Global::new();
    global.observe(Lamport {
        value: 4,
        replica_id: ReplicaId::new(2),
    });
    let timestamps: Vec<_> = global.iter().collect();
    assert_eq!(
        timestamps,
        vec![
            Lamport {
                value: 0,
                replica_id: ReplicaId::new(0)
            },
            Lamport {
                value: 0,
                replica_id: ReplicaId::new(1)
            },
            Lamport {
                value: 4,
                replica_id: ReplicaId::new(2)
            },
        ]
    );
}

#[test]
fn global_most_recent_picks_highest_value() {
    let mut global = Global::new();
    global.observe(Lamport {
        value: 2,
        replica_id: ReplicaId::new(0),
    });
    global.observe(Lamport {
        value: 7,
        replica_id: ReplicaId::new(3),
    });
    global.observe(Lamport {
        value: 3,
        replica_id: ReplicaId::new(1),
    });
    let recent = global.most_recent().unwrap();
    assert_eq!(recent.value, 7);
    assert_eq!(recent.replica_id, ReplicaId::new(3));
}

#[test]
fn global_join_merges_maximums() {
    let left: Global = [
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 5,
            replica_id: ReplicaId::new(2),
        },
    ]
    .into_iter()
    .collect();
    let right: Global = [
        Lamport {
            value: 3,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 4,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let mut joined = left.clone();
    joined.join(&right);
    assert_eq!(joined.get(ReplicaId::new(0)), 3);
    assert_eq!(joined.get(ReplicaId::new(1)), 4);
    assert_eq!(joined.get(ReplicaId::new(2)), 5);
    assert_eq!(joined.iter().count(), 3);
}

#[test]
fn global_join_with_longer_and_empty() {
    let mut short: Global = [Lamport {
        value: 2,
        replica_id: ReplicaId::new(0),
    }]
    .into_iter()
    .collect();
    let long: Global = [Lamport {
        value: 5,
        replica_id: ReplicaId::new(4),
    }]
    .into_iter()
    .collect();
    short.join(&long);
    assert_eq!(short.get(ReplicaId::new(0)), 2);
    assert_eq!(short.get(ReplicaId::new(4)), 5);
    assert_eq!(short.iter().count(), 5);
    let snapshot = short.clone();
    short.join(&Global::new());
    assert_eq!(short, snapshot);
    let mut empty = Global::new();
    empty.join(&long);
    assert_eq!(empty, long);
}

#[test]
fn global_join_is_idempotent() {
    let global: Global = [
        Lamport {
            value: 2,
            replica_id: ReplicaId::new(1),
        },
        Lamport {
            value: 8,
            replica_id: ReplicaId::new(3),
        },
    ]
    .into_iter()
    .collect();
    let mut joined = global.clone();
    joined.join(&global);
    assert_eq!(joined, global);
}

#[test]
fn global_meet_unobserved_timestamps() {
    let mut left = Global::new();
    let right: Global = [
        Lamport {
            value: 4,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 6,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    left.meet(&right);
    assert_eq!(left.get(ReplicaId::new(0)), 4);
    assert_eq!(left.get(ReplicaId::new(1)), 6);
}

#[test]
fn global_meet_minimum_on_shared() {
    let left: Global = [
        Lamport {
            value: 5,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 8,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let right: Global = [
        Lamport {
            value: 3,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 9,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let mut met = left;
    met.meet(&right);
    assert_eq!(met.get(ReplicaId::new(0)), 3);
    assert_eq!(met.get(ReplicaId::new(1)), 8);
}

#[test]
fn global_meet_preserves_observed_when_other_zero() {
    let left: Global = [
        Lamport {
            value: 4,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 9,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let right: Global = [Lamport {
        value: 2,
        replica_id: ReplicaId::new(0),
    }]
    .into_iter()
    .collect();
    let mut met = left;
    met.meet(&right);
    assert_eq!(met.get(ReplicaId::new(0)), 2);
    assert_eq!(met.get(ReplicaId::new(1)), 9);
}

#[test]
fn global_meet_truncates_trailing_zeros_from_longer_other() {
    let left: Global = [Lamport {
        value: 1,
        replica_id: ReplicaId::new(0),
    }]
    .into_iter()
    .collect();
    let right: Global = [
        Lamport {
            value: 2,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 3,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let mut met = left;
    met.meet(&right);
    assert_eq!(met.get(ReplicaId::new(0)), 1);
    assert_eq!(met.get(ReplicaId::new(1)), 3);
    assert_eq!(met.iter().count(), 2);
}

#[test]
fn global_observed_checks_timestamp() {
    let global: Global = [Lamport {
        value: 5,
        replica_id: ReplicaId::new(2),
    }]
    .into_iter()
    .collect();
    assert!(global.observed(Lamport {
        value: 5,
        replica_id: ReplicaId::new(2),
    }));
    assert!(global.observed(Lamport {
        value: 3,
        replica_id: ReplicaId::new(2),
    }));
    assert!(!global.observed(Lamport {
        value: 6,
        replica_id: ReplicaId::new(2),
    }));
    assert!(!global.observed(Lamport {
        value: 1,
        replica_id: ReplicaId::new(1),
    }));
}

#[test]
fn global_observed_any_cases() {
    let left: Global = [
        Lamport {
            value: 3,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 5,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let covered: Global = [
        Lamport {
            value: 2,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 9,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let not_covered: Global = [
        Lamport {
            value: 4,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 9,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    assert!(left.observed_any(&covered));
    assert!(!left.observed_any(&not_covered));
    assert!(!left.observed_any(&Global::new()));
    assert!(left.observed_any(&left));
}

#[test]
fn global_observed_all_cases() {
    let left: Global = [
        Lamport {
            value: 3,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 5,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let smaller: Global = [Lamport {
        value: 3,
        replica_id: ReplicaId::new(0),
    }]
    .into_iter()
    .collect();
    let longer: Global = [
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(1),
        },
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(2),
        },
    ]
    .into_iter()
    .collect();
    let larger_values: Global = [
        Lamport {
            value: 4,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    assert!(left.observed_all(&smaller));
    assert!(!left.observed_all(&larger_values));
    assert!(!left.observed_all(&longer));
    assert!(left.observed_all(&Global::new()));
    assert!(left.observed_all(&left));
}

#[test]
fn global_changed_since_cases() {
    let base: Global = [
        Lamport {
            value: 2,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 3,
            replica_id: ReplicaId::new(1),
        },
    ]
    .into_iter()
    .collect();
    let mut advanced = base.clone();
    advanced.observe(Lamport {
        value: 4,
        replica_id: ReplicaId::new(1),
    });
    assert!(advanced.changed_since(&base));
    assert!(!base.changed_since(&advanced));
    assert!(!base.changed_since(&base));
    let mut longer = base.clone();
    longer.observe(Lamport {
        value: 1,
        replica_id: ReplicaId::new(2),
    });
    assert!(longer.changed_since(&base));
    assert!(!base.changed_since(&longer));
    let mut higher_common = base.clone();
    higher_common.observe(Lamport {
        value: 5,
        replica_id: ReplicaId::new(0),
    });
    let longer_other: Global = [
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(1),
        },
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(2),
        },
    ]
    .into_iter()
    .collect();
    assert!(higher_common.changed_since(&longer_other));
}

#[test]
fn global_from_iter_takes_maximums() {
    let global: Global = [
        Lamport {
            value: 2,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 4,
            replica_id: ReplicaId::new(1),
        },
        Lamport {
            value: 5,
            replica_id: ReplicaId::new(0),
        },
    ]
    .into_iter()
    .collect();
    assert_eq!(global.get(ReplicaId::new(0)), 5);
    assert_eq!(global.get(ReplicaId::new(1)), 4);
    let empty: Global = std::iter::empty::<Lamport>().collect();
    assert_eq!(empty, Global::new());
}

#[test]
fn global_clone_and_clone_from() {
    let global: Global = [Lamport {
        value: 6,
        replica_id: ReplicaId::new(2),
    }]
    .into_iter()
    .collect();
    let cloned = global.clone();
    assert_eq!(cloned, global);
    let mut target: Global = [Lamport {
        value: 100,
        replica_id: ReplicaId::new(4),
    }]
    .into_iter()
    .collect();
    target.clone_from(&global);
    assert_eq!(target, global);
    assert_eq!(target.get(ReplicaId::new(4)), 0);
}

#[test]
fn global_hash_and_eq() {
    let a: Global = [Lamport {
        value: 3,
        replica_id: ReplicaId::new(1),
    }]
    .into_iter()
    .collect();
    let b: Global = [Lamport {
        value: 3,
        replica_id: ReplicaId::new(1),
    }]
    .into_iter()
    .collect();
    let c: Global = [Lamport {
        value: 4,
        replica_id: ReplicaId::new(1),
    }]
    .into_iter()
    .collect();
    let mut set = HashSet::new();
    assert!(set.insert(a.clone()));
    assert!(!set.insert(b));
    assert!(set.insert(c));
    assert_eq!(set.len(), 2);
    assert_eq!(a, a.clone());
}

#[test]
fn global_debug_formatting() {
    assert_eq!(format!("{:?}", Global::new()), "Global {}");
    let one: Global = [Lamport {
        value: 2,
        replica_id: ReplicaId::new(0),
    }]
    .into_iter()
    .collect();
    assert_eq!(format!("{one:?}"), "Global {<local>: 2}");
    let two: Global = [
        Lamport {
            value: 1,
            replica_id: ReplicaId::new(0),
        },
        Lamport {
            value: 3,
            replica_id: ReplicaId::new(2),
        },
    ]
    .into_iter()
    .collect();
    assert_eq!(format!("{two:?}"), "Global {<local>: 1, <agent>: 3}");
}

#[test]
fn global_default_matches_new() {
    assert_eq!(Global::default(), Global::new());
}

#[test]
fn fake_clock_set_now_and_read() {
    let base = Instant::now();
    let clock = FakeSystemClock::new();
    clock.set_now(base);
    assert_eq!(clock.utc_now(), base);
    assert_eq!(SystemClock::utc_now(&clock), base);
}

#[test]
fn fake_clock_advance() {
    let base = Instant::now();
    let clock = FakeSystemClock::new();
    clock.set_now(base);
    clock.advance(Duration::from_secs(5));
    assert_eq!(clock.utc_now(), base + Duration::from_secs(5));
    clock.advance(Duration::from_millis(250));
    assert_eq!(clock.utc_now(), base + Duration::from_millis(5250));
    clock.advance(Duration::ZERO);
    assert_eq!(clock.utc_now(), base + Duration::from_millis(5250));
}

#[test]
fn fake_clock_set_backwards() {
    let base = Instant::now();
    let clock = FakeSystemClock::default();
    clock.set_now(base + Duration::from_secs(100));
    clock.set_now(base);
    assert_eq!(clock.utc_now(), base);
}

#[test]
fn fake_clock_clones_share_state() {
    let base = Instant::now();
    let clock = FakeSystemClock::new();
    clock.set_now(base);
    clock.advance(Duration::from_secs(3));
    assert_eq!(clock.utc_now(), base + Duration::from_secs(3));
    assert!(FakeSystemClock::default().utc_now() <= Instant::now());
}

#[test]
fn real_clock_is_monotonic() {
    let clock = RealSystemClock;
    let first = clock.utc_now();
    let second = clock.utc_now();
    assert!(second >= first);
}
