use anyhow::Result;
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, StartTraceW,
    WNODE_FLAG_TRACED_GUID,
};
use windows::Win32::System::Performance::*;
use windows::core::{GUID, PCWSTR};

#[derive(Debug, Clone, Copy)]
struct PMCSource {
    id: u32,
    name: &'static str,
}

#[rustfmt::skip]
const PMC_SOURCES: [PMCSource; 6] = [
    PMCSource { id: 25, name: "cycles" },
    PMCSource { id: 26, name: "instructions" },
    PMCSource { id: 28, name: "llc-refs" },
    PMCSource { id: 29, name: "llc-misses" },
    PMCSource { id: 30, name: "branches" },
    PMCSource { id: 31, name: "branch-misses" },
];

// event tracing identifiers for process and thread events
const PROCESS: GUID = GUID::from_u128(0x3d6fa8d0_fe05_11d0_9dda_00c04fd7ba7c);
const THREAD: GUID = GUID::from_u128(0x3d6fa8d1_fe05_11d0_9dda_00c04fd7ba7c);
const KERNEL_PROVIDER: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);

#[derive(Debug, Clone, Copy)]
struct PmcEvent {
    source: PMCSource,
    value: u64,
    process_id: u64,
    thread_id: u64,
    timestamp: u64,
}

pub struct PMCTracer {
    session_handle: u64,
    trace_handle: CONTROLTRACE_HANDLE,
    session_name: Vec<u16>,
    properties: Vec<u8>,
    rx: std::sync::mpsc::Receiver<PmcEvent>,
    _tx: std::sync::mpsc::Sender<PmcEvent>,
    _worker: Option<std::thread::JoinHandle<()>>,
}

impl PMCSource {
    pub fn start() -> Result<()> {
        let session_name = "PMC_Trace_Session\0".encode_utf16().collect::<Vec<u16>>();
        let event_trace_props_size = size_of::<EVENT_TRACE_PROPERTIES>();

        let props_size = event_trace_props_size + session_name.len() * 2 + 2;
        // 2 byte for log file name, which is empty, so minimum size

        // let mut buf = vec![0u8; properties_size];
        // let props = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES; // may not aligned properly

        let required_size = props_size.div_ceil(align_of::<EVENT_TRACE_PROPERTIES>());
        let buf = vec![0u64; required_size];
        let props = buf.as_ptr() as *mut EVENT_TRACE_PROPERTIES;

        unsafe {
            let p = &mut *props;
            p.Wnode.BufferSize = props_size as u32;
            p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            p.Wnode.ClientContext = 1; // QPC clock resolution
            p.BufferSize = 1024;
            p.MinimumBuffers = 8;
            p.MaximumBuffers = 32;
            p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
            p.LogFileNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
            p.LoggerNameOffset = p.LogFileNameOffset + 2; // empty log file name

            let mut trace_handle = CONTROLTRACE_HANDLE::default();
            let status = StartTraceW(&mut trace_handle, PCWSTR(session_name.as_ptr()), props);
            if status.is_err() {
                return Err(anyhow::anyhow!("StartTraceW failed: {:?}", status));
            }

            Ok(())
        }
    }
}
