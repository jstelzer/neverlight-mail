--------------------------------- MODULE Flags --------------------------------
(***************************************************************************)
(* Flag changes (hardening, #294): an email's read and starred flags,      *)
(* changed here optimistically while the server, another device and a     *)
(* delta sync change them too.                                            *)
(*                                                                         *)
(* It follows crates/core/src/threads.rs (set_thread_flag: the row's new  *)
(* flags written as flags_local with a pending_op, one Email/set keyword  *)
(* patch, then clear_pending_op with those flags, or revert_pending_op on *)
(* failure), store/flag_queries.rs (clear, revert, expire_pending_ops: an *)
(* op older than five minutes reverted at a sync's start) and             *)
(* store/message_queries.rs (a sync's upsert leaves flags_server,         *)
(* flags_local and pending_op alone on a row with an op pending, and      *)
(* still moves the Email state past the change).                          *)
(*                                                                         *)
(* One email: rows are independent. Each request and each cache write is  *)
(* one step; an op's process can die between any two, a reply can be     *)
(* lost after the server applied the patch, and the server can change    *)
(* between any two steps.                                                  *)
(*                                                                         *)
(* All fix constants FALSE is the code before #294. Run (Java and         *)
(* tla2tools.jar; not in CI, #298):                                        *)
(*   java -cp tla2tools.jar tlc2.TLC -workers auto -config Flags.cfg Flags.tla *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Ops,          \* processes changing a flag here (set_thread_flag calls)
    MaxChanges,   \* server changes, ours and another device's (bounds the model)
    Expiry,       \* TRUE: expire_pending_ops can revert a pending op at a
                  \* sync's start (five minutes is abstracted to "any time")
    LostReplies,  \* TRUE: a reply can be lost after the server applied it
    \* Candidate fixes, each its own constant (FALSE: the code as it is).
    SyncKeepsServer, \* a sync under a pending op still writes flags_server
    ClearOwnFlag,    \* clear applies only its op's flag to flags_server
    OwnOpOnly,       \* clear and revert settle only the op that is pending
    SettleChecksState, \* clear writes flags_server only if the cache's Email
                      \* state is still the one read when the op started (#269's rule)
    OneAtATime        \* an op starts only when no other is out (every client's
                      \* lane since #294; the TUI used to abort the previous one)

Flags == {"read", "starred"}
None == "none"

VARIABLES
    keywords,  \* the server's flags for the email
    now,       \* the server's Email state: changes so far
    intent,    \* ghost: the latest wish for each flag (ours or the other device's)
    failed,    \* ghost: an op of ours failed, and the user was told
    contested, \* ghost: flags the other device changed while an op of ours on it was out
    fServer,   \* flags_server
    fLocal,    \* flags_local
    pending,   \* pending_op: the op that wrote it, or None
    state,     \* the cache's Email state
    opc,       \* each op's next step
    opFlag,    \* each op's flag
    opVal,     \* each op's value for it
    snap,      \* each op's row flags as it wrote them (change.is_read/is_starred)
    based,     \* each op's cache Email state when it started (SettleChecksState)
    result,    \* each op's Email/set answer: None, "ok" or "err"
    spc,       \* the sync's next step
    since,     \* the sync's sinceState
    sChanged,  \* the sync's Email/changes listed the email
    sGot,      \* the sync's Email/get answer: the email's flags
    sNew       \* the sync's newState

vars == <<keywords, now, intent, failed, contested, fServer, fLocal, pending, state,
          opc, opFlag, opVal, snap, based, result, spc, since, sChanged, sGot, sNew>>

\* What a list row shows: the local flags while an op is pending.
Shown == IF pending # None THEN fLocal ELSE fServer

Set(fs, f, v) == IF v THEN fs \cup {f} ELSE fs \ {f}

TypeOK ==
    /\ keywords \subseteq Flags /\ fServer \subseteq Flags /\ fLocal \subseteq Flags
    /\ pending \in Ops \cup {None}
    /\ now \in 0..MaxChanges /\ state \in 0..MaxChanges
    /\ opc \in [Ops -> {"idle", "request", "settle"}]
    /\ result \in [Ops -> {None, "ok", "err"}]
    /\ spc \in {"idle", "commit"}

Init ==
    /\ keywords = {}
    /\ now = 0
    /\ intent = [f \in Flags |-> FALSE]
    /\ failed = FALSE
    /\ contested = {}
    /\ fServer = {} /\ fLocal = {} /\ pending = None
    /\ state = 0
    /\ opc = [o \in Ops |-> "idle"]
    /\ opFlag = [o \in Ops |-> "read"]
    /\ opVal = [o \in Ops |-> FALSE]
    /\ snap = [o \in Ops |-> {}]
    /\ based = [o \in Ops |-> 0]
    /\ result = [o \in Ops |-> None]
    /\ spc = "idle" /\ since = 0 /\ sChanged = FALSE /\ sGot = {} /\ sNew = 0

-----------------------------------------------------------------------------
(* set_thread_flag                                                         *)

\* thread_flag_changes from the row as shown, then update_flags: the row's
\* new flags as flags_local, pending_op set. Nothing to do if the row
\* already has the value.
Start(o) ==
    /\ opc[o] = "idle"
    /\ OneAtATime => \A p \in Ops : opc[p] = "idle"
    /\ now < MaxChanges
    /\ \E f \in Flags, v \in BOOLEAN :
        /\ (f \in Shown) # v
        /\ opFlag' = [opFlag EXCEPT ![o] = f]
        /\ opVal' = [opVal EXCEPT ![o] = v]
        /\ snap' = [snap EXCEPT ![o] = Set(Shown, f, v)]
        /\ fLocal' = Set(Shown, f, v)
        /\ intent' = [intent EXCEPT ![f] = v]
    /\ pending' = o
    /\ based' = [based EXCEPT ![o] = state]
    /\ opc' = [opc EXCEPT ![o] = "request"]
    /\ UNCHANGED <<keywords, now, failed, contested, fServer, state, result, spc, since, sChanged, sGot, sNew>>

\* Email/set with the keyword patch (keywords/$seen: true or null). It
\* reaches the server and is answered, reaches it and the reply is lost,
\* or fails before it.
Request(o) ==
    /\ opc[o] = "request"
    /\ \/ /\ now < MaxChanges
          /\ keywords' = Set(keywords, opFlag[o], opVal[o])
          /\ now' = now + 1
          /\ \E r \in IF LostReplies THEN {"ok", "err"} ELSE {"ok"} :
                result' = [result EXCEPT ![o] = r]
       \/ /\ result' = [result EXCEPT ![o] = "err"]
          /\ UNCHANGED <<keywords, now>>
    /\ opc' = [opc EXCEPT ![o] = "settle"]
    /\ UNCHANGED <<intent, failed, contested, fServer, fLocal, pending, state, opFlag, opVal, snap, based, spc, since, sChanged, sGot, sNew>>

\* clear_pending_op with the row's flags, or revert_pending_op. With
\* OwnOpOnly, only the op that is still pending clears its marker; an older
\* one's success still records its flag on flags_server.
Settle(o) ==
    /\ opc[o] = "settle"
    /\ LET mine == ~OwnOpOnly \/ pending = o
           guess == IF ClearOwnFlag THEN Set(fServer, opFlag[o], opVal[o]) ELSE snap[o]
           server == IF SettleChecksState /\ state # based[o] THEN fServer ELSE guess
       IN IF result[o] = "ok"
          THEN /\ fServer' = server
               /\ IF mine
                  THEN /\ fLocal' = server /\ pending' = None
                  ELSE /\ fLocal' = IF pending = None THEN server
                                  ELSE Set(fLocal, opFlag[o], opVal[o])
                       /\ UNCHANGED pending
               /\ UNCHANGED failed
          ELSE /\ failed' = TRUE
               /\ IF mine
                  THEN /\ fLocal' = fServer /\ pending' = None
                  ELSE UNCHANGED <<fLocal, pending>>
               /\ UNCHANGED fServer
    /\ opc' = [opc EXCEPT ![o] = "idle"]
    /\ result' = [result EXCEPT ![o] = None]
    /\ UNCHANGED <<keywords, now, intent, contested, state, opFlag, opVal, snap, based, spc, since, sChanged, sGot, sNew>>

\* The app dies mid-op (or, before #294, the TUI aborted it): the cache
\* keeps the pending op, which expiry reverts in view. The wish may not have reached the server, so it counts
\* as a failure for LastWishWins.
Crash(o) ==
    /\ opc[o] # "idle"
    /\ opc' = [opc EXCEPT ![o] = "idle"]
    /\ result' = [result EXCEPT ![o] = None]
    /\ failed' = TRUE
    /\ UNCHANGED <<keywords, now, intent, contested, fServer, fLocal, pending, state, opFlag, opVal, snap, based, spc, since, sChanged, sGot, sNew>>

-----------------------------------------------------------------------------
(* sync_email_changes                                                      *)

\* expire_pending_ops at the sync's start: a pending op reverted, whether
\* its request is still out or not.
Expire ==
    /\ Expiry /\ spc = "idle" /\ pending # None
    /\ fLocal' = fServer /\ pending' = None
    /\ UNCHANGED <<keywords, now, intent, failed, contested, fServer, state, opc, opFlag, opVal, snap, based, result, spc, since, sChanged, sGot, sNew>>

\* Email/changes since the cache's state, then Email/get: the email as it
\* is now if it changed.
SyncGet ==
    /\ spc = "idle"
    /\ since' = state
    /\ sChanged' = (now > state)
    /\ sGot' = keywords
    /\ sNew' = now
    /\ spc' = "commit"
    /\ UNCHANGED <<keywords, now, intent, failed, contested, fServer, fLocal, pending, state, opc, opFlag, opVal, snap, based, result>>

\* delta_email_batch, guarded by the Email state (#269). The upsert leaves a
\* row with an op pending alone (SyncKeepsServer: writes flags_server under
\* it), and the state moves on either way.
SyncCommit ==
    /\ spc = "commit"
    /\ IF state # since
       THEN UNCHANGED <<fServer, fLocal, state>>
       ELSE /\ state' = sNew
            /\ IF ~sChanged
               THEN UNCHANGED <<fServer, fLocal>>
               ELSE IF pending = None
                    THEN fServer' = sGot /\ fLocal' = sGot
                    ELSE /\ fServer' = IF SyncKeepsServer THEN sGot ELSE fServer
                         /\ UNCHANGED fLocal
    /\ spc' = "idle"
    /\ sChanged' = FALSE
    /\ UNCHANGED <<keywords, now, intent, failed, contested, pending, opc, opFlag, opVal, snap, based, result, since, sGot, sNew>>

-----------------------------------------------------------------------------
(* Another device.                                                         *)

Other ==
    /\ now < MaxChanges
    /\ \E f \in Flags :
        /\ keywords' = Set(keywords, f, f \notin keywords)
        /\ intent' = [intent EXCEPT ![f] = f \notin keywords]
        /\ contested' = IF \E o \in Ops : opc[o] # "idle" /\ opFlag[o] = f
                        THEN contested \cup {f} ELSE contested
    /\ now' = now + 1
    /\ UNCHANGED <<failed, fServer, fLocal, pending, state, opc, opFlag, opVal, snap, based, result, spc, since, sChanged, sGot, sNew>>

Next ==
    \/ \E o \in Ops : Start(o) \/ Request(o) \/ Settle(o) \/ Crash(o)
    \/ Expire \/ SyncGet \/ SyncCommit \/ Other

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Properties                                                              *)

Idle == (\A o \in Ops : opc[o] = "idle") /\ spc = "idle"

\* Once nothing is in flight or pending and the cache's Email state says it
\* has seen every change, the cache shows the server's flags.
Converged ==
    (Idle /\ pending = None /\ state = now) => (fServer = keywords /\ Shown = keywords)

\* With nothing in flight and no failure shown, the server holds the latest
\* wish for each flag, ours or the other device's. A flag the other device
\* changed while one of our requests on it was out is a race between
\* devices, which arrival order settles: not checked.
LastWishWins ==
    (Idle /\ ~failed) =>
        \A f \in Flags \ contested : (f \in keywords) = intent[f]
=============================================================================
