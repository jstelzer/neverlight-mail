--------------------------------- MODULE Drafts --------------------------------
(***************************************************************************)
(* Drafts sync (hardening, #296): one draft, edited on devices that each  *)
(* keep it in their own drafts db, copied to the server's Drafts mailbox. *)
(*                                                                         *)
(* It follows crates/core/src/drafts/sync.rs and store/draft_sync.rs:     *)
(* - push: the plan (the draft's content, its updated_at, the recorded    *)
(*   server copy); Email/set creating the new copy and destroying the     *)
(*   recorded one in one request (a copy already gone is fine); then      *)
(*   mark_draft_synced: the draft discarded -> destroy the new copy;      *)
(*   synced_at already >= this push's -> stale, destroy the new copy;     *)
(*   else record it, and destroy the copy it superseded if that isn't the *)
(*   one this push replaced (an overlapping push's).                      *)
(* - send (send.rs): a push, then submit the copy push returned (moved to *)
(*   Sent), then the local draft deleted. Compose is closed: no edits.    *)
(* - discard: the local draft deleted, then its recorded copy destroyed.  *)
(* - import (resume): a Drafts copy fetched, then saved as a local draft  *)
(*   synced to it.                                                        *)
(*                                                                         *)
(* Any request can fail before reaching the server, or reach it and lose  *)
(* its reply; a process can die between any two steps. Both are an Abort  *)
(* of the operation at any step: the steps done stay done.                *)
(*                                                                         *)
(* Content is a version; each edit makes a new one from the device's, so  *)
(* anc[v] is v and every version it was edited from.                      *)
(*                                                                         *)
(* Run (Java and tla2tools.jar; not in CI, #298):                         *)
(*   java -cp tla2tools.jar tlc2.TLC -workers auto -config Drafts.cfg Drafts.tla *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Devices,     \* devices with a drafts db
    Slots,       \* operations in flight at once per device (pushes overlap)
    MaxVersions, \* edits, in all (bounds the model)
    MaxCopies,   \* server copies made, in all (bounds the model)
    MaxClock,    \* local saves and imports, in all (bounds the model)
    Fails,       \* the steps an operation can stop at (failed, reply lost, died)
    DestroyOnlyDrafts \* a copy is destroyed only while it's still a draft in Drafts
                      \* (checked first); else it was sent

None == 0
Copies == 1..MaxCopies
Versions == 1..MaxVersions
Ops == Devices \X Slots
First == CHOOSE d \in Devices : TRUE

VARIABLES
    box,      \* each copy: "none" (not made), "drafts", "sent", "gone"
    cver,     \* each copy's content
    sentEver, \* copies ever sent
    nextCopy, nextVer, clock,
    anc,      \* each version's ancestry
    has,      \* each device: has a local draft
    ver,      \* its content
    upd,      \* its updated_at
    rec,      \* its recorded server copy, or None
    at,       \* its synced_at (0: never)
    ended,    \* versions the user sent or discarded
    told,     \* copies the user was told were left (Discarded::ServerCopyLeft)
    pc,       \* each operation's next step
    sending,  \* each operation: a send
    pver, pupd, prepl, pnew, pother

vars == <<box, cver, sentEver, nextCopy, nextVer, clock, anc, has, ver, upd, rec,
          at, ended, told, pc, sending, pver, pupd, prepl, pnew, pother>>
local == <<has, ver, upd, rec, at>>
server == <<box, cver, sentEver, nextCopy, told>>
op == <<pc, sending, pver, pupd, prepl, pnew, pother>>

Init ==
    /\ box = [c \in Copies |-> "none"]
    /\ cver = [c \in Copies |-> None]
    /\ sentEver = {}
    /\ nextCopy = 1 /\ nextVer = 2 /\ clock = 1
    /\ anc = [v \in Versions |-> IF v = 1 THEN {1} ELSE {}]
    \* The draft starts on one device, never pushed.
    /\ has = [d \in Devices |-> d = First]
    /\ ver = [d \in Devices |-> IF d = First THEN 1 ELSE None]
    /\ upd = [d \in Devices |-> IF d = First THEN 1 ELSE 0]
    /\ rec = [d \in Devices |-> None]
    /\ at = [d \in Devices |-> 0]
    /\ ended = {}
    /\ told = {}
    /\ pc = [o \in Ops |-> "idle"]
    /\ sending = [o \in Ops |-> FALSE]
    /\ pver = [o \in Ops |-> None]
    /\ pupd = [o \in Ops |-> 0]
    /\ prepl = [o \in Ops |-> None]
    /\ pnew = [o \in Ops |-> None]
    /\ pother = [o \in Ops |-> None]

Synced(d) == rec[d] # None /\ at[d] >= upd[d]
SendingOn(d) == \E s \in Slots : pc[<<d, s>>] # "idle" /\ sending[<<d, s>>]
Set(f, o, v) == [f EXCEPT ![o] = v]
Go(o, step) == pc' = Set(pc, o, step)
Destroyable == IF DestroyOnlyDrafts THEN {"drafts"} ELSE {"drafts", "sent"}
Gone(c) == IF c # None /\ box[c] \in Destroyable
           THEN box' = Set(box, c, "gone") ELSE UNCHANGED box

-----------------------------------------------------------------------------
(* The user                                                               *)

Edit(d) ==
    /\ has[d] /\ ~SendingOn(d) /\ nextVer <= MaxVersions
    /\ anc' = Set(anc, nextVer, anc[ver[d]] \cup {nextVer})
    /\ ver' = Set(ver, d, nextVer)
    /\ nextVer' = nextVer + 1
    /\ clock' = clock + 1
    /\ upd' = Set(upd, d, clock + 1)
    /\ UNCHANGED <<server, has, rec, at, ended, op>>

\* discard: the local draft goes at once; its copy is destroyed next.
Discard(o) ==
    LET d == o[1] IN
    /\ pc[o] = "idle" /\ has[d] /\ ~SendingOn(d)
    /\ has' = Set(has, d, FALSE)
    /\ rec' = Set(rec, d, None)
    /\ ended' = ended \cup {ver[d]}
    /\ pnew' = Set(pnew, o, rec[d])
    /\ Go(o, "discardDestroy")
    /\ UNCHANGED <<server, nextVer, clock, anc, ver, upd, at, sending, pver, pupd, prepl, pother>>

DiscardDestroy(o) ==
    /\ pc[o] = "discardDestroy"
    /\ Gone(pnew[o])
    /\ Go(o, "idle")
    /\ UNCHANGED <<cver, sentEver, nextCopy, told, nextVer, clock, anc, local, ended,
                   sending, pver, pupd, prepl, pnew, pother>>

\* resume: a Drafts copy this device has no draft for, fetched ...
ImportGet(o) ==
    LET d == o[1] IN
    /\ pc[o] = "idle" /\ ~has[d]
    /\ \E c \in Copies :
        /\ box[c] = "drafts"
        /\ pnew' = Set(pnew, o, c)
        /\ pver' = Set(pver, o, cver[c])
    /\ Go(o, "importSave")
    /\ UNCHANGED <<server, nextVer, clock, anc, local, ended, sending, pupd, prepl, pother>>

\* ... and saved, synced to it (unless a draft here has it by now).
ImportSave(o) ==
    LET d == o[1] IN
    /\ pc[o] = "importSave"
    /\ IF has[d] /\ rec[d] = pnew[o]
       THEN UNCHANGED <<local, clock>>
       ELSE /\ ~has[d]
            /\ has' = Set(has, d, TRUE)
            /\ ver' = Set(ver, d, pver[o])
            /\ clock' = clock + 1
            /\ upd' = Set(upd, d, clock + 1)
            /\ at' = Set(at, d, clock + 1)
            /\ rec' = Set(rec, d, pnew[o])
    /\ Go(o, "idle")
    /\ UNCHANGED <<server, nextVer, anc, ended, sending, pver, pupd, prepl, pnew, pother>>

-----------------------------------------------------------------------------
(* push, and send's push                                                  *)

\* draft_push_plan. A synced draft isn't pushed; a send of one submits its
\* copy.
Plan(o, isSend) ==
    LET d == o[1] IN
    /\ pc[o] = "idle" /\ has[d]
    /\ isSend => ~SendingOn(d)
    /\ IF Synced(d)
       THEN /\ isSend
            /\ pother' = Set(pother, o, rec[d])
            /\ Go(o, "submit")
            /\ UNCHANGED <<pver, pupd, prepl>>
       ELSE /\ pver' = Set(pver, o, ver[d])
            /\ pupd' = Set(pupd, o, upd[d])
            /\ prepl' = Set(prepl, o, rec[d])
            /\ Go(o, "create")
            /\ UNCHANGED pother
    /\ sending' = Set(sending, o, isSend)
    /\ UNCHANGED <<server, nextVer, clock, anc, local, ended, pnew>>

\* Email/set: create the new copy, destroy the replaced one (any mailbox:
\* Email/set destroy doesn't look where it is).
Create(o) ==
    /\ pc[o] = "create" /\ nextCopy <= MaxCopies
    /\ LET c == nextCopy IN
       /\ box' = [x \in Copies |->
                    IF x = c THEN "drafts"
                    ELSE IF x = prepl[o] /\ box[x] \in Destroyable THEN "gone"
                    ELSE box[x]]
       /\ cver' = Set(cver, c, pver[o])
       /\ nextCopy' = c + 1
       /\ pnew' = Set(pnew, o, c)
    /\ Go(o, "mark")
    /\ UNCHANGED <<sentEver, told, nextVer, clock, anc, local, ended, sending, pver, pupd, prepl, pother>>

\* mark_draft_synced, and what follows from it.
Mark(o) ==
    LET d == o[1] IN
    /\ pc[o] = "mark"
    /\ IF ~has[d]
       THEN \* Gone: destroy the new copy; a send stops (NoDraft).
            /\ Go(o, "destroyNew")
            /\ pother' = Set(pother, o, None)
            /\ UNCHANGED <<rec, at>>
       ELSE IF at[d] >= pupd[o]
       THEN \* Stale: destroy the new copy; a send submits the recorded one.
            /\ Go(o, "destroyNew")
            /\ pother' = Set(pother, o, rec[d])
            /\ UNCHANGED <<rec, at>>
       ELSE /\ rec' = Set(rec, d, pnew[o])
            /\ at' = Set(at, d, pupd[o])
            /\ IF rec[d] # None /\ rec[d] # prepl[o]
               THEN /\ pother' = Set(pother, o, rec[d])
                    /\ Go(o, "destroyStray")
               ELSE /\ pother' = Set(pother, o, pnew[o])
                    /\ Go(o, IF sending[o] THEN "submit" ELSE "idle")
    /\ UNCHANGED <<server, nextVer, clock, anc, has, ver, upd, ended, sending, pver, pupd,
                   prepl, pnew>>

DestroyNew(o) ==
    /\ pc[o] = "destroyNew"
    /\ Gone(pnew[o])
    /\ Go(o, IF sending[o] /\ pother[o] # None THEN "submit" ELSE "idle")
    /\ UNCHANGED <<cver, sentEver, nextCopy, told, nextVer, clock, anc, local, ended, sending,
                   pver, pupd, prepl, pnew, pother>>

DestroyStray(o) ==
    /\ pc[o] = "destroyStray"
    /\ Gone(pother[o])
    /\ pother' = Set(pother, o, pnew[o])
    /\ Go(o, IF sending[o] THEN "submit" ELSE "idle")
    /\ UNCHANGED <<cver, sentEver, nextCopy, told, nextVer, clock, anc, local, ended, sending,
                   pver, pupd, prepl, pnew>>

\* EmailSubmission/set with onSuccessUpdateEmail: the copy moves to Sent.
\* One that's gone isn't sent (an error; the outbox tries again later).
Submit(o) ==
    /\ pc[o] = "submit"
    /\ LET c == pother[o] IN
       IF box[c] = "drafts"
       THEN /\ box' = Set(box, c, "sent")
            /\ sentEver' = sentEver \cup {c}
            /\ ended' = ended \cup {cver[c]}
            /\ Go(o, "deleteLocal")
       ELSE /\ Go(o, "idle")
            /\ UNCHANGED <<box, sentEver, ended>>
    /\ UNCHANGED <<cver, nextCopy, told, nextVer, clock, anc, local, sending, pver, pupd, prepl,
                   pnew, pother>>

DeleteLocal(o) ==
    LET d == o[1] IN
    /\ pc[o] = "deleteLocal"
    /\ has' = Set(has, d, FALSE)
    /\ rec' = Set(rec, d, None)
    /\ Go(o, "idle")
    /\ UNCHANGED <<server, nextVer, clock, anc, ver, upd, at, ended, sending, pver, pupd,
                   prepl, pnew, pother>>

\* A request that fails, a reply lost, the process gone: the operation
\* stops where it is.
Abort(o) ==
    /\ pc[o] \in Fails
    /\ Go(o, "idle")
    \* A discard whose destroy failed says the copy is left.
    /\ told' = IF pc[o] = "discardDestroy" /\ pnew[o] # None
               THEN told \cup {pnew[o]} ELSE told
    /\ UNCHANGED <<box, cver, sentEver, nextCopy, nextVer, clock, anc, local, ended,
                   sending, pver, pupd, prepl, pnew, pother>>

Next ==
    \/ \E d \in Devices : Edit(d)
    \/ \E o \in Ops :
        \/ Discard(o) \/ DiscardDestroy(o) \/ ImportGet(o) \/ ImportSave(o)
        \/ Plan(o, FALSE) \/ Plan(o, TRUE) \/ Create(o) \/ Mark(o)
        \/ DestroyNew(o) \/ DestroyStray(o) \/ Submit(o) \/ DeleteLocal(o) \/ Abort(o)

Spec == Init /\ [][Next]_vars

\* For TLC: the bound.
Bounded == clock <= MaxClock

-----------------------------------------------------------------------------
(* Properties, once nothing is in flight and every draft is pushed        *)

Settled ==
    /\ \A o \in Ops : pc[o] = "idle"
    /\ \A d \in Devices : has[d] => Synced(d)

InDrafts == {c \in Copies : box[c] = "drafts"}

\* No server copy is left that no draft here holds.
NoOrphans ==
    Settled => \A c \in InDrafts \ told : \E d \in Devices : has[d] /\ rec[d] = c

\* One copy of the draft in Drafts.
OneCopy == Settled => Cardinality(InDrafts \ told) <= 1

\* Each device's text is on the server (in a copy, or one edited from it),
\* or the user sent or discarded it (or one edited from it).
Covered(v) ==
    \/ \E c \in Copies : box[c] \in {"drafts", "sent"} /\ v \in anc[cver[c]]
    \/ \E e \in ended : v \in anc[e]
NoLostEdit == Settled => \A d \in Devices : has[d] => Covered(ver[d])

\* Nothing the user sent or discarded is back in Drafts, unless edited
\* since.
NoResurrection ==
    Settled => \A c \in InDrafts \ told : \A e \in ended : cver[c] \notin anc[e]

\* A sent message stays in Sent.
SentStays == \A c \in sentEver : box[c] = "sent"
=============================================================================
