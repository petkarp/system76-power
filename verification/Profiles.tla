--------------------------- MODULE Profiles ---------------------------
EXTENDS Naturals, TLC

CONSTANTS Fixed, Single, GuardRetry
Profiles == {"Battery", "Balanced", "Performance"}
Policies == IF Single THEN {0} ELSE {0, 4}
MaxMHz(i) == IF i = 0 THEN 4700 ELSE 3500
BaseMHz == 2100
Min(a, b) == IF a < b THEN a ELSE b

VARIABLES cached, dirty, turbo, capped, ceilings, requested, stage, failed, attempted, notified
vars == <<cached, dirty, turbo, capped, ceilings, requested, stage, failed, attempted, notified>>

Init ==
    /\ cached = "Balanced"
    /\ dirty = FALSE
    /\ turbo = TRUE
    /\ capped = FALSE
    /\ ceilings = [i \in Policies |-> MaxMHz(i)]
    /\ requested = cached
    /\ stage = "idle"
    /\ failed = FALSE
    /\ attempted = FALSE
    /\ notified = FALSE

\* The daemon serializes requests under a mutex. One failure may partially
\* change the machine. The next request can ask for any of the three profiles.
Request(p) ==
    LET skip == cached = p /\ (~Fixed \/ ~dirty)
    IN /\ stage = "idle"
       /\ requested' = p
       /\ stage' = IF skip THEN "idle"
                   ELSE IF Fixed /\ p # "Battery" THEN "turbo" ELSE "limits"
       /\ attempted' = ~skip
       /\ notified' = (~Fixed /\ ~skip)
       /\ failed' = FALSE
       /\ UNCHANGED <<cached, dirty, turbo, capped, ceilings>>

PState(ok, pctOK) ==
    /\ stage = "turbo"
    /\ turbo' = IF ok THEN requested # "Battery" ELSE turbo
    /\ capped' = IF pctOK THEN requested = "Battery" ELSE capped
    /\ failed' = (failed \/ ~ok \/ ~pctOK)
    /\ stage' = IF Fixed /\ requested # "Battery" THEN "limits" ELSE "commit"
    /\ UNCHANGED <<cached,dirty,ceilings,requested,attempted,notified>>

Reported(i) == IF turbo THEN MaxMHz(i) ELSE BaseMHz
Target(i) ==
    LET max == Reported(IF Fixed THEN i ELSE 0)
    IN IF requested = "Battery" /\ ~(GuardRetry /\ ~turbo) THEN max \div 2 ELSE max

Limits(written) ==
    /\ stage = "limits"
    /\ ceilings' = [i \in Policies |->
        IF i \notin written \/ (~Fixed /\ Single) THEN ceilings[i]
        ELSE Min(Target(i), MaxMHz(i))]
    /\ failed' = (failed \/ written # Policies)
    /\ stage' = IF Fixed /\ requested # "Battery" THEN "commit" ELSE "turbo"
    /\ UNCHANGED <<cached,dirty,turbo,capped,requested,attempted,notified>>

Commit(ok) ==
    LET error == failed \/ ~ok
    IN /\ stage = "commit"
       /\ cached' = IF Fixed /\ error THEN cached ELSE requested
       /\ dirty' = error
       /\ failed' = error
       /\ notified' = (~Fixed \/ ~error)
       /\ stage' = "idle"
       /\ UNCHANGED <<turbo,capped,ceilings,requested,attempted>>

SuccessOnly == (\E p \in Profiles : Request(p))
               \/ Commit(TRUE) \/ PState(TRUE, TRUE) \/ Limits(Policies)
Next == (\E p \in Profiles : Request(p))
        \/ (\E ok \in BOOLEAN : Commit(ok))
        \/ (\E ok, pctOK \in BOOLEAN : PState(ok, pctOK))
        \/ (\E subset \in SUBSET Policies : Limits(subset))
Applied == stage = "idle" /\ ~failed /\ ~dirty
BalancedRestored == Applied /\ requested = "Balanced" =>
    turbo /\ ~capped /\ (\A i \in Policies : ceilings[i] = MaxMHz(i))
PerformanceRestored == Applied /\ requested = "Performance" =>
    turbo /\ ~capped /\ (\A i \in Policies : ceilings[i] = MaxMHz(i))
Retry == stage = "idle" /\ dirty => attempted
Notify == notified => stage = "idle" /\ ~failed
Effective(i) == Min(ceilings[i], Min(Reported(i),
                    IF capped THEN MaxMHz(i) \div 2 ELSE MaxMHz(i)))
BatteryLimits == Applied /\ requested = "Battery" =>
    /\ ~turbo /\ capped
    /\ \A i \in Policies :
        /\ Effective(i) = Min(BaseMHz, MaxMHz(i) \div 2)
        /\ ceilings[i] = MaxMHz(i) \div 2 \/ (GuardRetry /\ ceilings[i] = BaseMHz)
Consistent == Applied => cached = requested
=======================================================================
