# Power profile transitions

Run from the repository root with Java and the TLA+ tools jar. The checks
write configs and full traces under `target/tlc/`. They never access sysfs
or D-Bus.

```sh
TLA_JAR=/path/to/tla2tools.jar verification/check.sh
cargo test --locked --workspace --all-features
```

The script requires seven expected counterexamples and two successful
exhaustive searches. An unexpected pass, different invariant failure or
tool failure fails the script. Tested with TLC 2.19.

| Run | Expected result |
| --- | --- |
| Original Battery → Balanced or Performance, successful writes only | Both policies retain 2100 MHz after Turbo returns |
| Original Battery on hybrid policies | Policy 4 gets 2350 MHz instead of 1750 MHz |
| Original Battery on a single CPU | No frequency limit written |
| Original retry | A failed switch can make the next request skip configuration |
| Original notification | The daemon signals a switch before configuration finishes |
| Revised ordering and cache without the Battery retry guard | A partial switch disables Turbo. Retrying halves the reported 2100 MHz to 1050 MHz |
| Revised single policy | All six invariants hold in 554 distinct states |
| Revised hybrid policies | All six invariants hold in 1498 distinct states |

## Scope

Requests run under the daemon mutex. Each idle state accepts any profile,
including the previous one. The initial state is a successful Balanced
configuration. PState models independent success or failure of the global
percentage and Turbo writes. Limits allows any subset of policy writes to
succeed. Commit can fail because of another reported error. A failed
switch leaves partially applied hardware settings and requires another
request to retry. The cached name represents the last successful switch.
Notify covers the daemon switch signal.

The model uses one policy or two sparse IDs with maxima of 4700 and 3500 MHz.
It assumes a 2100 MHz reported maximum when Turbo is off, a global 50%
cap relative to each unrestricted maximum in Battery, and synchronous
readback. Ceilings represent requested policy limits clamped to hardware
maxima. Effective frequency bounds also account for Turbo and the global
cap. These are abstract bounds, not predictions of clock speed.

TLC checks the specification. Rust tests separately exercise the application
order, failure handling and policy files using injected operations and
temporary directories. The model excludes external writers, hotplug during
a switch, firmware delays, driver rounding, D-Bus delivery, startup before
the first successful switch and errors that other subsystems silently ignore.
It makes no guarantee of progress under persistent failures.
