**ember** - minimal windows PMC counter reader via ETW logging system ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

```shell
sudo ember target\x86_64-pc-windows-msvc\release\examples\foo.exe                 

instruction/cycle: 0.07
branch/instruction: 0.22
cpu-time: 12.06s (usr: 11.98s, knl: 0.08s)
llc-miss rate: 86.68%
branch-miss rate: 11.63%

sudo ember target\x86_64-pc-windows-msvc\release\examples\bar.exe

instruction/cycle: 1.85
branch/instruction: 0.07
cpu-time: 0.69s (usr: 0.61s, knl: 0.08s)
llc-miss rate: 66.47%
branch-miss rate: 0.06%
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.