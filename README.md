**ember** - minimal x64 windows profiler via ETW logging system and Win32 API ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

Usage:

```terminaloutput
> ember help
ember is a minimal straightforward profiler for x64 Windows
Usage: ember <cmd> [flags...] <target-exe> [target-args...]
Modes:
  stats - collect performance counters and system metrics
  sample <events> - collect stack samples and aggregate them (events = timer/cache-miss/branch-miss)

> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\gemm.exe       
instruction/cycle: 2.00
branch/instruction: 0.32
cpus-time: 16.11s (usr: 16.06s, knl: 0.05s)
syscalls: 522
llc-miss rate: 8.49%
branch-miss rate: 0.01%

> sudo ember sample timer target\x86_64-pc-windows-msvc\release\examples\gemm.exe
total samples: 16362 (unique: 356)
 samples  percent%   module+offset              function                                  file:line                     
    2094     12.80   gemm.exe+0x15c46           fmaf                                      <unavailable>                 
    1617      9.88   gemm.exe+0x1df6            gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:128
    1580      9.66   ucrtbase.dll+0x9b960       <unavailable>                             <unavailable>                 
     623      3.81   ucrtbase.dll+0x9b967       <unavailable>                             <unavailable>                 
     446      2.73   ucrtbase.dll+0x9b969       <unavailable>                             <unavailable>                 
     398      2.43   ucrtbase.dll+0x9b96e       <unavailable>                             <unavailable>                 
     334      2.04   gemm.exe+0x2da0            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
     276      1.69   gemm.exe+0x2e17            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
     257      1.57   gemm.exe+0x3271            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
     241      1.47   gemm.exe+0x2e40            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:131
     240      1.47   gemm.exe+0x2456            gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:132
     237      1.45   gemm.exe+0x3167            gemm::micro_kernel_4x4<true,false>        .../ember/examples/gemm.rs:132
... and 344 more samples

stack samples: 16228 (unique: 53)
   self%    total%   function or modules+offset    
    0.00     99.99   kernel32.dll+0x2dda7          
    0.00     99.99   ntdll.dll+0xc9c6c             
    0.00     99.98   __scrt_common_main_seh        
    0.01     99.98   gemm::main                    
    0.00     99.98   main                          
    0.00     99.98   std::sys::backtrace::__rust_begin_short_backtrace<void (*...
    0.00     50.50   gemm::gemm_blocked<true,true> 
   36.09     50.50   gemm::micro_kernel_4x4<true,true>
    0.00     49.46   gemm::gemm_blocked<true,false>
   32.17     49.46   gemm::micro_kernel_4x4<true,false>
   12.90     12.90   fmaf                          
    9.75      9.75   ucrtbase.dll+0x9b960          
... and 41 more samples
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.