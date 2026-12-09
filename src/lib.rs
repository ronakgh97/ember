use anyhow::{Result, anyhow};
use std::collections::{HashMap, HashSet};
use std::thread::JoinHandle;
use windows::Win32::System::Diagnostics::Etw::{
    CLASSIC_EVENT_ID, CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW,
    EVENT_HEADER_EXT_TYPE_PMC_COUNTERS, EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG,
    EVENT_TRACE_FLAG_CSWITCH, EVENT_TRACE_FLAG_PROCESS, EVENT_TRACE_FLAG_PROFILE,
    EVENT_TRACE_FLAG_THREAD, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES,
    EVENT_TRACE_REAL_TIME_MODE, EVENT_TRACE_SYSTEM_LOGGER_MODE, OpenTraceW,
    PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME, PROFILE_SOURCE_INFO,
    ProcessTrace, StartTraceW, TRACE_PROFILE_INTERVAL, TracePmcCounterListInfo,
    TracePmcEventListInfo, TraceProfileSourceListInfo, TraceQueryInformation,
    TraceSampledProfileIntervalInfo, TraceSetInformation, WNODE_FLAG_TRACED_GUID,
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
const PERF_INFO: GUID = GUID::from_u128(0xce1dbfb4_137e_4da6_87b0_3f59aa102cbc);

#[allow(unused)]
const KERNEL_PROVIDER: GUID = GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716);

const SESSION_NAME: [u16; 18] = const {
    let bytes = b"ember_session_123\0";
    let mut utf16 = [0u16; 18];
    let mut i = 0;
    while i < 18 {
        utf16[i] = bytes[i] as u16;
        i += 1;
    }
    utf16
};

pub fn get_stats_flag() -> EVENT_TRACE_FLAG {
    EVENT_TRACE_FLAG_PROCESS | EVENT_TRACE_FLAG_THREAD | EVENT_TRACE_FLAG_CSWITCH
}
pub fn get_sample_flag() -> EVENT_TRACE_FLAG {
    EVENT_TRACE_FLAG_PROCESS | EVENT_TRACE_FLAG_THREAD | EVENT_TRACE_FLAG_PROFILE
}

#[inline]
// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_properties
pub fn build_event_props(flags: EVENT_TRACE_FLAG) -> Vec<u64> {
    let session_name = SESSION_NAME;
    let event_struct_size = size_of::<EVENT_TRACE_PROPERTIES>();
    let event_props_size = event_struct_size + session_name.len() * 2 + 2;
    // log file name is empty, so minimum size is 2 bytes

    // let mut buf = vec![0u8; properties_size];
    // let props = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES; // may not aligned properly

    let required_size = event_props_size.div_ceil(align_of::<EVENT_TRACE_PROPERTIES>());
    let mut buf = vec![0u64; required_size];

    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_properties
    let props = unsafe { &mut *(buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    props.Wnode.BufferSize = event_props_size as u32;
    props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    props.Wnode.ClientContext = 1; // QPC clock resolution
    props.BufferSize = 1536;
    props.MinimumBuffers = 96;
    props.MaximumBuffers = 256;
    props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
    props.EnableFlags = flags;
    props.LogFileNameOffset = event_struct_size as u32;
    props.LoggerNameOffset = event_struct_size as u32 + 2;

    buf
}

#[inline]
pub fn start(flags: EVENT_TRACE_FLAG) -> Result<CONTROLTRACE_HANDLE> {
    // remove a leftover session from a crashed run if any
    let session_name = SESSION_NAME;
    // EVENT_TRACE_PROPERTIES(0) means no flags enabled, used like a placeholder
    let mut old = build_event_props(EVENT_TRACE_FLAG(0));
    unsafe {
        let _ = ControlTraceW(
            CONTROLTRACE_HANDLE::default(),
            PCWSTR(session_name.as_ptr()),
            old.as_mut_ptr().cast(),
            EVENT_TRACE_CONTROL_STOP,
        );
    }
    let mut new = build_event_props(flags);
    let mut h = CONTROLTRACE_HANDLE::default();
    unsafe {
        StartTraceW(
            &mut h,
            PCWSTR(session_name.as_ptr()),
            new.as_mut_ptr().cast(),
        )
        .ok()?
    };
    Ok(h)
}

#[inline]
pub fn configure_pmc(handler: CONTROLTRACE_HANDLE, pmcs: &[PmcSource]) -> Result<()> {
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
            size_of_val(&ids) as u32,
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
pub fn configure_interval(h: CONTROLTRACE_HANDLE, pmcs: &[PmcSource]) -> Result<()> {
    // get timer from available PMCs
    const TIMER_LABEL: &str = "Timer";
    let Some(timer) = pmcs.iter().find(|c| c.label == TIMER_LABEL) else {
        return Err(anyhow!("pmc source '{TIMER_LABEL}' not found"));
    };

    let intvl = [TRACE_PROFILE_INTERVAL {
        Source: timer.id,
        Interval: timer.min_interval, // sample as often as possible
    }];
    unsafe {
        TraceSetInformation(
            h,
            TraceSampledProfileIntervalInfo,
            intvl.as_ptr().cast(),
            size_of_val(&intvl) as u32,
        )
        .ok()?;
    }
    Ok(())
}

#[inline]
pub fn consume(
    ctx: *mut core::ffi::c_void,
    event_callback: unsafe extern "system" fn(*mut EVENT_RECORD),
) -> Result<JoinHandle<()>> {
    let ctx_addr = ctx as usize;
    let mut session_name = SESSION_NAME;
    let (tx, rx) = std::sync::mpsc::channel::<Result<()>>();

    // set up a blocking thread to receive events from the kernel
    let worker = std::thread::spawn(move || unsafe {
        let mut log = EVENT_TRACE_LOGFILEW {
            LoggerName: PWSTR(session_name.as_mut_ptr()),
            Context: ctx_addr as *mut core::ffi::c_void,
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
#[inline]
pub fn stop(h: CONTROLTRACE_HANDLE) -> Result<()> {
    let mut buf = build_event_props(EVENT_TRACE_FLAG(0));
    unsafe {
        let _ = ControlTraceW(
            h,
            PCWSTR::null(), // name is already in the event_props buf
            buf.as_mut_ptr().cast(),
            EVENT_TRACE_CONTROL_STOP,
        );
    }
    Ok(())
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct SessionDropGuard(pub CONTROLTRACE_HANDLE);
impl Drop for SessionDropGuard {
    fn drop(&mut self) {
        let _ = stop(self.0);
    }
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct StatsCtx {
    target_pid: Option<u32>,              // pid of the process launched
    target_tids: HashSet<u32>, // tids of threads belonging/contributing to the process launched
    prev_reading: HashMap<u16, Vec<u64>>, // per CPU counter readings from the last context switch, per PMC
    total_readings: Vec<u64>,             // total readings to our process, per PMC
}

impl Default for StatsCtx {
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
    ctx: StatsCtx,
    pmcs: Vec<PmcSource>,
    target_pid: u32,
) -> Result<Vec<(String, u64)>> {
    if ctx.target_pid.is_none() || ctx.target_pid != Some(target_pid) {
        return Err(anyhow!("target process did not start or was not detected"));
    }
    if ctx.target_tids.is_empty() {
        return Err(anyhow!("no threads contributed to the target process"));
    }

    // dbg!(state.target_tids.len());
    // dbg!(state.prev_reading.len());

    Ok(pmcs
        .iter() // order of PMCs is preserved from the order in which they were requested
        .enumerate()
        .map(|(i, c)| (c.label.to_string(), ctx.total_readings[i]))
        .collect())
}

#[inline(always)]
#[allow(clippy::missing_safety_doc)]
// https://learn.microsoft.com/en-us/windows/win32/etw/process-v2-typegroup1
pub unsafe extern "system" fn on_stats_event(rec: *mut EVENT_RECORD) {
    unsafe {
        let r = &*rec;
        let ctx = &mut *(r.UserContext as *mut StatsCtx);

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
                ctx.target_pid = Some(pid);
            }
        } else if class == THREAD && opcode == 1 {
            // thread start: does it belong to our exe?
            let (pid, tid) = (read_u32(0), read_u32(4));
            // if the thread belongs to our target process,
            // add it to the set of threads we care about
            if ctx.target_pid == Some(pid) {
                ctx.target_tids.insert(tid);
            } else {
                ctx.target_tids.remove(&tid); // ID got recycled by another process
            }
            // opcode=32 means cswitch
        } else if class == THREAD && opcode == 36 {
            let outgoing_tid = read_u32(4); // new thread is at 0, old thread at 4
            on_context_switch(r, ctx, outgoing_tid);
        }
    }
}

#[inline(always)]
// https://learn.microsoft.com/en-us/Windows/Win32/etw/cswitch
unsafe fn on_context_switch(r: &EVENT_RECORD, ctx: &mut StatsCtx, outgoing_tid: u32) {
    unsafe {
        let n = ctx.total_readings.len();
        let cpu = r.BufferContext.Anonymous.ProcessorIndex;

        for i in 0..r.ExtendedDataCount as usize {
            let item = &*r.ExtendedData.add(i);
            if item.ExtType as u32 != EVENT_HEADER_EXT_TYPE_PMC_COUNTERS {
                continue; // not a PMC event, ignore
            }
            if (item.DataSize as usize) < n * 8 {
                continue; // not enough data for all PMCs, ignore this event
            }

            let p = item.DataPtr as *const u64;
            let now = |k: usize| p.add(k).read_unaligned(); // counter k, right now

            match ctx.prev_reading.get_mut(&cpu) {
                // we have a previous reading for this CPU, so we can compute the delta
                Some(prev) => {
                    if ctx.target_tids.contains(&outgoing_tid) {
                        for k in 0..n {
                            ctx.total_readings[k] += now(k).wrapping_sub(prev[k]);
                        }
                    }
                    for (k, v) in prev.iter_mut().enumerate().take(n) {
                        *v = now(k);
                    } // every switch refreshes the snapshot
                }
                // first switch we see on this CPU, so there's nothing to subtract from yet
                None => {
                    ctx.prev_reading.insert(cpu, (0..n).map(now).collect());
                }
            }
        }
    }
}
