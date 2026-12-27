#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
jar=${TLA_JAR:-$PWD/target/tla2tools.jar}
jar=$(realpath -m "$jar")
test -r "$jar" || { echo "Set TLA_JAR to the path of tla2tools.jar" >&2; exit 1; }
d="$PWD/target/tlc"
mkdir -p "$d"
cd verification
check() {
    local fixed=$1 single=$2 name=$3
    local guard=$fixed next=Next
    case "$name" in
        old-*Restored|old-BatteryLimits|old-single) next=SuccessOnly ;;
    esac
    if [[ $name == retry-without-guard ]]; then guard=FALSE; fi
    shift 3
    local config="$d/$name.cfg" log="$d/$name.log" rc=0
    printf 'INIT Init\nNEXT %s\nCONSTANTS Fixed = %s Single = %s GuardRetry = %s\nINVARIANT %s\n' "$next" "$fixed" "$single" "$guard" "$*" > "$config"
    java -XX:+UseParallelGC -Xmx256m -cp "$jar" tlc2.TLC -workers 1 -metadir "$d/$name" -config "$config" Profiles >"$log" 2>&1 || rc=$?
    if [[ $guard == FALSE ]]; then
        [[ $rc == 12 ]] && grep -q "Invariant $1 is violated" "$log" || { tail -30 "$log"; exit 1; }
    else
        [[ $rc == 0 ]] && grep -q 'No error has been found' "$log" || { tail -30 "$log"; exit 1; }
    fi
    echo "$name"
    grep -E 'Invariant .*violated|distinct states found|No error has been found' "$log"
}
invariants=(BalancedRestored PerformanceRestored Retry Notify BatteryLimits)
for inv in "${invariants[@]}"; do check FALSE FALSE "old-$inv" "$inv"; done
check FALSE TRUE old-single BatteryLimits
check TRUE TRUE retry-without-guard BatteryLimits
check TRUE TRUE single "${invariants[@]}" Consistent
check TRUE FALSE hybrid "${invariants[@]}" Consistent
