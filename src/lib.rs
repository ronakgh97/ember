use anyhow::Result;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, ControlTraceW, EVENT_HEADER_EXT_TYPE_PMC_COUNTERS, EVENT_RECORD,
    EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG_CSWITCH, EVENT_TRACE_FLAG_PROCESS,
    EVENT_TRACE_FLAG_THREAD, EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE,
    EVENT_TRACE_SYSTEM_LOGGER_MODE, StartTraceW, WNODE_FLAG_TRACED_GUID,
};
#[allow(unused)]
use windows::Win32::System::Performance::*;
use windows::core::{GUID, PCWSTR};

#[derive(Debug, Clone, Copy)]
struct PMCounter {
    id: u32,
    name: &'static str,
}
// TODO: query these at runtime using `TraceQueryInformation`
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

#[allow(unused)]
const KERNEL_PROVIDER: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);

static SESSION_NAME: LazyLock<Vec<u16>> =
    LazyLock::new(|| "PMC_Trace_Session\0".encode_utf16().collect());

static EVENT_PROPS: LazyLock<Vec<u64>> = LazyLock::new(|| {
    let session_name = &*SESSION_NAME;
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
});

#[inline]
pub fn start() -> Result<CONTROLTRACE_HANDLE> {
    // remove a leftover session from a crashed run if any
    let session_name = &*SESSION_NAME;
    let old = unsafe { &mut *(EVENT_PROPS.as_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    unsafe {
        let _ = ControlTraceW(
            CONTROLTRACE_HANDLE::default(),
            PCWSTR(session_name.as_ptr()),
            old,
            EVENT_TRACE_CONTROL_STOP,
        );
    }
    let new = unsafe { &mut *(EVENT_PROPS.as_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    let mut h = CONTROLTRACE_HANDLE::default();
    unsafe { StartTraceW(&mut h, PCWSTR(session_name.as_ptr()), new).ok()? };
    Ok(h)
}

#[inline]
pub fn stop(h: CONTROLTRACE_HANDLE) -> Result<()> {
    let props = unsafe { &mut *(EVENT_PROPS.as_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    unsafe {
        let _ = ControlTraceW(h, PCWSTR::null(), props, EVENT_TRACE_CONTROL_STOP); // take event_prop already, name not required
    }
    Ok(())
}

#[repr(C)]
#[derive(Debug, Clone)]
struct PMCState {
    target_pid: Option<u32>,              // pid of the process launched
    target_tids: HashSet<u32>, // tids of threads belonging/contributing to the process launched
    prev_reading: HashMap<u16, Vec<u64>>, // per CPU counter readings from the last context switch, per PMC
    total_readings: Vec<u64>,             // total readings to our process, per PMC
}

// https://learn.microsoft.com/en-us/windows/win32/etw/process-v2-typegroup1
#[inline(always)]
unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    unsafe {
        let r = &*rec;
        let state = &mut *(r.UserContext as *mut PMCState);

        let class = r.EventHeader.ProviderId; // PROCESS or THREAD
        let opcode = r.EventHeader.EventDescriptor.Opcode; // what operation is happening (start, end, etc.)
        let data = r.UserData as *const u8;
        let read_u32 = |offset: usize| (data.add(offset) as *const u32).read_unaligned();

        if class == PROCESS && opcode == 1 {
            // process start: is it the exe WE launched?
            let (pid, parent_pid) = (read_u32(8), read_u32(12));
            if parent_pid == std::process::id() {
                state.target_pid = Some(pid);
            }
        } else if class == THREAD && opcode == 1 {
            // thread start: does it belong to our exe?
            let (pid, tid) = (read_u32(0), read_u32(4));
            if state.target_pid == Some(pid) {
                state.target_tids.insert(tid);
            } else {
                state.target_tids.remove(&tid); // ID got recycled by another process
            }
        } else if class == THREAD && opcode == 36 {
            let outgoing_tid = read_u32(4); // new thread is at 0, old thread at 4
            on_context_switch(r, state, outgoing_tid);
        }
    }
}

// https://learn.microsoft.com/en-us/Windows/Win32/etw/cswitch
#[inline(always)]
unsafe fn on_context_switch(r: &EVENT_RECORD, state: &mut PMCState, outgoing_tid: u32) {
    unsafe {
        let n = state.total_readings.len();
        let cpu = r.BufferContext.Anonymous.ProcessorIndex;

        for i in 0..r.ExtendedDataCount as usize {
            let item = &*r.ExtendedData.add(i);
            if item.ExtType as u32 != EVENT_HEADER_EXT_TYPE_PMC_COUNTERS {
                continue;
            }
            if (item.DataSize as usize) < n * 8 {
                continue;
            }

            let p = item.DataPtr as *const u64;
            let now = |k: usize| p.add(k).read_unaligned(); // counter k, right now

            match state.prev_reading.get_mut(&cpu) {
                Some(prev) => {
                    if state.target_tids.contains(&outgoing_tid) {
                        for k in 0..n {
                            state.total_readings[k] += now(k).wrapping_sub(prev[k]);
                        }
                    }
                    for k in 0..n {
                        prev[k] = now(k);
                    } // every switch refreshes the snapshot
                }
                None => {
                    // first switch we see on this CPU: nothing to subtract from yet
                    state.prev_reading.insert(cpu, (0..n).map(now).collect());
                }
            }
        }
    }
}
