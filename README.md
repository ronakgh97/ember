**ember** - minimal x64 windows profiler via ETW logging system and Win32 API ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

Usage:

```terminaloutput
> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\bar.exe  
instruction/cycle: 2.05
branch/instruction: 0.07
cpus-time: 0.77s (usr: 0.69s, knl: 0.08s)
syscalls: 517
llc-miss rate: 66.58%
branch-miss rate: 0.05%

> sudo ember stats target\x86_64-pc-windows-msvc\release\examples\foo.exe
instruction/cycle: 0.06
branch/instruction: 0.17
cpus-time: 11.56s (usr: 11.53s, knl: 0.03s)
syscalls: 526
llc-miss rate: 83.85%
branch-miss rate: 17.52%

> sudo ember sample target\x86_64-pc-windows-msvc\release\examples\gemm.exe              
total samples: 8079
unique samples: 166
    hits   percent  module+offset         function                                  file:line                     
    3630    44.93%  gemm.exe+0x17f4       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:126
    1091    13.50%  gemm.exe+0x142a6      fmaf                                      <unavailable>                 
     276     3.42%  ucrtbase.dll+0x9b960  <unavailable>                             <unavailable>                 
     220     2.72%  ucrtbase.dll+0x9b96e  <unavailable>                             <unavailable>                 
     184     2.28%  ucrtbase.dll+0x9b967  <unavailable>                             <unavailable>                 
     158     1.96%  gemm.exe+0x17b4       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:126
     113     1.40%  gemm.exe+0x1a0c       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:130
     101     1.25%  gemm.exe+0x1c09       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:129
      96     1.19%  gemm.exe+0x16e1       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:117
      86     1.06%  gemm.exe+0x1c98       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:130
      85     1.05%  gemm.exe+0x17ed       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:126
      83     1.03%  gemm.exe+0x1c01       gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:129
... and 154 more samples

stack samples: 7990
unique samples: 13
   self%    total%     function or modules+offset    
   0.00%    100.00%     __scrt_common_main_seh        
   0.03%    100.00%     ntdll.dll                     
   0.00%    100.00%     kernel32.dll                  
   0.00%     99.99%     std::sys::backtrace::__rust_begin_short_backtrace<void (*...
   0.00%     99.99%     gemm::main                    
   0.00%     99.99%     main                          
  76.95%     99.95%     gemm::micro_kernel_4x4<true,true>
   0.00%     99.95%     gemm::gemm_blocked<true,true> 
  13.67%     13.67%     fmaf                          
   9.34%      9.35%     ucrtbase.dll                  
   0.01%      0.01%     msvcrt.dll                    
   0.01%      0.01%     vcruntime140.dll              
... and 1 more samples
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.