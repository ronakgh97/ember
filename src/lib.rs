use anyhow::{Result, anyhow};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
#[allow(unused)]
use windows::Win32::Foundation::{CloseHandle, ERROR_WMI_ALREADY_ENABLED, HANDLE, LUID};
use windows::Win32::Security::*;
use windows::Win32::System::Diagnostics::Debug::{
    IMAGEHLP_LINEW64, SYM_LOAD_FLAGS, SYMBOL_INFO, SYMOPT_CASE_INSENSITIVE, SYMOPT_DEFERRED_LOADS,
    SYMOPT_LOAD_LINES, SYMOPT_UNDNAME, SymCleanup, SymFromAddr, SymGetLineFromAddrW64,
    SymInitializeW, SymLoadModuleExW, SymSetOptions,
};
use windows::Win32::System::Diagnostics::Etw::{
    CLASSIC_EVENT_ID, CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW,
    EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_HEADER_EXT_TYPE_PMC_COUNTERS, EVENT_RECORD,
    EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG, EVENT_TRACE_FLAG_CSWITCH,
    EVENT_TRACE_FLAG_DISPATCHER, EVENT_TRACE_FLAG_IMAGE_LOAD, EVENT_TRACE_FLAG_PROCESS,
    EVENT_TRACE_FLAG_SYSTEMCALL, EVENT_TRACE_FLAG_THREAD, EVENT_TRACE_LOGFILEW,
    EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, EVENT_TRACE_SYSTEM_LOGGER_MODE,
    EnableTraceEx2, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME,
    PROFILE_SOURCE_INFO, ProcessTrace, SYSTEM_PROFILE_KW_GENERAL, SYSTEM_PROFILE_KW_PMC_PROFILE,
    StartTraceW, SystemProfileProviderGuid, TRACE_LEVEL_INFORMATION, TRACE_PROFILE_INTERVAL,
    TracePmcCounterListInfo, TracePmcEventListInfo, TraceProfileSourceConfigInfo,
    TraceProfileSourceListInfo, TraceQueryInformation, TraceSampledProfileIntervalInfo,
    TraceSetInformation, TraceStackTracingInfo, WNODE_FLAG_TRACED_GUID,
};
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{GUID, PCWSTR, PWSTR};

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

// IMPORTANT DOCS BEFORE READING THE CODE!!!
// https://learn.microsoft.com/en-us/windows/win32/etw/system-providers
// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ne-evntrace-trace_query_info_class
// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_properties_v2
// https://gist.github.com/jdu2600/a2b03e4e9cf19282a41ad766388c9856
// https://gist.github.com/pr8x/3ec386865b1d613366faf23bd7b17221
// https://geoffchappellmirror.github.io/studies/windows/win32/advapi32/api/etw/logapi/set.htm
// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-classic_event_id
// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-tracesetinformation
// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-enabletraceex2
// https://www.geoffchappell.com/studies/windows/km/index.htm?ta=10&tx=130,184;162

// event tracing identifiers for process, thread, image load, performance counter and stack tracing events
// https://learn.microsoft.com/en-us/windows/win32/etw/process-v2
const PROCESS: GUID = GUID::from_u128(0x3d6fa8d0_fe05_11d0_9dda_00c04fd7ba7c);
// https://learn.microsoft.com/en-us/windows/win32/etw/thread-v2
const THREAD: GUID = GUID::from_u128(0x3d6fa8d1_fe05_11d0_9dda_00c04fd7ba7c);
// https://learn.microsoft.com/en-us/windows/win32/etw/image-v1
const IMAGE_LOAD: GUID = GUID::from_u128(0x2cb15d1d_5fc1_11d2_abe1_00a0c911f518);
// https://learn.microsoft.com/en-us/windows/win32/etw/perfinfo
const PERF_INFO: GUID = GUID::from_u128(0xce1dbfb4_137e_4da6_87b0_3f59aa102cbc);
// https://learn.microsoft.com/en-us/windows/win32/etw/stackwalk
const STACK_WALK: GUID = GUID::from_u128(0xdef2fe46_7bd6_4b80_bd94_f57fe20d0ce3);
#[allow(unused)]
// https://www.geoffchappell.com/studies/windows/km/ntoskrnl/inc/api/ntwmi/wmi_trace_packet/hookid.htm
const HEAP: GUID = GUID::from_u128(0x222962AB_6180_4B88_A825_346B75F2A24A);

const SESSION_NAME: [u16; 20] = const {
    let bytes = b"EMBER_SESSION_12345\0";
    let mut utf16 = [0u16; 20];
    let mut i = 0;
    while i < 18 {
        utf16[i] = bytes[i] as u16;
        i += 1;
    }
    utf16
};

pub fn stats_flags() -> EVENT_TRACE_FLAG {
    EVENT_TRACE_FLAG_PROCESS
        | EVENT_TRACE_FLAG_THREAD
        | EVENT_TRACE_FLAG_CSWITCH
        | EVENT_TRACE_FLAG_SYSTEMCALL
}

pub fn thread_flags() -> EVENT_TRACE_FLAG {
    EVENT_TRACE_FLAG_PROCESS
        | EVENT_TRACE_FLAG_THREAD
        | EVENT_TRACE_FLAG_CSWITCH
        | EVENT_TRACE_FLAG_DISPATCHER
}

pub fn sample_flags() -> EVENT_TRACE_FLAG {
    // https://learn.microsoft.com/en-us/windows/win32/etw/system-providers
    // https://gist.github.com/pr8x/3ec386865b1d613366faf23bd7b17221
    // timer sampling uses SYSTEM_PROFILE_KW_GENERAL, i.e. EVENT_TRACE_FLAG_PROFILE (opcode 46)
    // pmc sampling has to enable differently using SYSTEM_PROFILE_KW_PMC_PROFILE, i.e. PERF_PMC_PROFILE (opcode 47) via EnableTraceEx2
    // why? it's historical... 😭
    EVENT_TRACE_FLAG_PROCESS | EVENT_TRACE_FLAG_THREAD | EVENT_TRACE_FLAG_IMAGE_LOAD
}

pub fn enable_system_profile_privilege() -> Result<()> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .map_err(|e| anyhow::anyhow!("OpenProcessToken failed: {e}"))?;

        let name: Vec<u16> = "SeSystemProfilePrivilege\0".encode_utf16().collect();
        let mut luid = LUID::default();
        LookupPrivilegeValueW(PCWSTR::null(), PCWSTR::from_raw(name.as_ptr()), &mut luid)
            .map_err(|e| anyhow::anyhow!("LookupPrivilegeValueW failed: {e}"))?;

        let new_state = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        AdjustTokenPrivileges(token, false, Some(&new_state), 0, None, None)
            .map_err(|e| anyhow::anyhow!("AdjustTokenPrivileges failed: {e}"))?;

        CloseHandle(token)?;
    }
    Ok(())
}

#[inline(always)]
// https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_properties
pub fn build_event_props(flags: EVENT_TRACE_FLAG) -> Vec<u64> {
    let session_name = SESSION_NAME;
    let event_struct_size = size_of::<EVENT_TRACE_PROPERTIES>();
    let event_props_size = event_struct_size + session_name.len() * 2 + 2;
    // logfile name is empty, so minimum size is 2 bytes for null terminator

    // let mut buf = vec![0u8; properties_size];
    // let props = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES; // may not aligned properly

    let required_size = event_props_size.div_ceil(align_of::<EVENT_TRACE_PROPERTIES>());
    let mut buf = vec![0u64; required_size];

    let props = unsafe { &mut *(buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    props.Wnode.BufferSize = event_props_size as u32;
    props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    props.Wnode.ClientContext = 1; // QPC clock resolution (later used for timestamps)
    props.BufferSize = 512; // in KB
    props.MinimumBuffers = 108;
    props.MaximumBuffers = 264;
    props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
    props.EnableFlags = flags;
    props.LogFileNameOffset = event_struct_size as u32;
    props.LoggerNameOffset = event_struct_size as u32 + 2;

    buf
}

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
pub fn configure_pmc(h: CONTROLTRACE_HANDLE, pmcs: &[PmcSource]) -> Result<()> {
    // attach the PMC counters to cswtich events associated with thread only
    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-classic_event_id
    let ev = CLASSIC_EVENT_ID {
        EventGuid: THREAD,
        Type: 36, // cswitch event, opcode 36
        Reserved: [0; 7],
    };
    // put the PMC counter IDs into the session
    // so that the kernel knows which counters to sample
    let ids: Vec<u32> = pmcs.iter().map(|c| c.id).collect();
    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-tracesetinformation
    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ne-evntrace-trace_query_info_class
    unsafe {
        TraceSetInformation(
            h,
            // configures the session with a list of system events for which performance
            // monitoring counters configured by `TracePmcCounterListInfo` will be collected.
            TracePmcEventListInfo,
            (&ev as *const CLASSIC_EVENT_ID).cast(),
            size_of::<CLASSIC_EVENT_ID>() as u32,
        )
        .ok()?;
        TraceSetInformation(
            h,
            // configures the session with a list of profiling sources that will be collected
            // when events configured by `TracePmcEventListInfo` are logged to the session.
            TracePmcCounterListInfo,
            ids.as_ptr().cast(),
            (ids.len() * size_of::<u32>()) as u32,
        )
        .ok()?;
    }

    Ok(())
}

#[inline]
pub fn configure_sampling_event(
    h: CONTROLTRACE_HANDLE,
    pmcs: &[PmcSource],
    event: &str,
) -> Result<()> {
    let ev = match event {
        "timer" => {
            let label = "Timer";
            let Some(timer) = pmcs.iter().find(|c| c.label == label) else {
                return Err(anyhow!("pmc source {label} not found"));
            };
            TRACE_PROFILE_INTERVAL {
                Source: timer.id,
                // NOTE: setting this to minimum interval, may cause overhead
                // my Timer's default is 10000, units is 100ns, so 10000 * 100ns = 1ms
                Interval: 10000.clamp(timer.min_interval, timer.max_interval),
            }
        }
        "cache-miss" => {
            let label = "LLCMisses";
            let Some(src) = pmcs.iter().find(|c| c.label == label) else {
                return Err(anyhow!("pmc source {label} not found"));
            };
            TRACE_PROFILE_INTERVAL {
                Source: src.id,
                Interval: 10000.clamp(src.min_interval, src.max_interval),
            }
        }
        "branch-miss" => {
            let label = "BranchMispredictsRetired";
            let Some(src) = pmcs.iter().find(|c| c.label == label) else {
                return Err(anyhow!("pmc source {label} not found"));
            };
            TRACE_PROFILE_INTERVAL {
                Source: src.id,
                Interval: 10000.clamp(src.min_interval, src.max_interval),
            }
        }
        _ => unimplemented!(),
    };

    // this is system-wide settings, so it does not need handle per session
    // https://github.com/microsoft/perfview/blob/main/src/TraceEvent/TraceEventSession.cs
    // https://github.com/microsoft/perfview/blob/main/src/TraceEvent/TraceEventNativeMethods.cs

    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ne-evntrace-trace_query_info_class
    unsafe {
        TraceSetInformation(
            CONTROLTRACE_HANDLE::default(),
            // queries the setting for the sampling profile interval for the supplied source.
            TraceSampledProfileIntervalInfo,
            (&ev as *const TRACE_PROFILE_INTERVAL).cast(),
            size_of::<TRACE_PROFILE_INTERVAL>() as u32,
        )
        .ok()?;

        TraceSetInformation(
            CONTROLTRACE_HANDLE::default(),
            // configures the list of profiling sources that will be collected when the
            // performance monitoring counter profile event fires. The collected counters will
            // be emitted as part of the PERF_PMC_PROFILE event.
            TraceProfileSourceConfigInfo,
            (&ev.Source as *const u32).cast(),
            size_of::<u32>() as u32,
        )
        .ok()?;

        // configure how an ETW event provider logs events to a trace session
        // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-enabletraceex2
        EnableTraceEx2(
            h,
            &SystemProfileProviderGuid,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
            TRACE_LEVEL_INFORMATION as u8,
            if event == "timer" {
                SYSTEM_PROFILE_KW_GENERAL
            } else {
                SYSTEM_PROFILE_KW_PMC_PROFILE
            },
            0,
            0,
            None,
        )
        .ok()?;

        let ev = CLASSIC_EVENT_ID {
            EventGuid: PERF_INFO,
            Type: if event == "timer" {
                46 // sampledprofile
            } else {
                47 // pmccounterprofile
            },
            Reserved: [0; 7],
        };
        TraceSetInformation(
            h,
            // query the setting for call stack tracing for kernel events.
            TraceStackTracingInfo,
            (&ev as *const CLASSIC_EVENT_ID).cast(),
            size_of::<CLASSIC_EVENT_ID>() as u32,
        )
        .ok()?;
    }

    Ok(())
}

pub fn consume(
    ctx: *mut core::ffi::c_void,
    event_callback: unsafe extern "system" fn(*mut EVENT_RECORD),
) -> Result<JoinHandle<()>> {
    let ctx_addr = ctx as usize;
    let mut session_name = SESSION_NAME;

    let result = Arc::new(OnceLock::<Result<()>>::new());
    let thread_result = Arc::clone(&result);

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

        // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-opentracew
        let handler = OpenTraceW(&mut log);
        if handler.Value == u64::MAX {
            thread_result
                .set(Err(anyhow!("failed to OpenTraceW")))
                .expect("failed to set error in consumer thread");
            return;
        }
        thread_result
            .set(Ok(()))
            .expect("failed to set success in consumer thread");

        // receive events until the session stops
        let _ = ProcessTrace(&[handler], None, None);
        let _ = CloseTrace(handler);
    });

    // wait for "start" or an error
    if let Err(err) = result.wait() {
        return Err(anyhow!("{err}"));
    }
    Ok(worker)
}

pub fn stop(h: CONTROLTRACE_HANDLE) -> Result<()> {
    let mut buf = build_event_props(EVENT_TRACE_FLAG(0));
    let props = buf.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();

    // https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-controltracew
    unsafe {
        let _ = ControlTraceW(
            h,
            PCWSTR::null(), // name is already in the event_props buf
            props,
            EVENT_TRACE_CONTROL_STOP,
        );
    }

    // let p = unsafe { &*props };
    // dbg!(p.EventsLost);
    // dbg!(p.LogBuffersLost);
    // dbg!(p.RealTimeBuffersLost);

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

#[derive(Debug, Clone)]
pub struct StatsCtx {
    target_pid: Option<u32>,                // pid of the process launched
    target_tids: FxHashSet<u32>, // tids of threads belonging/contributing to the process launched
    prev_reading: FxHashMap<u16, Vec<u64>>, // per CPU counter readings from the last context switch, per PMC
    total_readings: Vec<u64>,               // total readings to our process, per PMC
    syscalls: u64,
    current_tid_by_cpu: FxHashMap<u16, u32>, // track which thread is currently running on each CPU
    cswitches: u64,
    tmigrations: u64,
    last_cpu_by_tid: FxHashMap<u32, u16>, // track which CPU each thread was last seen on
}

impl Default for StatsCtx {
    fn default() -> Self {
        let n = std::thread::available_parallelism()
            .map(|n| n.get())
            .expect("failed to get number of CPUs");
        Self {
            target_pid: None,
            target_tids: FxHashSet::with_capacity_and_hasher(n, Default::default()),
            prev_reading: FxHashMap::with_capacity_and_hasher(n, Default::default()),
            total_readings: vec![0u64; PMCS_LABEL.len()],
            syscalls: 0,
            current_tid_by_cpu: FxHashMap::with_capacity_and_hasher(n, Default::default()),
            cswitches: 0,
            tmigrations: 0,
            last_cpu_by_tid: FxHashMap::with_capacity_and_hasher(n, Default::default()),
        }
    }
}
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct StatsResult {
    pub cycles: u64,
    pub instructions: u64,
    pub llc_refs: u64,
    pub llc_misses: u64,
    pub branch_instructions: u64,
    pub branch_mispredicts: u64,
    pub syscalls: u64,
    pub cswitches: u64,
    pub tmigrations: u64,
}

impl StatsCtx {
    pub fn finalize(self, target_pid: u32) -> Result<StatsResult> {
        if self.target_pid.is_none() || self.target_pid != Some(target_pid) {
            return Err(anyhow!("target process did not start or was not detected"));
        }
        if self.target_tids.is_empty() {
            return Err(anyhow!("no threads contributed to the target process"));
        }

        // dbg!(state.target_tids.len());
        // dbg!(state.prev_reading.len());

        Ok(StatsResult {
            cycles: self.total_readings[0],
            instructions: self.total_readings[1],
            llc_refs: self.total_readings[2],
            llc_misses: self.total_readings[3],
            branch_instructions: self.total_readings[4],
            branch_mispredicts: self.total_readings[5],
            syscalls: self.syscalls,
            cswitches: self.cswitches,
            tmigrations: self.tmigrations,
        })
    }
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
        // NOTE: offsets parsing is x64 only
        let read_u32 = |offset: usize| (data.add(offset) as *const u32).read_unaligned();

        if class == PROCESS && opcode == 1 {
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
                ctx.target_tids.remove(&tid); // TID got recycled by another process
            }
            // on_cswitch_event, where class=THREAD and opcode=36,
            // Attribute the CPU's counters to the outgoing thread
            // Add the per-CPU delta only when that TID is confirmed to belong to the target

            // every cswitch event advances the per-CPU snapshot, even for unrelated threads,
            // https://learn.microsoft.com/en-us/windows/win32/etw/thread-v2
        } else if class == THREAD && opcode == 36 {
            // new thread is at 0, old thread at 4
            let incoming_tid = read_u32(0);
            let outgoing_tid = read_u32(4);
            // https://learn.microsoft.com/en-us/Windows/Win32/etw/cswitch

            let n = ctx.total_readings.len();
            let cpu = r.BufferContext.Anonymous.ProcessorIndex;
            // track which thread is now running on this CPU
            ctx.current_tid_by_cpu.insert(cpu, incoming_tid);

            // count cswitches involving target threads
            if ctx.target_tids.contains(&incoming_tid) || ctx.target_tids.contains(&outgoing_tid) {
                ctx.cswitches += 1;
            }

            // target thread landed on a different CPU than last time
            if ctx.target_tids.contains(&incoming_tid)
                && let Some(prev_cpu) = ctx.last_cpu_by_tid.insert(incoming_tid, cpu)
                && prev_cpu != cpu
            {
                ctx.tmigrations += 1;
            }

            for i in 0..r.ExtendedDataCount as usize {
                let item = &*r.ExtendedData.add(i);
                if item.ExtType as u32 != EVENT_HEADER_EXT_TYPE_PMC_COUNTERS {
                    continue; // not a PMC event, ignore
                }
                if (item.DataSize as usize) < n * size_of::<u64>() {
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
                    // expect a little miss of events at the very beginning of the process, but that's ok
                    None => {
                        ctx.prev_reading.insert(cpu, (0..n).map(now).collect());
                    }
                }
            }
        }
        // https://learn.microsoft.com/en-us/windows/win32/etw/syscallenter
        // https://learn.microsoft.com/en-us/windows/win32/etw/syscallexit
        // SysCallEnter (51) / SysCallExit (52) from the PerfInfo kernel provider,
        else if class == PERF_INFO && opcode == 51 {
            // SysCallEnter carries no usable pid/tid (header ids are 0xFFFFFFFF),
            // so attribute it to whichever thread is current on this CPU,
            // collected from on_cswitch_events
            let cpu = r.BufferContext.Anonymous.ProcessorIndex;
            if let Some(tid) = ctx.current_tid_by_cpu.get(&cpu)
                && ctx.target_tids.contains(tid)
            {
                ctx.syscalls += 1;
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ThreadCtx {
    target_pid: Option<u32>,
    target_tids: FxHashSet<u32>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
    event_records: Vec<ThreadEvent>,
    ready_events: u64,
}

impl Default for ThreadCtx {
    fn default() -> Self {
        let n = std::thread::available_parallelism()
            .map(|n| n.get())
            .expect("failed to get number of CPUs");
        Self {
            target_pid: None,
            target_tids: FxHashSet::with_capacity_and_hasher(n, Default::default()),
            start_ts: None,
            end_ts: None,
            event_records: Vec::with_capacity(11648),
            ready_events: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
enum ThreadEvent {
    // thread started
    Start { ts: i64, tid: u32, addr: u64 }, // TODO: use start_addr for symbol resolution later (need imageload event also)
    // thread ended
    End { ts: i64, tid: u32 },
    // tid was made runnable (woken up i.e. made runnable and is waiting for CPU)
    Ready { ts: i64, tid: u32 },
    // tid old stopped running on cpu and new tid started running there
    // new_target/old_target frozen at capture time, and checked again later
    // to see that event if is relevant to our target process
    Switch { ts: i64, cpu: u16, new: u32, old: u32, old_state: u8, old_reason: u8, new_target: bool, old_target: bool },
}

impl ThreadEvent {
    #[inline]
    fn timestamp(&self) -> i64 {
        match self {
            ThreadEvent::Ready { ts, .. }
            | ThreadEvent::Switch { ts, .. }
            | ThreadEvent::Start { ts, .. }
            | ThreadEvent::End { ts, .. } => *ts,
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[rustfmt::skip]
// https://learn.microsoft.com/en-us/dotnet/api/system.diagnostics.threadstate?view=net-10.0
enum ThreadState {
    Initialized = 0, Ready = 1,
    Running = 2, Standby = 3,
    Terminated = 4, Waiting = 5,
    Transition = 6, DeferredReady = 7
}

impl ThreadState {
    #[inline]
    #[rustfmt::skip]
    fn from_u8(state: u8) -> Option<ThreadState> {
        match state {
            0 => Some(ThreadState::Initialized), 1 => Some(ThreadState::Ready),
            2 => Some(ThreadState::Running), 3 => Some(ThreadState::Standby),
            4 => Some(ThreadState::Terminated), 5 => Some(ThreadState::Waiting),
            6 => Some(ThreadState::Transition), 7 => Some(ThreadState::DeferredReady),
            _ => None,
        }
    }
}

// https://ntdoc.m417z.com/kwait_reason
#[rustfmt::skip]
pub const WAIT_REASONS: [&str; 44] = [
    "Executive", "FreePage", "PageIn", "PoolAllocation", "DelayExecution", "Suspended",
    "UserRequest", "WrExecutive", "WrFreePage", "WrPageIn", "WrPoolAllocation",
    "WrDelayExecution", "WrSuspended", "WrUserRequest", "WrEventPair", "WrQueue",
    "WrLpcReceive", "WrLpcReply", "WrVirtualMemory", "WrPageOut", "WrRendezvous",
    "WrKeyedEvent", "WrTerminated", "WrProcessInSwap", "WrCpuRateControl", "WrCalloutStack",
    "WrKernel", "WrResource", "WrPushLock", "WrMutex", "WrQuantumEnd", "WrDispatchInt",
    "WrPreempted", "WrYieldExecution", "WrFastMutex", "WrGuardedMutex", "WrRundown",
    "WrAlertByThreadId", "WrDeferredPreempt", "WrPhysicalFault", "WrIoRing",
    "WrMdlCache", "WrRcu", "MaximumWaitReason"
];
#[inline(always)]
pub fn wait_reason(idx: usize) -> String {
    match WAIT_REASONS.get(idx) {
        Some(name) => name.to_string(),
        None => format!("Unknown({idx})"),
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ThreadStats {
    pub tid: u32,
    pub born: i64,       // thread start timestamp (process start if event was missed)
    pub kill: i64,       // thread end timestamp (process end if event was missed)
    pub start_addr: u64, // addr where the thread started executing
    pub on_cpu_for: i64, // total time spent running on CPU
    pub ready: i64,      // total time spent in ready state (woken up but not scheduled yet)
    pub wait_reasons: [i64; WAIT_REASONS.len()], // total time spent waiting for each reason with idx slot
    pub switch_ins: u64, // number of times the thread was scheduled to run on CPU
    pub migrations: u64, // number of times the thread run on different CPU than the last time
    // running current state of the thread
    state: ThreadState,
    state_since: i64,
    state_reason: u8, // meaningful only when state is Waiting, otherwise ignored
    last_cpu_run_on: Option<u16>, // last CPU where the thread run on, used for credit time spent on CPU to the right CPU
}

impl ThreadStats {
    #[rustfmt::skip]
    fn new(tid: u32, born: i64) -> Self {
        Self { tid, born, kill: born, start_addr: 0, on_cpu_for: 0, ready: 0,
            wait_reasons: [0; WAIT_REASONS.len()], switch_ins: 0, migrations: 0,
            state: ThreadState::Initialized, state_since: born, state_reason: 0, last_cpu_run_on: None,
        }
    }
    // for change of state, we need to record the timestamp when the state changed
    #[inline]
    fn set_state(&mut self, ts: i64, state: ThreadState) {
        self.state = state;
        self.state_since = ts;
    }
    // credit the time spent in the previous state to the appropriate counter
    #[inline]
    fn consume_state(&mut self, ts: i64, cpu_busy: &mut FxHashMap<u16, i64>) {
        let delta = ts - self.state_since;
        match self.state {
            ThreadState::Initialized => {}
            ThreadState::Ready => {
                self.ready += delta;
            }
            ThreadState::Running => {
                self.on_cpu_for += delta;
                // credit the time spent on CPU to the right CPU,
                // if we know which CPU it was
                if let Some(c) = self.last_cpu_run_on {
                    *cpu_busy.entry(c).or_default() += delta;
                }
            }
            ThreadState::Standby => {}
            ThreadState::Terminated => {}
            ThreadState::Waiting => {
                if let Some(reason) = self.wait_reasons.get_mut(self.state_reason as usize) {
                    *reason += delta;
                }
            }
            ThreadState::Transition => {}
            ThreadState::DeferredReady => {}
        }
    }
    pub fn waiting(&self) -> i64 {
        self.wait_reasons.iter().sum()
    }
    pub fn lifetime(&self) -> i64 {
        self.kill - self.born
    }
    pub fn time_unaccounted(&self) -> i64 {
        self.lifetime() - self.on_cpu_for - self.ready - self.waiting()
    }
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct ThreadResult {
    pub freq: i64, // QPC frequency, for converting ticks to seconds from QueryPerformanceCounter
    pub wall_time: i64,
    pub cpu_busy: FxHashMap<u16, i64>, // total time spent running threads on each CPU
    pub threads_stats: Vec<ThreadStats>,
    pub woke_without_ready: u64,
    pub inconsistent_events: u64,
}

impl ThreadCtx {
    pub fn finalize(mut self, target_pid: u32) -> Result<ThreadResult> {
        if self.target_pid != Some(target_pid) {
            return Err(anyhow!("target process did not start or was not detected"));
        }

        let mut freq = 0i64;
        unsafe { QueryPerformanceFrequency(&mut freq)? };

        // events arrival order is not guaranteed, so we need to sort them by timestamp
        self.event_records.sort_by_key(|r| r.timestamp());
        let (start_ts, end_ts) = if let (Some(last), Some(first)) =
            (self.event_records.last(), self.event_records.first())
        {
            let s_ts = first.timestamp();
            let e_ts = last.timestamp();
            let starts_ts = self.start_ts.unwrap_or(s_ts);
            let ends_ts = self.end_ts.map_or(e_ts, |et| et.max(e_ts)); // account for the case where the process ended
            // before we captured the last event, maybe in case of last thread switching, nothing critically important here
            (starts_ts, ends_ts)
        } else {
            return Err(anyhow!("no thread events were captured"));
        };
        let wall_time = end_ts - start_ts;

        // replay & aggregate the events
        let mut live_threads: FxHashMap<u32, ThreadStats> = FxHashMap::default();
        let mut finished_threads: Vec<ThreadStats> = Vec::default(); // ended threads, kept separate so a recycled tid starts fresh
        let mut cpu_busy: FxHashMap<u16, i64> = FxHashMap::default();
        let (mut woke_without_ready, mut inconsistent_events) = (0u64, 0u64);

        for rec in self.event_records {
            match rec {
                ThreadEvent::Start { ts, tid, addr } => {
                    if let Some(mut prev) = live_threads.remove(&tid) {
                        // tid reused with no end event captured for the previous thread
                        prev.consume_state(ts, &mut cpu_busy);
                        if prev.kill <= prev.born {
                            prev.kill = ts;
                        }
                        finished_threads.push(prev);
                    }
                    let mut t = ThreadStats::new(tid, ts); // real born
                    t.start_addr = addr;
                    t.set_state(ts, ThreadState::Ready); // created = runnable
                    live_threads.insert(tid, t);
                }
                ThreadEvent::End { ts, tid } => {
                    if let Some(mut t) = live_threads.remove(&tid) {
                        t.consume_state(ts, &mut cpu_busy);
                        t.kill = ts; // real kill
                        t.set_state(ts, ThreadState::Terminated);
                        finished_threads.push(t);
                    }
                }
                ThreadEvent::Ready { ts, tid } => {
                    let t = live_threads
                        .entry(tid)
                        .or_insert_with(|| ThreadStats::new(tid, ts));
                    match t.state {
                        ThreadState::Waiting => {
                            t.consume_state(ts, &mut cpu_busy); // the wait ends when it is woken
                            t.set_state(ts, ThreadState::Ready);
                        }
                        ThreadState::Initialized => t.set_state(ts, ThreadState::Ready), // brand-new thread
                        ThreadState::Ready | ThreadState::Terminated => {} // second ready after a stack swap-in
                        _ => inconsistent_events += 1, // it is running or something wrong
                    }
                }
                ThreadEvent::Switch {
                    ts,
                    cpu,
                    new,
                    old,
                    old_state,
                    old_reason,
                    new_target,
                    old_target,
                } => {
                    // the thread that stopped running (the old)
                    if old_target {
                        let t = live_threads
                            .entry(old)
                            .or_insert_with(|| ThreadStats::new(old, ts));
                        if t.state != ThreadState::Running {
                            inconsistent_events += 1; // switched out a thread we never saw switched in
                        }
                        t.consume_state(ts, &mut cpu_busy);

                        // handle the old thread's state after it stopped running
                        match ThreadState::from_u8(old_state) {
                            Some(ThreadState::Waiting | ThreadState::Transition) => {
                                t.state_reason = old_reason;
                                t.set_state(ts, ThreadState::Waiting);
                            }
                            // still runnable (preempted or quantum ended ...)
                            Some(
                                ThreadState::Ready
                                | ThreadState::Running
                                | ThreadState::Standby
                                | ThreadState::DeferredReady,
                            ) => t.set_state(ts, ThreadState::Ready),
                            Some(ThreadState::Terminated) => {
                                t.kill = ts;
                                t.set_state(ts, ThreadState::Terminated);
                            }
                            Some(ThreadState::Initialized) | None => {
                                inconsistent_events += 1;
                                t.set_state(ts, ThreadState::Initialized);
                            }
                        }
                    }
                    // the thread that started running (the new)
                    if new_target {
                        let t = live_threads
                            .entry(new)
                            .or_insert_with(|| ThreadStats::new(new, ts));
                        match t.state {
                            ThreadState::Waiting => woke_without_ready += 1, // no ReadyThread captured
                            ThreadState::Running => inconsistent_events += 1, // shouldn't be running
                            _ => {}
                        }
                        t.consume_state(ts, &mut cpu_busy);
                        t.switch_ins += 1;
                        if let Some(prev) = t.last_cpu_run_on
                            && prev != cpu
                        {
                            t.migrations += 1;
                        }
                        t.last_cpu_run_on = Some(cpu);
                        t.set_state(ts, ThreadState::Running);
                    }
                }
            }
        }

        // threads still alive at the end, credit the time since their last event
        let mut threads_stats: Vec<ThreadStats> =
            Vec::with_capacity(finished_threads.len() + live_threads.len());
        threads_stats.extend(finished_threads);
        for (_, mut t) in live_threads {
            t.consume_state(end_ts, &mut cpu_busy);
            if t.state != ThreadState::Terminated {
                t.kill = end_ts;
            }
            threads_stats.push(t);
        }
        threads_stats.sort_by(|a, b| b.on_cpu_for.cmp(&a.on_cpu_for).then(a.tid.cmp(&b.tid)));

        // dbg!(stats.ready_events);
        // dbg!(stats.inconsistent_events);
        // dbg!(stats.inconsistent_events);

        Ok(ThreadResult {
            freq,
            wall_time,
            cpu_busy,
            threads_stats,
            woke_without_ready,
            inconsistent_events,
        })
    }
}

#[inline(always)]
#[allow(clippy::missing_safety_doc)]
pub unsafe extern "system" fn on_thread_event(rec: *mut EVENT_RECORD) {
    unsafe {
        let r = &*rec;
        let ctx = &mut *(r.UserContext as *mut ThreadCtx);
        let class = r.EventHeader.ProviderId;
        let opcode = r.EventHeader.EventDescriptor.Opcode;
        let ts = r.EventHeader.TimeStamp; // QPC ticks, because ClientContext = 1
        let len = r.UserDataLength as usize;
        let data = r.UserData as *const u8;
        let u32_at = |o: usize| (data.add(o) as *const u32).read_unaligned();
        let u64_at = |o: usize| (data.add(o) as *const u64).read_unaligned();
        let u8_at = |o: usize| data.add(o).read();

        // NOTE: kernel sends four events, which are captured
        // start/end thread: thread was created / terminated (born/kill)
        // cswitch: at T time on C CPU, thread A stopped running and thread B started running
        // readythread: at T time, thread A was woken up

        if class == PROCESS && opcode == 1 && len >= 16 {
            // process start
            let (pid, parent) = (u32_at(8), u32_at(12));
            if parent == std::process::id() {
                ctx.target_pid = Some(pid);
                ctx.start_ts = Some(ts);
            }
        } else if class == PROCESS && opcode == 2 && len >= 16 {
            // process end
            if ctx.target_pid == Some(u32_at(8)) {
                ctx.end_ts = Some(ts);
            }
        } else if class == THREAD && opcode == 1 && len >= 56 {
            // thread start: pid@0, tid@4, Win32StartAddr@48
            let (pid, tid) = (u32_at(0), u32_at(4));
            let addr = u64_at(48);
            if ctx.target_pid == Some(pid) {
                ctx.target_tids.insert(tid);
                ctx.event_records.push(ThreadEvent::Start { ts, tid, addr });
            } else {
                ctx.target_tids.remove(&tid); // tid recycled by another process
            }
        } else if class == THREAD && opcode == 2 && len >= 8 {
            // thread end: same payload layout as start (pid@0, tid@4)
            let (pid, tid) = (u32_at(0), u32_at(4));
            if ctx.target_pid == Some(pid) {
                ctx.event_records.push(ThreadEvent::End { ts, tid });
                ctx.target_tids.remove(&tid);
            }
        } else if class == THREAD && opcode == 36 && len >= 16 {
            // CSwitch: new tid @0, old tid @4, old wait reason @12, old state @14
            let (new, old) = (u32_at(0), u32_at(4));
            let (old_reason, old_state) = (u8_at(12), u8_at(14));
            let (new_target, old_target) = (
                ctx.target_tids.contains(&new),
                ctx.target_tids.contains(&old),
            );
            // check if either the new or old thread is a target thread,
            // and if so, record the switch event
            if new_target || old_target {
                ctx.event_records.push(ThreadEvent::Switch {
                    ts,
                    cpu: r.BufferContext.Anonymous.ProcessorIndex,
                    new,
                    old,
                    old_reason,
                    old_state,
                    new_target,
                    old_target,
                });
            }
            // https://learn.microsoft.com/en-ie/windows/win32/etw/readythread
        } else if class == THREAD && opcode == 50 && len >= 4 {
            // ReadyThread: the thread being woken up, and is waiting for CPU to run
            let tid = u32_at(0);
            if ctx.target_tids.contains(&tid) {
                ctx.ready_events += 1;
                ctx.event_records.push(ThreadEvent::Ready { ts, tid });
            }
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct SampleCtx {
    target_pid: Option<u32>,
    target_tids: FxHashSet<u32>,
    hits: u64,                               // all hits to our process
    bad_hits: u64,                           // number of malformed events received
    total_hits: u64,                         // all hits to all processes
    images: Vec<Image>,                      // loaded images in the system
    addr_hits_map: FxHashMap<u64, u64>,      // instruction address -> hits map
    stackwalk_map: FxHashMap<Vec<u64>, u64>, // stackwalk (leaf order) -> hits map
}

impl Default for SampleCtx {
    fn default() -> Self {
        let n = std::thread::available_parallelism()
            .map(|n| n.get())
            .expect("failed to get number of CPUs");

        Self {
            target_pid: None,
            target_tids: FxHashSet::with_capacity_and_hasher(n, Default::default()),
            hits: 0,
            bad_hits: 0,
            total_hits: 0,
            images: Vec::with_capacity(11648),
            addr_hits_map: FxHashMap::with_capacity_and_hasher(11648, Default::default()),
            stackwalk_map: FxHashMap::with_capacity_and_hasher(11648, Default::default()),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct Image {
    pid: u32,
    base: u64,
    size: u64,
    name: String,
}
impl Image {
    #[inline(always)]
    pub fn short_name(&self) -> &str {
        match self.name.rsplit('\\').next() {
            Some(name) => name,
            None => self.name.as_str(),
        }
    }
    #[inline(always)]
    pub fn base_addr(&self) -> u64 {
        self.base
    }
    #[inline(always)]
    pub fn size_bytes(&self) -> u64 {
        self.size
    }
}

pub struct SampleResult {
    pub hits: u64,
    pub bad_hits: u64,
    pub total_hits: u64,
    pub target_images: Vec<Image>, // images loaded in the target process (sorted by base addr)
    pub modules_info: Vec<(String, u64, u64)>, // modules, offset, hits
    stackwalk_map: FxHashMap<Vec<u64>, u64>, // from SampleCtx, for symbols, flamegraph and etc
}

#[inline(always)]
fn find_module(ip: u64, target_images: &[Image]) -> Option<(&str, u64)> {
    let idx = target_images // must be sorted by base address
        .binary_search_by(|img| {
            if img.base + img.size <= ip {
                std::cmp::Ordering::Less
            } else if img.base > ip {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .ok()?;

    let modules = target_images.get(idx)?;
    // find the starting address offset (base < abs address < base + size)
    Some((modules.short_name(), ip - modules.base))
}

impl SampleResult {
    // NOTE: keeping stack_sample aggregation logic lib.rs side,
    // otherwise, matching same semantics like addr_sample aggregation would
    // create redundant and worsen maintainability.
    pub fn aggregate_stacksamples(
        &self,
        target_name: &str,
        mut sym: Option<&mut Symbolizer>,
        // (func_name/module+offset, total_hits, self_hits)
    ) -> Vec<(String, u64, u64)> {
        // find modules and symbolize functions for each instruction pointer in the stack trace
        let mut func_samples: FxHashMap<String, (u64, u64)> =
            FxHashMap::with_capacity_and_hasher(self.stackwalk_map.len(), Default::default());
        // collect the unique function names in the order they appear
        let mut func_dedup: FxHashSet<String> =
            FxHashSet::with_capacity_and_hasher(self.stackwalk_map.len(), Default::default());

        // iterate over each unique stack trace and its hit count
        for (frames, hits) in &self.stackwalk_map {
            if frames.is_empty() {
                continue;
            }
            func_dedup.clear();

            // resolve once per stack, frames are leaf first as stored
            // NOTE: this is not the same as the order of function calls,
            // but it's the order of stack unwinding
            for (i, &ip) in frames.iter().enumerate() {
                let name = if ip >= 0xFFFF_8000_0000_0000 {
                    "<kernel>".to_string()
                } else if let Some((module, _offset)) = find_module(ip, &self.target_images) {
                    if module.eq_ignore_ascii_case(target_name)
                        && let Some(s) = sym.as_deref_mut()
                        && let Ok((Some(func), _)) = s.lookup(ip)
                    {
                        func
                    } else {
                        // format!("{module}+{offset:#x}")
                        // aggregate by module per, not per module per offset
                        module.to_string()
                    }
                } else {
                    "<unknown>".to_string()
                };
                // same function can appear twice in one stack in case of recursion
                if !func_dedup.insert(name.clone()) {
                    continue;
                }
                let s: &mut (u64, u64) = func_samples.entry(name.clone()).or_default();
                s.1 += hits; // total: this function is somewhere in the stack
                if i == 0 {
                    s.0 += hits; // self: the sample was inside this function
                }
            }
        }

        // NOTE: stack trace can be different per sample,
        // so we can't aggregate to one single linear order

        let mut samples: Vec<(String, u64, u64)> = func_samples
            .into_iter()
            .map(|(func, (self_hits, total_hits))| (func, total_hits, self_hits))
            .collect();
        // sort by total hits descending, then by function name ascending
        samples.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        samples
    }

    // TODO; implement flamegraph generation
}

impl SampleCtx {
    pub fn finalize(self, target_pid: u32) -> Result<SampleResult> {
        if self.target_pid.is_none() || self.target_pid != Some(target_pid) {
            return Err(anyhow!("target process did not start or was not detected"));
        }
        if self.target_tids.is_empty() {
            return Err(anyhow!("no threads contributed to the target process"));
        }

        // filter non-target images
        let mut target_images: Vec<Image> = self
            .images
            .into_iter()
            .filter(|img| img.pid == target_pid)
            .collect();
        target_images.sort_unstable_by_key(|a| a.base);

        let mut modules_offsets: FxHashMap<(String, u64), u64> =
            FxHashMap::with_capacity_and_hasher(self.addr_hits_map.len(), Default::default());

        // find the module and offset for each instruction address,
        // and aggregate hits by module and by site
        for (&ip, &hits) in self.addr_hits_map.iter() {
            let (module, offset) = match find_module(ip, &target_images) {
                Some((i, offset)) => (i, offset), // find the starting address offset
                // 0xFFFF_8000_0000_0000 is the kernel base address on x64,
                // so anything above that is a kernel address
                None if ip >= 0xFFFF_8000_0000_0000 => ("<kernel>", ip),
                None => ("<unknown>", ip),
            };

            *modules_offsets
                .entry((module.to_string(), offset))
                .or_default() += hits;
        }

        let mut modules_info: Vec<(String, u64, u64)> = modules_offsets
            .into_iter()
            .map(|((module, offset), hits)| (module, offset, hits))
            .collect();
        modules_info.sort_unstable_by(|a, b| {
            b.2.cmp(&a.2) // hits descending
                .then_with(|| a.0.cmp(&b.0)) // name ascending
                .then_with(|| a.1.cmp(&b.1)) // offset ascending
        });

        Ok(SampleResult {
            hits: self.hits,
            bad_hits: self.bad_hits,
            total_hits: self.total_hits,
            target_images,
            modules_info,
            stackwalk_map: self.stackwalk_map,
        })
    }
}

#[repr(C)]
pub struct Symbolizer {
    h: HANDLE,
    buf: Vec<u64>, // buffer for SYMBOL_INFO struct, must be aligned to 8 bytes
}
type SymbolInfo = (Option<String>, Option<(String, u32)>); // function name, (file name, line number)
impl Symbolizer {
    const MAX_SYM_NAME: usize = 8192; // 8KB
    pub fn new(target_name: &str, target_image: &Image) -> Result<Self> {
        unsafe {
            let mut target_utf16: Vec<u16> = target_name.encode_utf16().collect();
            target_utf16.push(0); // null terminator for C string
            target_utf16.shrink_to_fit();

            // https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symsetoptions
            // set symbol options
            SymSetOptions(
                SYMOPT_DEFERRED_LOADS
                    | SYMOPT_UNDNAME
                    | SYMOPT_LOAD_LINES
                    | SYMOPT_CASE_INSENSITIVE,
            );
            // hprocess should be unique non-zero, not some process handle
            // just an identifier for the symbolizer instance, does not get dereferenced
            let h = HANDLE(std::ptr::dangling_mut::<core::ffi::c_void>());
            SymInitializeW(h, PCWSTR::null(), false)?; // false=allowed exited process

            // load target module into the symbolizer
            // https://learn.microsoft.com/en-us/windows/win32/api/dbghelp/nf-dbghelp-symloadmoduleexw
            let r = SymLoadModuleExW(
                h,                               // handle process
                None,                            // handle module file
                PCWSTR(target_utf16.as_ptr()),   // module file name
                PCWSTR::null(),                  // module name, dbghelp sets it
                target_image.base,               // loaded address of dll
                target_image.size as u32,        // dll bytes size
                None,                            // MODLOAD_DATA, optional
                Some(SYM_LOAD_FLAGS::default()), // flags, optional
            );
            if r == 0 {
                let _ = SymCleanup(h);
                return Err(anyhow!("failed to SymLoadModuleExW"));
            }

            let buf = vec![
                0u64;
                (size_of::<SYMBOL_INFO>() + Self::MAX_SYM_NAME)
                    .div_ceil(align_of::<SYMBOL_INFO>()) // must be aligned to 8 bytes, for SYMBOL_INFO struct
            ];

            Ok(Self { h, buf })
        }
    }
    #[inline(always)]
    pub fn lookup(&mut self, addr: u64) -> Result<SymbolInfo> {
        let (mut func, mut file_line) = (None, None);
        unsafe {
            let syms = self.buf.as_mut_ptr() as *mut SYMBOL_INFO;
            (*syms).SizeOfStruct = size_of::<SYMBOL_INFO>() as u32;
            (*syms).MaxNameLen = Self::MAX_SYM_NAME as u32;
            // (*syms).Address = addr;

            let mut displ = 0u64;
            if SymFromAddr(self.h, addr, Some(&mut displ), syms).is_ok() {
                func = Some(
                    std::ffi::CStr::from_ptr((*syms).Name.as_ptr().cast())
                        .to_string_lossy()
                        .to_string(),
                );
            }

            let mut line = IMAGEHLP_LINEW64 {
                SizeOfStruct: size_of::<IMAGEHLP_LINEW64>() as u32,
                ..Default::default()
            };

            let mut displ_line = 0u32;
            if SymGetLineFromAddrW64(self.h, addr, &mut displ_line, &mut line).is_ok() {
                file_line = Some((line.FileName.to_string()?, line.LineNumber));
            }
        }

        Ok((func, file_line))
    }
}
impl Drop for Symbolizer {
    fn drop(&mut self) {
        unsafe {
            let _ = SymCleanup(self.h);
        }
    }
}

#[inline(always)]
#[allow(clippy::missing_safety_doc)]
// https://learn.microsoft.com/en-us/windows/win32/etw/sampledprofile
pub unsafe extern "system" fn on_sample_event(rec: *mut EVENT_RECORD) {
    unsafe {
        let r = &*rec;
        let ctx = &mut *(r.UserContext as *mut SampleCtx);
        let class = r.EventHeader.ProviderId;
        let opcode = r.EventHeader.EventDescriptor.Opcode;
        let data = r.UserData as *const u8;
        let u32_at = |offset: usize| (data.add(offset) as *const u32).read_unaligned();
        let u64_at = |offset: usize| (data.add(offset) as *const u64).read_unaligned();
        let utf16_at = |data: *const u8, offset: usize, len: usize| -> String {
            let n = len.saturating_sub(offset) / 2;
            let p = data.add(offset) as *const u16;
            // read the UTF-16 units until we hit a null terminator
            let units = (0..n)
                .map(|i| p.add(i).read_unaligned())
                .take_while(|&c| c != 0);

            let mut str = String::with_capacity(n.saturating_mul(3));
            for c in char::decode_utf16(units) {
                str.push(c.unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            str.shrink_to_fit();
            str
        };

        if class == PROCESS && opcode == 1 {
            let (pid, parent_pid) = (u32_at(8), u32_at(12));
            if parent_pid == std::process::id() {
                ctx.target_pid = Some(pid);
            }
        } else if class == THREAD && opcode == 1 {
            let (pid, tid) = (u32_at(0), u32_at(4));
            if ctx.target_pid == Some(pid) {
                ctx.target_tids.insert(tid);
            } else {
                ctx.target_tids.remove(&tid);
            }
        } else if class == PERF_INFO && (opcode == 46 || opcode == 47) {
            // 46: sampledprofile, 47: pmccounterprofile
            // payload: instruction pointer at 0, thread id at 8, selected pmc counter ID at 12 (x64)
            if (r.UserDataLength as usize) < 12 {
                ctx.bad_hits += 1;
                return;
            }
            let (ip, tid) = (u64_at(0), u32_at(8));
            ctx.total_hits += 1;
            if ctx.target_tids.contains(&tid) {
                ctx.hits += 1;
                *ctx.addr_hits_map.entry(ip).or_default() += 1;
            }
            // https://learn.microsoft.com/en-us/windows/win32/etw/image-load
        } else if class == IMAGE_LOAD && opcode == 10 {
            // image load: base@0, size@8, pid@16, utf-16 file name @56 (x64)
            let len = r.UserDataLength as usize;
            if len < 58 {
                ctx.bad_hits += 1;
                return;
            }
            // recording only target image would cause a race condition where the image load event
            // is received before the thread start event, so we record all images and filter later
            ctx.images.push(Image {
                base: u64_at(0),
                size: u64_at(8),
                pid: u32_at(16),
                name: utf16_at(data, 56, len),
            });
        }
        // https://learn.microsoft.com/en-us/windows/win32/etw/stackwalk-event
        else if class == STACK_WALK && opcode == 32 {
            let len = r.UserDataLength as usize;
            // stackwalk event payload: timestamp@0, pid@8, tid@12, frames@16 (x64)
            if len < 24 {
                ctx.bad_hits += 1;
                return;
            }
            let tid = u32_at(12);
            // no of stack frames, each frame is 8 bytes
            let depth = (len - 16) / 8;
            if !ctx.target_tids.contains(&tid) {
                return;
            }
            // frames are leaf-first, so when the sample was taken inside the kernel
            // (e.g. in a syscall) the top frames are kernel addresses and the
            // user frames are below them
            let start = (0..depth).find(|&i| u64_at(16 + i * 8) < 0xFFFF_8000_0000_0000);
            // skip only the leading kernel frames
            // instead of discarding the whole stack
            if let Some(start) = start {
                let frames: Vec<u64> = (start..depth).map(|i| u64_at(16 + i * 8)).collect();
                *ctx.stackwalk_map.entry(frames).or_default() += 1;
            }
        }
    }
}
