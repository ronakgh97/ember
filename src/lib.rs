use anyhow::{Result, anyhow};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::thread::JoinHandle;
use windows::Win32::System::Diagnostics::Etw::{
    CLASSIC_EVENT_ID, CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW,
    EVENT_HEADER_EXT_TYPE_PMC_COUNTERS, EVENT_RECORD, EVENT_TRACE_CONTROL_STOP,
    EVENT_TRACE_FLAG_CSWITCH, EVENT_TRACE_FLAG_PROCESS, EVENT_TRACE_FLAG_THREAD,
    EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE,
    EVENT_TRACE_SYSTEM_LOGGER_MODE, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD,
    PROCESS_TRACE_MODE_REAL_TIME, PROFILE_SOURCE_INFO, ProcessTrace, StartTraceW,
    TracePmcCounterListInfo, TracePmcEventListInfo, TraceProfileSourceListInfo,
    TraceQueryInformation, TraceSetInformation, WNODE_FLAG_TRACED_GUID,
};
#[allow(unused)]
use windows::Win32::System::Performance::*;
use windows::core::{GUID, PCWSTR, PWSTR};

#[repr(C)]
#[derive(Debug, Clone)]
pub struct PmcSource {
    id: u32,
    label: String,
    min_interval: u32,
    max_interval: u32,
}
const PMCS_LABEL: [&str; 6] = [
    "UnhaltedCoreCycles",
    "InstructionRetired",
    "LLCReference",
    "LLCMisses",
    "BranchInstructionRetired",
    "BranchMispredictsRetired",
];

#[inline]
pub fn available_pmcs() -> Result<Vec<PmcSource>> {
    unsafe {
        let h = CONTROLTRACE_HANDLE::default();
        let mut len = 0u32;
        let _ = TraceQueryInformation(
            h,
            TraceProfileSourceListInfo,
            std::ptr::null_mut(),
            0,
            Some(&mut len), // get required buffer size on first fail
        );
        let mut buf = vec![0u64; (len as usize).div_ceil(align_of::<PROFILE_SOURCE_INFO>())];
        TraceQueryInformation(
            h,
            TraceProfileSourceListInfo,
            buf.as_mut_ptr().cast(),
            len,
            Some(&mut len),
        )
        .ok()?;

        let mut srcs = vec![];
        let mut p = buf.as_ptr() as *const u8;
        loop {
            let e = &*(p as *const PROFILE_SOURCE_INFO);
            srcs.push(PmcSource {
                id: e.Source,
                label: PCWSTR(e.Description.as_ptr()).to_string()?,
                min_interval: e.MinInterval,
                max_interval: e.MaxInterval,
            });
            if e.NextEntryOffset == 0 {
                break;
            }
            p = p.add(e.NextEntryOffset as usize);
        }
        Ok(srcs)
    }
}
#[inline]
pub fn resolve_pmcs(src: &[PmcSource]) -> Result<Vec<PmcSource>> {
    let mut pmcs = Vec::with_capacity(PMCS_LABEL.len());

    // keep only the PMCs we care about, in the order we care about them
    for label in PMCS_LABEL {
        let Some(pmc) = src.iter().find(|pmc| pmc.label == label) else {
            return Err(anyhow!("pmc source '{label}' not found"));
        };
        pmcs.push(PmcSource {
            id: pmc.id,
            label: label.to_string(),
            min_interval: pmc.min_interval,
            max_interval: pmc.max_interval,
        });
    }
    Ok(pmcs)
}

// event tracing identifiers for process and thread events
const PROCESS: GUID = GUID::from_u128(0x3d6fa8d0_fe05_11d0_9dda_00c04fd7ba7c);
const THREAD: GUID = GUID::from_u128(0x3d6fa8d1_fe05_11d0_9dda_00c04fd7ba7c);

#[allow(unused)]
// https://learn.microsoft.com/en-us/windows/win32/etw/perfinfo
const PERFINFO: GUID = GUID::from_u128(0xce1dbfb4_137e_4da6_87b0_3f59aa102cbc);

#[allow(unused)]
const KERNEL_PROVIDER: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);

static SESSION_NAME: LazyLock<Vec<u16>> =
    LazyLock::new(|| "ember_session\0".encode_utf16().collect());

// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_properties
static EVENT_PROPS: LazyLock<Vec<u64>> = LazyLock::new(|| {
    let session_name = &*SESSION_NAME;
    let event_trace_props_size = size_of::<EVENT_TRACE_PROPERTIES>();
    let props_size = event_trace_props_size + session_name.len() * 2 + 2;
    // log file name is empty, so minimum size is 2 bytes

    // let mut buf = vec![0u8; properties_size];
    // let props = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES; // may not aligned properly

    let required_size = props_size.div_ceil(align_of::<EVENT_TRACE_PROPERTIES>());
    let mut buf = vec![0u64; required_size];

    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_properties
    let props = unsafe { &mut *(buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    props.Wnode.BufferSize = props_size as u32;
    props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    props.Wnode.ClientContext = 1; // QPC clock resolution
    props.BufferSize = 1536;
    props.MinimumBuffers = 96;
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
    let old = unsafe { &mut *(EVENT_PROPS.as_ptr() as *mut EVENT_TRACE_PROPERTIES) }; // static to mut UB? idc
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
pub fn configure(handler: CONTROLTRACE_HANDLE, pmcs: &[PmcSource]) -> Result<()> {
    // attach the PMC counters to cswtich events associated with thread only
    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-classic_event_id
    let ev = [CLASSIC_EVENT_ID {
        EventGuid: THREAD,
        Type: 36,
        Reserved: [0; 7],
    }];
    // put the PMC counter IDs into the session
    // so that the kernel knows which counters to sample
    let ids: Vec<u32> = pmcs.iter().map(|c| c.id).collect();
    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-tracesetinformation
    unsafe {
        TraceSetInformation(
            handler,
            TracePmcCounterListInfo,
            ids.as_ptr().cast(),
            (ids.len() * 4) as u32,
        )
        .ok()?;
        TraceSetInformation(
            handler,
            TracePmcEventListInfo,
            ev.as_ptr().cast(),
            size_of_val(&ev) as u32,
        )
        .ok()?;
    }

    Ok(())
}

#[inline]
pub fn consume(
    state: *mut PMCState,
    event_callback: unsafe extern "system" fn(*mut EVENT_RECORD),
) -> Result<JoinHandle<()>> {
    let state_addr = state as usize;
    let session_name = &*SESSION_NAME; // can't get mut ref to static
    let mut session_name = session_name.clone(); // move into thread
    let (tx, rx) = std::sync::mpsc::channel::<Result<()>>();

    // set up a blocking thread to receive events from the kernel
    let worker = std::thread::spawn(move || unsafe {
        let mut log = EVENT_TRACE_LOGFILEW {
            LoggerName: PWSTR(session_name.as_mut_ptr()),
            Context: state_addr as *mut core::ffi::c_void,
            ..Default::default()
        };
        log.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        log.Anonymous2.EventRecordCallback = Some(event_callback);

        let handler = OpenTraceW(&mut log);
        if handler.Value == u64::MAX {
            tx.send(Err(anyhow!("failed to OpenTraceW")))
                .expect("failed to send error from consumer thread");
            return;
        }
        tx.send(Ok(()))
            .expect("failed to send success from consumer thread");

        // receive events until the session stops
        let _ = ProcessTrace(&[handler], None, None);
        let _ = CloseTrace(handler);
    });

    // wait for "start" or an error
    rx.recv()??;
    Ok(worker)
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct SessionDropGuard(pub CONTROLTRACE_HANDLE);

impl Drop for SessionDropGuard {
    fn drop(&mut self) {
        let _ = stop(self.0);
    }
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
pub struct PMCState {
    target_pid: Option<u32>,              // pid of the process launched
    target_tids: HashSet<u32>, // tids of threads belonging/contributing to the process launched
    prev_reading: HashMap<u16, Vec<u64>>, // per CPU counter readings from the last context switch, per PMC
    total_readings: Vec<u64>,             // total readings to our process, per PMC
}

impl Default for PMCState {
    fn default() -> Self {
        let n = std::thread::available_parallelism()
            .map(|n| n.get())
            .expect("failed to get number of CPUs");
        Self {
            target_pid: None,
            target_tids: HashSet::with_capacity(n),
            prev_reading: HashMap::with_capacity(n),
            total_readings: vec![0u64; PMCS_LABEL.len()],
        }
    }
}

#[inline]
pub fn finalize(
    state: PMCState,
    pmcs: Vec<PmcSource>,
    target_pid: u32,
) -> Result<Vec<(String, u64)>> {
    if state.target_pid.is_none() || state.target_pid != Some(target_pid) {
        return Err(anyhow!("target process did not start or was not detected"));
    }
    if state.target_tids.is_empty() {
        return Err(anyhow!("no threads contributed to the target process"));
    }

    // dbg!(state.target_tids.len());
    // dbg!(state.prev_reading.len());

    Ok(pmcs
        .iter() // order of PMCs is preserved from the order in which they were requested
        .enumerate()
        .map(|(i, c)| (c.label.to_string(), state.total_readings[i]))
        .collect())
}

// https://learn.microsoft.com/en-us/windows/win32/etw/process-v2-typegroup1
#[inline(always)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    unsafe {
        let r = &*rec;
        let state = &mut *(r.UserContext as *mut PMCState);

        let class = r.EventHeader.ProviderId; // PROCESS or THREAD
        let opcode = r.EventHeader.EventDescriptor.Opcode; // what operation is happening (start, end, etc.)
        let data = r.UserData as *const u8;
        // TODO: offsets parsing is x64 only
        let read_u32 = |offset: usize| (data.add(offset) as *const u32).read_unaligned();

        if class == PROCESS && opcode == 1 {
            // TODO: this is bit hacky
            // process start: is it the exe WE launched?
            let (pid, parent_pid) = (read_u32(8), read_u32(12));
            // if the parent process is us,
            // then this is the process we launched and want to monitor
            if parent_pid == std::process::id() {
                state.target_pid = Some(pid);
            }
        } else if class == THREAD && opcode == 1 {
            // thread start: does it belong to our exe?
            let (pid, tid) = (read_u32(0), read_u32(4));
            // if the thread belongs to our target process,
            // add it to the set of threads we care about
            if state.target_pid == Some(pid) {
                state.target_tids.insert(tid);
            } else {
                state.target_tids.remove(&tid); // ID got recycled by another process
            }
            // opcode=32 means cswitch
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
                    for (k, v) in prev.iter_mut().enumerate().take(n) {
                        *v = now(k);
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
