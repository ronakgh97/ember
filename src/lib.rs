use anyhow::Result;
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, ControlTraceW, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG_CSWITCH,
    EVENT_TRACE_FLAG_PROCESS, EVENT_TRACE_FLAG_THREAD, EVENT_TRACE_PROPERTIES,
    EVENT_TRACE_REAL_TIME_MODE, EVENT_TRACE_SYSTEM_LOGGER_MODE, StartTraceW,
    WNODE_FLAG_TRACED_GUID,
};
#[allow(unused)]
use windows::Win32::System::Performance::*;
use windows::core::{GUID, PCWSTR};

#[derive(Debug, Clone, Copy)]
struct PMCounter {
    id: u32,
    name: &'static str,
}
#[rustfmt::skip]
const PMCS: [PMCounter; 6] = [
    PMCounter { id: 25, name: "cycles" },
    PMCounter { id: 26, name: "instructions" },
    PMCounter { id: 28, name: "llc-refs" },
    PMCounter { id: 29, name: "llc-misses" },
    PMCounter { id: 30, name: "branches" },
    PMCounter { id: 31, name: "branch-misses" },
];

// event tracing identifiers for process and thread events
const PROCESS: GUID = GUID::from_u128(0x3d6fa8d0_fe05_11d0_9dda_00c04fd7ba7c);
const THREAD: GUID = GUID::from_u128(0x3d6fa8d1_fe05_11d0_9dda_00c04fd7ba7c);
const KERNEL_PROVIDER: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);

fn get_session_name() -> Vec<u16> {
    "PMC_Trace_Session\0".encode_utf16().collect()
}

#[inline]
fn build_props() -> Vec<u64> {
    let session_name = get_session_name();
    let event_trace_props_size = size_of::<EVENT_TRACE_PROPERTIES>();
    let props_size = event_trace_props_size + session_name.len() * 2 + 2;
    // log file name is empty, so minimum size is 2 bytes

    // let mut buf = vec![0u8; properties_size];
    // let props = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES; // may not aligned properly

    let required_size = props_size.div_ceil(align_of::<EVENT_TRACE_PROPERTIES>());
    let mut buf = vec![0u64; required_size];
    let props = unsafe { &mut *(buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    props.Wnode.BufferSize = props_size as u32;
    props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    props.Wnode.ClientContext = 1; // QPC clock resolution
    props.BufferSize = 1536;
    props.MinimumBuffers = 64;
    props.MaximumBuffers = 256;
    props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
    props.EnableFlags =
        EVENT_TRACE_FLAG_PROCESS | EVENT_TRACE_FLAG_THREAD | EVENT_TRACE_FLAG_CSWITCH;
    props.LogFileNameOffset = event_trace_props_size as u32;
    props.LoggerNameOffset = event_trace_props_size as u32 + 2;
    buf
}

pub fn start() -> Result<CONTROLTRACE_HANDLE> {
    // remove a leftover session from a crashed run if any
    let session_name = get_session_name();
    let old = build_props();
    unsafe {
        let _ = ControlTraceW(
            CONTROLTRACE_HANDLE::default(),
            PCWSTR(session_name.as_ptr()),
            old,
            EVENT_TRACE_CONTROL_STOP,
        );
    }
    let new = build_props();
    let mut h = CONTROLTRACE_HANDLE::default();
    unsafe { StartTraceW(&mut h, PCWSTR(session_name.as_ptr()), new).ok()? };
    Ok(h)
}

pub fn end(h: CONTROLTRACE_HANDLE) -> Result<u32> {}
