use std::collections::HashSet;
use windows::core::GUID;

#[derive(Debug, Clone, Copy)]
pub struct PMCSource {
    pub id: u32,
    pub name: &'static str,
}

#[rustfmt::skip]
const PMC_SOURCES: [PMCSource; 6] = [
    PMCSource { id: 26, name: "instructions" },
    PMCSource { id: 25, name: "cycles" },
    PMCSource { id: 28, name: "llc-refs" },
    PMCSource { id: 29, name: "llc-misses" },
    PMCSource { id: 30, name: "branches" },
    PMCSource { id: 31, name: "branch-misses" },
];

const PROCESS: GUID = GUID::from_u128(0x3d6fa8d0_fe05_11d0_9dda_00c04fd7ba7c);
const THREAD: GUID = GUID::from_u128(0x3d6fa8d1_fe05_11d0_9dda_00c04fd7ba7c);

struct Profiler {
    process_id: Option<u32>,
    thread_ids: HashSet<u32>,
}
