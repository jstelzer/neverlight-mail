-------------------------------- MODULE Refresh --------------------------------
(***************************************************************************)
(* Liveness of push, refresh and retry (hardening, #297): a change on the *)
(* server is eventually shown. One account; the frontend's driver of the  *)
(* shared policy (crates/core/src/policy, push.rs) is the constants.      *)
(*                                                                         *)
(* - The server's state is a version, changed at any time (MaxChanges).   *)
(* - push::watch: a stream opens, delivers each change while open, drops  *)
(*   (listened to again: a reopen is reported as a change, #257), turns   *)
(*   out unavailable (the frontend polls every POLL_INTERVAL, and after   *)
(*   PUSH_REPROBE_AFTER calls watch again: a new watch), or is refused    *)
(*   (the frontend reconnects: a forced refresh and a new watch).         *)
(* - RefreshGate: Start, Queued (one rerun, RunQueued at finish),         *)
(*   Throttled (a routine request within REFRESH_MIN_INTERVAL of the last *)
(*   start is dropped), Restart (a request while the running refresh is   *)
(*   stuck: it's abandoned, and may still finish later). A watchdog at    *)
(*   the stuck time sends a forced request.                               *)
(* - A refresh reads the server, then applies what it read; it can fail   *)
(*   RetryLater (SyncRetry: a routine refresh after a backoff longer than *)
(*   the throttle window, unless a sync since made it moot).              *)
(*                                                                         *)
(* Time is only what the policy needs: Recent is "the last start was      *)
(* within REFRESH_MIN_INTERVAL", and Tick ends it.                        *)
(*                                                                         *)
(* Run (Java and tla2tools.jar; not in CI, #298):                         *)
(*   java -cp tla2tools.jar tlc2.TLC -workers auto -config Refresh.cfg Refresh.tla *)
(***************************************************************************)
EXTENDS Integers

CONSTANTS
    MaxChanges,       \* server changes, in all
    MaxFaults,        \* drops, refusals, unavailable streams, failed and stuck refreshes
    FirstOpenReported,\* watch reports a new watch's first open too, not only reopens
    Periodic,         \* a routine refresh on a timer while push works (COSMIC: 5 min)
    EndsRunning,      \* the TUI: a finished refresh ends whatever ticket is running
    DropsStale        \* an abandoned refresh's results are dropped before it ends (epochs)

VARIABLES
    sv,          \* the server's version
    shown,       \* the version the app shows
    lane,        \* the gate: "idle" or "running"
    queued,      \* a request came while it ran
    recent,      \* the last start was within the throttle window
    rs,          \* the current refresh: "idle", "read" (to read), "apply"
    rseen,       \* what it read
    hung,        \* it is stuck
    as,          \* an abandoned refresh: "none", "read", "apply"
    aseen,
    ws,          \* the watch: "opening", "open", "down" (to reopen), "polling"
    opened,      \* this watch has opened before
    notify,      \* a change heard, not yet handled by the frontend
    retry,       \* a SyncRetry waiting: "none", "pending"
    retryDue,    \* no sync since its failure (its ticket is current)
    sinceFail,   \* a refresh started since the last failure
    faults,
    staleEnded   \* an abandoned refresh ended the current one

vars == <<sv, shown, lane, queued, recent, rs, rseen, hung, as, aseen, ws, opened,
          notify, retry, retryDue, sinceFail, faults, staleEnded>>
gate == <<lane, queued, recent>>
cur == <<rs, rseen, hung>>
aban == <<as, aseen>>
push == <<ws, opened, notify>>
rty == <<retry, retryDue, sinceFail>>

\* Connected: the first refresh runs; the watch is opening.
Init ==
    /\ sv = 0 /\ shown = 0
    /\ lane = "running" /\ queued = FALSE /\ recent = TRUE
    /\ rs = "read" /\ rseen = 0 /\ hung = FALSE
    /\ as = "none" /\ aseen = 0
    /\ ws = "opening" /\ opened = FALSE /\ notify = FALSE
    /\ retry = "none" /\ retryDue = FALSE /\ sinceFail = TRUE
    /\ faults = 0 /\ staleEnded = FALSE

Fault == faults < MaxFaults /\ faults' = faults + 1
\* What applying a read leaves: never an older version than the cache has
\* (state_base, #269: a write based on an older state is refused).
Applied(v) == IF v > shown THEN v ELSE shown

-----------------------------------------------------------------------------
(* RefreshGate::request, and what the driver does with its decision      *)

StartNew ==
    /\ lane' = "running" /\ queued' = FALSE /\ recent' = TRUE
    /\ rs' = "read" /\ hung' = FALSE
    /\ sinceFail' = TRUE

\* `throttled`: whether a routine request now would be throttled.
Request(forced, throttled) ==
    IF lane = "running"
    THEN IF hung
         THEN \* Restart: the stuck one is abandoned, a new one starts.
              /\ StartNew
              /\ as' = rs /\ aseen' = rseen
              /\ UNCHANGED rseen
         ELSE /\ queued' = TRUE
              /\ UNCHANGED <<lane, recent, cur, aban, sinceFail>>
    ELSE IF ~forced /\ throttled
         THEN UNCHANGED <<gate, cur, aban, sinceFail>>   \* dropped
         ELSE /\ StartNew
              /\ UNCHANGED <<rseen, aban>>

-----------------------------------------------------------------------------
(* The server *)

Change ==
    /\ sv < MaxChanges
    /\ sv' = sv + 1
    /\ notify' = (notify \/ ws = "open")
    /\ UNCHANGED <<shown, gate, cur, aban, ws, opened, rty, faults, staleEnded>>

-----------------------------------------------------------------------------
(* push::watch *)

Open ==
    /\ ws \in {"opening", "down"}
    /\ ws' = "open"
    /\ notify' = (notify \/ opened \/ FirstOpenReported)
    /\ opened' = TRUE
    /\ UNCHANGED <<sv, shown, gate, cur, aban, rty, faults, staleEnded>>

Drop ==
    /\ ws = "open" /\ Fault
    /\ ws' = "down"
    /\ UNCHANGED <<sv, shown, gate, cur, aban, opened, notify, rty, staleEnded>>

\* No push here: the frontend polls.
Unavailable ==
    /\ ws \in {"opening", "down"} /\ Fault
    /\ ws' = "polling"
    /\ UNCHANGED <<sv, shown, gate, cur, aban, opened, notify, rty, staleEnded>>

\* Refused: the frontend reconnects (a forced refresh) and watches again.
Refused ==
    /\ ws = "open" /\ Fault
    /\ ws' = "opening" /\ opened' = FALSE
    /\ Request(TRUE, recent)
    /\ UNCHANGED <<sv, shown, notify, retry, retryDue, staleEnded>>

\* The frontend handles what it heard: a forced refresh.
Deliver ==
    /\ notify
    /\ notify' = FALSE
    /\ Request(TRUE, recent)
    /\ UNCHANGED <<sv, shown, ws, opened, retry, retryDue, faults, staleEnded>>

PollTick ==
    /\ ws = "polling"
    /\ Request(FALSE, recent)
    /\ UNCHANGED <<sv, shown, push, retry, retryDue, faults, staleEnded>>

\* PUSH_REPROBE_AFTER: a new watch.
Reprobe ==
    /\ ws = "polling"
    /\ ws' = "opening" /\ opened' = FALSE
    /\ UNCHANGED <<sv, shown, gate, cur, aban, notify, rty, faults, staleEnded>>

\* COSMIC's five-minute timer.
PeriodicTick ==
    /\ Periodic /\ ws # "polling"
    /\ Request(FALSE, recent)
    /\ UNCHANGED <<sv, shown, push, retry, retryDue, faults, staleEnded>>

\* The throttle window ends.
Tick ==
    /\ recent
    /\ recent' = FALSE
    /\ UNCHANGED <<sv, shown, lane, queued, cur, aban, push, rty, faults, staleEnded>>

-----------------------------------------------------------------------------
(* The current refresh *)

Read ==
    /\ rs = "read" /\ ~hung
    /\ rs' = "apply" /\ rseen' = sv
    /\ UNCHANGED <<sv, shown, gate, hung, aban, push, rty, faults, staleEnded>>

Hang ==
    /\ rs # "idle" /\ ~hung /\ Fault
    /\ hung' = TRUE
    /\ UNCHANGED <<sv, shown, gate, rs, rseen, aban, push, rty, staleEnded>>

\* finish(ticket): the lane goes idle; RunQueued sends a forced request.
\* After it, nothing runs (a forced request can't be throttled).
Finished ==
    IF queued
    THEN /\ lane' = "running" /\ queued' = FALSE /\ recent' = TRUE
         /\ rs' = "read" /\ hung' = FALSE
    ELSE /\ lane' = "idle" /\ queued' = FALSE /\ rs' = "idle" /\ hung' = FALSE
         /\ UNCHANGED recent

Apply ==
    /\ rs = "apply" /\ ~hung
    /\ shown' = Applied(rseen)
    /\ retryDue' = FALSE
    /\ Finished
    /\ sinceFail' = (sinceFail \/ queued)
    /\ UNCHANGED <<sv, rseen, aban, push, retry, faults, staleEnded>>

\* RetryLater: the refresh ends, and a retry waits.
Fail ==
    /\ rs # "idle" /\ ~hung /\ Fault
    /\ retry' = "pending" /\ retryDue' = TRUE
    /\ Finished
    /\ sinceFail' = queued
    /\ UNCHANGED <<sv, shown, rseen, aban, push, staleEnded>>

\* The watchdog, at the stuck time: a forced request (a Restart).
Watchdog ==
    /\ lane = "running" /\ hung
    /\ Request(TRUE, recent)
    /\ UNCHANGED <<sv, shown, push, retry, retryDue, faults, staleEnded>>

\* The retry's wait is over (longer than the throttle window: only a
\* refresh started since the failure can throttle it). Moot if one synced.
RetryFire ==
    /\ retry = "pending"
    /\ retry' = "none"
    /\ IF retryDue
       THEN Request(FALSE, recent /\ sinceFail)
       ELSE UNCHANGED <<gate, cur, aban, sinceFail>>
    /\ UNCHANGED <<sv, shown, push, retryDue, faults, staleEnded>>

-----------------------------------------------------------------------------
(* An abandoned refresh, still running somewhere *)

AbandonedRead ==
    /\ as = "read"
    /\ as' = "apply" /\ aseen' = sv
    /\ UNCHANGED <<sv, shown, gate, cur, push, rty, faults, staleEnded>>

\* Its result. Dropped as stale (epochs), or applied; then it ends a
\* refresh: its own ticket (stale: nothing), or (EndsRunning) the one
\* running now.
AbandonedEnd ==
    /\ as = "apply"
    /\ as' = "none"
    /\ IF DropsStale
       THEN UNCHANGED <<shown, gate, cur, staleEnded, aseen, sinceFail>>
       ELSE /\ shown' = Applied(aseen)
            /\ IF EndsRunning /\ lane = "running"
               THEN /\ Finished
                    /\ sinceFail' = (sinceFail \/ queued)
                    /\ staleEnded' = TRUE
                    /\ UNCHANGED <<rseen, aseen>>
               ELSE UNCHANGED <<gate, cur, staleEnded, aseen, sinceFail>>
    /\ UNCHANGED <<sv, push, retry, retryDue, faults>>

-----------------------------------------------------------------------------

Next ==
    \/ Change \/ Open \/ Drop \/ Unavailable \/ Refused \/ Deliver
    \/ PollTick \/ Reprobe \/ PeriodicTick \/ Tick
    \/ Read \/ Hang \/ Apply \/ Fail \/ Watchdog \/ RetryFire
    \/ AbandonedRead \/ AbandonedEnd

\* The network eventually works (faults are bounded), and every timer and
\* task runs. Changes, faults and an abandoned refresh need no fairness.
Fairness ==
    /\ WF_vars(Open) /\ WF_vars(Deliver) /\ WF_vars(PollTick) /\ WF_vars(Reprobe)
    /\ WF_vars(PeriodicTick) /\ WF_vars(Tick) /\ WF_vars(Read) /\ WF_vars(Apply)
    /\ WF_vars(Watchdog) /\ WF_vars(RetryFire)

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Properties *)

\* Every change is eventually shown: the app settles to the server.
Shown == <>[](shown = sv)

\* A refresh abandoned as stuck never ends the one that replaced it.
NoStaleEnd == ~staleEnded

TypeOK ==
    /\ sv \in 0..MaxChanges /\ shown \in 0..MaxChanges
    /\ lane \in {"idle", "running"} /\ rs \in {"idle", "read", "apply"}
    /\ as \in {"none", "read", "apply"}
    /\ ws \in {"opening", "open", "down", "polling"}
    /\ retry \in {"none", "pending"} /\ faults \in 0..MaxFaults
    /\ (lane = "idle") <=> (rs = "idle")
=============================================================================
