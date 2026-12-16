-------------------------------- MODULE Outbox --------------------------------
(***************************************************************************)
(* The outbox (#11, #155, #240, #258): one queued message, drained by     *)
(* several apps sharing the drafts database, against a JMAP server.       *)
(*                                                                         *)
(* It follows crates/core/src/drafts/outbox.rs (drain_at, send_one,       *)
(* already_sent), drafts/send.rs (push_for_sending, submit_pushed),       *)
(* drafts/sync.rs (push) and store/outbox.rs (the claim queries). Each    *)
(* store query and each server request is one step; a drain can die      *)
(* between any two (Crash), and the clock can move between any two        *)
(* (Tick), which is how a slow or suspended app looks to the others.      *)
(*                                                                         *)
(* The server can lose a reply after applying the request, can apply a   *)
(* submission without its onSuccessUpdateEmail patch (#155), and another  *)
(* app can cancel a pending submission (#240).                            *)
(*                                                                         *)
(* OutboxBounded.cfg assumes a renewed send's submission leaves at once:  *)
(* every invariant holds. OutboxReal.cfg lets an app stall anywhere, and  *)
(* SentOnce fails: renewed, then suspended past the claim's expiry, the   *)
(* send lands after another drain checked the server and sent it too.     *)
(* Checked by removing #258's renew guard or #155's submission check: the *)
(* bounded model then fails too.                                          *)
(*                                                                         *)
(* Run (Java and tla2tools.jar; not in CI):                               *)
(*   java -cp tla2tools.jar tlc2.TLC -workers auto -config OutboxBounded.cfg Outbox.tla *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
    Drains,        \* the apps draining the outbox
    Expires,       \* CLAIM_EXPIRES_MS, in ticks
    Backoff,       \* the wait before a requeued message is due, in ticks
    MaxTime,       \* the clock stops here (bounds the model)
    MaxCopies,     \* server copies the model may create
    SubmitAtOnce   \* TRUE: the submission leaves as soon as the claim is
                   \* renewed, and lands or times out before it expires:
                   \* the assumption #258 rests on. FALSE: an app can be
                   \* suspended for any time in between.

None == 0

VARIABLES
    now,       \* the clock
    local,     \* the draft's row in the drafts database
    copies,    \* server copies: id -> "none" | "draft" | "sent"
    subs,      \* server submissions: <<[email, status]>>
    pc,        \* each drain's next step
    held,      \* each drain's claim token (send_claimed_at it holds)
    pushed,    \* the copy each drain pushed and will submit
    verdict,   \* what each drain's last server read decided
    plan       \* each drain's push under way: the draft version it pushes
               \* (updated_at), the copy it replaces, the copy it made,
               \* and a copy to destroy afterwards

vars == <<now, local, copies, subs, pc, held, pushed, verdict, plan>>

CopyIds == 1..MaxCopies

NoPlan == [version |-> None, replaces |-> None, made |-> None, drop |-> None]

States == {"draft", "queued", "sending", "failed", "gone"}

Init ==
    /\ now = 0
    \* Queued now, at version 1; maybe already pushed by compose (copy 1),
    \* maybe with no From chosen yet (send_one fills it in, a new version).
    /\ \E synced \in BOOLEAN, hasFrom \in BOOLEAN :
        /\ local = [state |-> "queued", nextAt |-> 0, claim |-> None,
                    updatedAt |-> 1,
                    syncedAt |-> IF synced THEN 1 ELSE None,
                    copy |-> IF synced THEN 1 ELSE None,
                    hasFrom |-> hasFrom, seen |-> {}]
        /\ copies = [c \in CopyIds |-> IF synced /\ c = 1 THEN "draft" ELSE "none"]
    /\ subs = <<>>
    /\ pc = [d \in Drains |-> "idle"]
    /\ held = [d \in Drains |-> None]
    /\ pushed = [d \in Drains |-> None]
    /\ verdict = [d \in Drains |-> "none"]
    /\ plan = [d \in Drains |-> NoPlan]

\* DraftSync: no copy; the copy is of this version; or of an older one.
SyncOf(l) ==
    IF l.copy = None THEN "local"
    ELSE IF l.syncedAt >= l.updatedAt THEN "synced"
    ELSE "behind"

Goto(d, step) == pc' = [pc EXCEPT ![d] = step]

\* The claim is still d's: the guard on renew, requeue, fail, fail_canceled.
Holds(d) == local.state = "sending" /\ local.claim = held[d]

SubsOf(e) == {i \in 1..Len(subs) : subs[i].email = e}

-----------------------------------------------------------------------------
(* A drain, step by step.                                                  *)

\* do_claim: queued and due, or a claim older than Expires.
Claim(d) ==
    /\ pc[d] = "idle"
    /\ \/ local.state = "queued" /\ local.nextAt <= now
       \/ local.state = "sending" /\ local.claim + Expires < now
    /\ local' = [local EXCEPT !.state = "sending", !.claim = now]
    /\ held' = [held EXCEPT ![d] = now]
    /\ Goto(d, "load")
    /\ UNCHANGED <<now, copies, subs, pushed, verdict, plan>>

\* send_one: load_draft; a copy already pushed is checked first.
Load(d) ==
    /\ pc[d] = "load"
    /\ IF local.state = "gone" THEN Goto(d, "idle")          \* NoDraft
       ELSE IF SyncOf(local) \in {"synced", "behind"} THEN Goto(d, "check")
       ELSE Goto(d, "from")
    /\ UNCHANGED <<now, local, copies, subs, held, pushed, verdict, plan>>

\* already_sent: the copy's state, then its submissions (one read here).
\* The request can also fail: the message is requeued.
Check(d) ==
    /\ pc[d] = "check"
    /\ LET e == local.copy
           mine == SubsOf(e)
           live == {i \in mine : subs[i].status # "canceled"}
           canceled == mine \ live
       IN \/ /\ verdict' = [verdict EXCEPT ![d] =
                 IF copies[e] = "sent" THEN "sent"
                 ELSE IF live # {} THEN "sent"
                 ELSE IF canceled = {} THEN "unsent"
                 ELSE IF canceled \subseteq local.seen THEN "unsent"
                 ELSE "canceled"]
             \* mark_sent: a submitted copy still a draft goes to Sent.
             /\ copies' = IF copies[e] = "draft" /\ live # {}
                          THEN [copies EXCEPT ![e] = "sent"] ELSE copies
          \/ /\ verdict' = [verdict EXCEPT ![d] = "error"]
             /\ UNCHANGED copies
    /\ Goto(d, "decide")
    /\ UNCHANGED <<now, local, subs, held, pushed, plan>>

Decide(d) ==
    /\ pc[d] = "decide"
    /\ CASE verdict[d] = "sent" ->
              \* discard_draft: unconditional, it went out.
              /\ local' = [local EXCEPT !.state = "gone"]
              /\ Goto(d, "idle")
         [] verdict[d] = "canceled" ->
              \* outbox_fail_canceled: the cancellations are seen now.
              /\ local' = IF Holds(d)
                          THEN [local EXCEPT !.state = "failed", !.claim = None,
                                !.seen = {i \in SubsOf(local.copy) :
                                          subs[i].status = "canceled"}]
                          ELSE local
              /\ Goto(d, "idle")
         [] verdict[d] = "error" ->
              /\ UNCHANGED local
              /\ Goto(d, "requeue")
         [] verdict[d] = "unsent" ->
              /\ UNCHANGED local
              /\ Goto(d, "from")
    /\ UNCHANGED <<now, copies, subs, held, pushed, verdict, plan>>

\* No From: resolve_sender fills one in and saves: a new version, so a
\* pushed copy is Behind.
From(d) ==
    /\ pc[d] = "from"
    /\ local' = IF local.hasFrom \/ local.state = "gone" THEN local
                ELSE [local EXCEPT !.hasFrom = TRUE, !.updatedAt = @ + 1]
    /\ Goto(d, "push")
    /\ UNCHANGED <<now, copies, subs, held, pushed, verdict, plan>>

\* push: Synced is sent as it is. Otherwise the plan reads the draft's
\* version, and one Email/set creates the new copy and destroys the one it
\* replaces (Behind). The reply can be lost after the server applied it: a
\* copy nobody records.
Push(d) ==
    /\ pc[d] = "push"
    /\ IF local.state = "gone" THEN
          /\ Goto(d, "idle")
          /\ UNCHANGED <<copies, pushed, plan>>
       ELSE IF SyncOf(local) = "synced" THEN
          /\ pushed' = [pushed EXCEPT ![d] = local.copy]
          /\ Goto(d, "renew")
          /\ UNCHANGED <<copies, plan>>
       ELSE \E c \in CopyIds :
          LET replaces == IF SyncOf(local) = "behind" THEN local.copy ELSE None IN
          /\ copies[c] = "none"
          /\ \A o \in CopyIds : copies[o] = "none" => o >= c   \* the next id
          /\ UNCHANGED pushed
          /\ \/ /\ copies' = [o \in CopyIds |->
                       IF o = c THEN "draft"
                       ELSE IF o = replaces THEN "none"
                       ELSE copies[o]]
                /\ \/ /\ plan' = [plan EXCEPT ![d] = [version |-> local.updatedAt,
                                   replaces |-> replaces, made |-> c, drop |-> None]]
                      /\ Goto(d, "synced")
                   \/ /\ UNCHANGED plan                      \* reply lost
                      /\ Goto(d, "requeue")
             \/ /\ UNCHANGED <<copies, plan>>                 \* not reached
                /\ Goto(d, "requeue")
    /\ UNCHANGED <<now, local, subs, held, verdict>>

\* mark_synced (do_mark_synced): records the copy only if its version is
\* newer than the recorded one's. Recorded: a copy recorded meanwhile that
\* this push didn't replace is destroyed next. Stale (another push of this
\* version won): this copy is destroyed, and the winner's is sent. Gone:
\* this copy is destroyed, and nothing is sent.
Synced(d) ==
    /\ pc[d] = "synced"
    /\ LET p == plan[d] IN
       IF local.state = "gone" THEN
          /\ plan' = [plan EXCEPT ![d].drop = p.made]
          /\ Goto(d, "drop")
          /\ UNCHANGED <<local, pushed>>
       ELSE IF local.syncedAt # None /\ local.syncedAt >= p.version THEN
          /\ plan' = [plan EXCEPT ![d].drop = p.made]
          /\ pushed' = [pushed EXCEPT ![d] = local.copy]
          /\ Goto(d, "drop")
          /\ UNCHANGED local
       ELSE
          /\ local' = [local EXCEPT !.copy = p.made, !.syncedAt = p.version]
          /\ plan' = [plan EXCEPT ![d].drop =
                 IF local.copy # None /\ local.copy # p.replaces THEN local.copy
                 ELSE None]
          /\ pushed' = [pushed EXCEPT ![d] = p.made]
          /\ Goto(d, "drop")
    /\ UNCHANGED <<now, copies, subs, held, verdict>>

\* destroy_server_copy of the copy mark_synced left over, if any. It can
\* fail: the message is requeued.
Drop(d) ==
    /\ pc[d] = "drop"
    /\ LET c == plan[d].drop IN
       \/ /\ copies' = IF c = None THEN copies ELSE [copies EXCEPT ![c] = "none"]
          /\ Goto(d, IF local.state = "gone" \/ pushed[d] = None THEN "idle"
                     ELSE "renew")
       \/ /\ c # None
          /\ UNCHANGED copies
          /\ Goto(d, "requeue")
    /\ UNCHANGED <<now, local, subs, held, pushed, verdict, plan>>

\* outbox_renew (#258): taken over, the other drain sends.
Renew(d) ==
    /\ pc[d] = "renew"
    /\ IF Holds(d) THEN
          /\ local' = [local EXCEPT !.claim = now]
          /\ held' = [held EXCEPT ![d] = now]
          /\ Goto(d, "submit")
       ELSE
          /\ UNCHANGED <<local, held>>
          /\ Goto(d, "idle")
    /\ UNCHANGED <<now, copies, subs, pushed, verdict, plan>>

\* EmailSubmission/set with onSuccessUpdateEmail. Refused; or applied, with
\* or without the patch (#155), its reply received or lost; or not reached.
Submit(d) ==
    /\ pc[d] = "submit"
    /\ LET e == pushed[d] IN
       \/ /\ UNCHANGED <<copies, subs>>                      \* refused
          /\ Goto(d, "fail")
       \/ /\ subs' = Append(subs, [email |-> e, status |-> "pending"])
          /\ \/ copies' = [copies EXCEPT ![e] = "sent"]
             \/ UNCHANGED copies                             \* patch not applied
          /\ \/ Goto(d, "discard")
             \/ Goto(d, "requeue")                           \* reply lost
       \/ /\ UNCHANGED <<copies, subs>>                      \* not reached
          /\ Goto(d, "requeue")
    /\ UNCHANGED <<now, local, held, pushed, verdict, plan>>

\* discard_draft after the send.
Discard(d) ==
    /\ pc[d] = "discard"
    /\ local' = [local EXCEPT !.state = "gone"]
    /\ Goto(d, "idle")
    /\ UNCHANGED <<now, copies, subs, held, pushed, verdict, plan>>

\* outbox_requeue, only by the claim's holder.
Requeue(d) ==
    /\ pc[d] = "requeue"
    /\ local' = IF Holds(d)
                THEN [local EXCEPT !.state = "queued", !.claim = None,
                      !.nextAt = now + Backoff]
                ELSE local
    /\ Goto(d, "idle")
    /\ UNCHANGED <<now, copies, subs, held, pushed, verdict, plan>>

\* outbox_fail, only by the claim's holder.
Fail(d) ==
    /\ pc[d] = "fail"
    /\ local' = IF Holds(d)
                THEN [local EXCEPT !.state = "failed", !.claim = None]
                ELSE local
    /\ Goto(d, "idle")
    /\ UNCHANGED <<now, copies, subs, held, pushed, verdict, plan>>

\* The app dies (or is killed) between two steps; it starts again idle.
\* Only the database and the server remember anything.
Crash(d) ==
    /\ pc[d] # "idle"
    /\ pc' = [pc EXCEPT ![d] = "idle"]
    /\ held' = [held EXCEPT ![d] = None]
    /\ pushed' = [pushed EXCEPT ![d] = None]
    /\ plan' = [plan EXCEPT ![d] = NoPlan]
    /\ UNCHANGED <<now, local, copies, subs, verdict>>

-----------------------------------------------------------------------------
(* Everything else.                                                        *)

\* Time passes. With SubmitAtOnce, not while a renewed send waits to go.
Tick ==
    /\ now < MaxTime
    /\ SubmitAtOnce => \A d \in Drains : pc[d] # "submit"
    /\ now' = now + 1
    /\ UNCHANGED <<local, copies, subs, pc, held, pushed, verdict, plan>>

\* Another app cancels a pending submission (#240); or it goes final.
Cancel ==
    \E i \in 1..Len(subs) :
        /\ subs[i].status = "pending"
        /\ \/ subs' = [subs EXCEPT ![i].status = "canceled"]
           \/ subs' = [subs EXCEPT ![i].status = "final"]
        /\ UNCHANGED <<now, local, copies, pc, held, pushed, verdict, plan>>

\* The user retries a failed message.
Retry ==
    /\ local.state = "failed"
    /\ local' = [local EXCEPT !.state = "queued", !.nextAt = now]
    /\ UNCHANGED <<now, copies, subs, pc, held, pushed, verdict, plan>>

Next ==
    \/ \E d \in Drains :
        \/ Claim(d) \/ Load(d) \/ Check(d) \/ Decide(d) \/ From(d)
        \/ Push(d) \/ Synced(d) \/ Drop(d) \/ Renew(d) \/ Submit(d) \/ Discard(d)
        \/ Requeue(d) \/ Fail(d) \/ Crash(d)
    \/ Tick \/ Cancel \/ Retry

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* What must hold.                                                         *)

Live == {i \in 1..Len(subs) : subs[i].status # "canceled"}

\* Never sent twice: at most one submission isn't canceled. (A retry after
\* a cancellation sends again, which the user asked for.)
SentOnce == Cardinality(Live) <= 1

\* A message leaves the outbox only once it was submitted.
NeverLost == local.state = "gone" => Len(subs) > 0

\* A message shown failed wasn't sent: nothing of it is live.
FailedIsUnsent == local.state = "failed" => Live = {}

TypeOK ==
    /\ now \in 0..MaxTime
    /\ local.state \in States
    /\ SyncOf(local) \in {"local", "behind", "synced"}
    /\ copies \in [CopyIds -> {"none", "draft", "sent"}]
    /\ pc \in [Drains -> {"idle", "load", "check", "decide", "from", "push",
                          "synced", "drop", "renew", "submit", "discard", "requeue",
                          "fail"}]

\* Bounds the model: a few submissions are enough to see a second one.
Bounded == Len(subs) <= 3
=============================================================================
