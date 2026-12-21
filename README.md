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

sudo ember stats target\x86_64-pc-windows-msvc\release\examples\gemm.exe
instruction/cycle: 1.99
branch/instruction: 0.32
llc-miss rate: 12.81%
branch-miss rate: 0.01%
cpu-time: 16.52s (usr: 16.36s, knl: 0.16s)
syscalls: 523
context switches: 16350
thread migrations: 4295

> sudo ember sample timer target\x86_64-pc-windows-msvc\release\examples\gemm.exe
total samples: 77004 (unique: 872)
 samples  samples%  function or module+offset       file:line                      
   17404     22.60  ucrtbase.dll+0x9b96e            <unavailable>                  
   15615     20.28  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:128 
   12128     15.75  ucrtbase.dll+0x9b967            <unavailable>                  
    2946      3.83  ucrtbase.dll+0x9b969            <unavailable>                  
    2631      3.42  ucrtbase.dll+0x9b960            <unavailable>                  
    2270      2.95  fmaf                            <unavailable>                  
     699      0.91  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:132 
     296      0.38  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:132 
     282      0.37  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:132 
     279      0.36  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:132 
     264      0.34  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:131 
     237      0.31  gemm::micro_kernel_4x4<true...  .../ember/examples/gemm.rs:132 
... and 860 more samples

stack samples: 76399 (unique: 64)
 self %  total %  function or module+offset      
   0.00   100.00  kernel32.dll+0x2dda7           
   0.00   100.00  ntdll.dll+0xc9c6c              
   0.00   100.00  __scrt_common_main_seh         
   0.00    99.99  gemm::main                     
   0.00    99.99  main                           
   0.00    99.99  std::sys::backtrace::__rust... 
   0.01    51.32  gemm::gemm_blocked<true,false> 
  17.52    51.31  gemm::micro_kernel_4x4<true... 
   0.00    48.67  gemm::gemm_blocked<true,true>  
  33.34    48.67  gemm::micro_kernel_4x4<true... 
  22.86    22.86  ucrtbase.dll+0x9b96e           
  15.95    15.95  ucrtbase.dll+0x9b967           
... and 52 more samples
```

Few caveats?:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.