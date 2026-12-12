**ember** - minimal x64 windows profiler via ETW logging system and Win32 API ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

Usage:

```shell
sudo ember stats target\x86_64-pc-windows-msvc\release\examples\foo.exe 

instruction/cycle: 0.07
branch/instruction: 0.17
cpus-time: 11.70s (usr: 11.41s, knl: 0.30s)
syscalls: 525
llc-miss rate: 84.52%
branch-miss rate: 16.69%

sudo ember stats target\x86_64-pc-windows-msvc\release\examples\bar.exe

instruction/cycle: 2.09
branch/instruction: 0.07
cpus-time: 0.78s (usr: 0.70s, knl: 0.08s)
syscalls: 518
llc-miss rate: 70.50%
branch-miss rate: 0.05%

sudo ember sample target\x86_64-pc-windows-msvc\release\examples\gemm.exe

total samples: 7939
unique samples: 197

    hits   percent  module+offset                   function                                  file:line                     
    1707    21.50%  gemm.exe+0x17f4                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:127
    1278    16.10%  gemm.exe+0x14276                fmaf                                      <unavailable>                 
     739     9.31%  ucrtbase.dll+0x9b960            <unavailable>                             <unavailable>                 
     371     4.67%  ucrtbase.dll+0x9b967            <unavailable>                             <unavailable>                 
     329     4.14%  ucrtbase.dll+0x9b96e            <unavailable>                             <unavailable>                 
     219     2.76%  gemm.exe+0x1c98                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:131
     213     2.68%  gemm.exe+0x1c01                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:130
     169     2.13%  gemm.exe+0x19ee                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:131
     163     2.05%  gemm.exe+0x1a0c                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:131
     143     1.80%  gemm.exe+0x17b7                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:127
     133     1.68%  gemm.exe+0x1980                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:131
     129     1.62%  gemm.exe+0x19b8                 gemm::micro_kernel_4x4<true,true>         .../ember/examples/gemm.rs:131
... and 185 more samples
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.