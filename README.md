**ember** - minimal windows PMC counter reader via ETW logging system ♨️

[Download](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.exe) | [Checksum](https://pub-58a0d60ceb7847b383828ba0e0be234b.r2.dev/ember.sha256)

```shell
sudo ember target\x86_64-pc-windows-msvc\release\examples\bar.exe

instruction/cycle: 1.93
branch/instruction: 0.08
cpu-time: 0.67s (user: 0.56s, kernel: 0.11s)
llc-miss rate: 64.80%
branch-miss rate: 0.08%

sudo ember target\x86_64-pc-windows-msvc\release\examples\foo.exe

instruction/cycle: 0.07
branch/instruction: 0.22
cpu-time: 11.42s (user: 11.22s, kernel: 0.20s)
llc-miss rate: 82.12%
branch-miss rate: 11.74%
```

Few caveats:

- needs to be run as administrator to access ETW logging system.
- small runs may not be accurate due to ETW logging system overhead.
- PMC counters may not be exposed or differ in name for different CPUs, they are hardcoded anyway.
- events emitted by ETW are parsed as 64-bit offsets, so this code is x64 only.
- target must be not create child processes, otherwise they won't be traced.