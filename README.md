**ember** - minimal x64 windows profiler via ETW logging system and Win32 API ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

Usage:

```terminaloutput
> ember help
ember is a minimal straightforward profiler for x64 Windows
Usage: ember <cmd> [flags...] <target-exe> [target-args...]
Modes:
  stats - collect performance counters and system metrics
  thread - collect thread scheduling events and analyze CPU utilization
  sample <events> - collect stack samples and aggregate them (events = timer/cache-miss/branch-miss

> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\gemm.exe                                   
instruction/cycle: 1.70
branch/instruction: 0.34
llc-miss rate: 17.16%
branch-miss rate: 0.01%
cpu-time: 40.77s (usr: 40.41s, knl: 0.36s)
syscalls: 2215
context switches: 20172
thread migrations: 6427

> sudo ember thread target\x86_64-pc-windows-msvc\release\examples\gemm.exe
clock time: 5.26s 
cpu time: 41.04s 
parallelism: 7.80%
 thread id  migrations  cpu time(s)  cpu util%  run time(s)  wait time(s)        longest wait(s)        start address 
     15948         725       5.1878      98.63       0.0044        0.0230  0.0226 (WrAlertByThreadId)  0x7ff758c217e0 
      2276         625       5.1547      98.00       0.0051        0.0617  0.0617 (WrAlertByThreadId)  0x7ff758c217e0 
     20724         570       5.1426      97.77       0.0058        0.0753  0.0753 (WrAlertByThreadId)  0x7ff758c217e0 
     27632         596       5.1279      97.49       0.0053        0.0902  0.0899 (WrAlertByThreadId)  0x7ff758c217e0 
     31836         562       5.1223      97.38       0.0055        0.0963  0.0960 (WrAlertByThreadId)  0x7ff758c217e0 
     22072         617       5.1187      97.31       0.0053        0.0985  0.0983 (WrAlertByThreadId)  0x7ff758c217e0 
     32892         560       5.0929      96.82       0.0060        0.1272  0.1271 (WrAlertByThreadId)  0x7ff758c217e0 
     32592         553       5.0720      96.42       0.0060        0.1489  0.1488 (WrAlertByThreadId)  0x7ff758c217e0 
      7220          19       0.0254       0.48       0.0008        5.2311  5.2303 (WrAlertByThreadId)  0x7ff758c23efc 
     27004           1       0.0003       0.00       0.0001        5.2540  5.2540 (WrQueue)            0x7ffb63cf4990 
     27508           2       0.0001       0.00       0.0000        5.2539  5.2539 (WrQueue)            0x7ffb63cf4990 
     16388           1       0.0001       0.00       0.0000        5.2541  5.2541 (WrQueue)            0x7ffb63cf4990 

> sudo ember sample timer target\x86_64-pc-windows-msvc\release\examples\gemm.exe
total samples: 41110 (unique: 500)
 samples  samples%  function or module+offset       file:line                      
    6436     15.66  fmaf                            <unavailable>                  
    4317     10.50  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:151 
    3965      9.64  ucrtbase.dll+0x9b960            <unavailable>                  
    1365      3.32  ucrtbase.dll+0x9b969            <unavailable>                  
     919      2.24  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
     910      2.21  ucrtbase.dll+0x9b96e            <unavailable>                  
     892      2.17  ucrtbase.dll+0x9b967            <unavailable>                  
     840      2.04  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:154 
     839      2.04  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
     747      1.82  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
     728      1.77  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:154 
     715      1.74  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:155 
... and 488 more samples

stack samples: 40904 (unique: 30)
 self %  total %  function or module+offset      
   0.01   100.00  ntdll.dll                      
   0.00   100.00  kernel32.dll                   
   0.00    99.93  core::ops::function::FnOnce... 
   0.00    99.93  rayon_core::registry::Worke... 
   0.00    99.93  std::sys::backtrace::__rust... 
   0.00    99.93  std::sys::thread::windows::... 
   0.01    49.97  rayon::iter::plumbing::brid... 
   0.00    49.96  rayon::iter::plumbing::brid... 
  31.70    49.96  gemm::micro_kernel_4x4<true... 
  35.03    49.96  gemm::micro_kernel_4x4<true... 
   0.00    46.86  rayon_core::job::impl$4::ex... 
   0.00    46.82  rayon_core::job::impl$4::ex... 
... and 18 more samples
```

Few caveats?:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only (not that anybody cares).
- target must be not create child processes, otherwise they won't be traced.