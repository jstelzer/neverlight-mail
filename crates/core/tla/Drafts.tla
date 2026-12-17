--------------------------------- MODULE Drafts --------------------------------
(***************************************************************************)
(* Drafts sync (hardening, #296): one draft, edited on devices that each  *)
(* keep it in their own drafts db, copied to the server's Drafts mailbox. *)
(*                                                                         *)
(* It follows crates/core/src/drafts/sync.rs and store/draft_sync.rs.     *)
(* Before #296 (Sweep FALSE):                                             *)
(* - push: the plan (the draft's content, its updated_at, the recorded    *)
(*   server copy); Email/set creating the new copy and destroying the     *)
(*   recorded one in one request; then mark_draft_synced: the draft       *)
(*   discarded -> destroy the new copy; synced_at already >= this push's  *)
(*   -> stale, destroy the new copy; else record it, and destroy the copy *)
(*   it superseded if that isn't the one this push replaced.              *)
(* - send (send.rs): a push, then submit the copy push returned (moved to *)
(*   Sent), then the local draft deleted. Compose is closed: no edits.    *)
(* - discard: the local draft deleted, then its recorded copy destroyed.  *)
(* - import (resume): a Drafts copy fetched, then saved as a local draft  *)
(*   synced to it.                                                        *)
(* With #296 (Sweep TRUE, drafts/sweep.rs): a copy is known as its local  *)
(* draft's (tag: the draft_id; an import makes a new draft) by a random   *)
(* Message-ID noted before its create (store/draft_copies.rs: pending).   *)
(* A push first reads the copy it replaces (PreCheck: sent -> "already    *)
(* sent"); its create destroys nothing; once marked, it reads which       *)
(* copies to remove (the replaced and superseded ones, and its draft's    *)
(* own other copies no newer than it), keeps those still drafts, and      *)
(* destroys them in one Email/set with ifInState the state it read        *)
(* (CheckedDestroy; on a mismatch it reads again). A note outlives its    *)
(* draft until swept, so a later push sweeps a synced draft, and          *)
(* push_pending a discarded or sent one's (SweepGone). A send sweeps its  *)
(* draft's other copies before deleting it; a discard all of them.        *)
(*                                                                         *)
(* Any request can fail before reaching the server, or reach it and lose  *)
(* its reply; a process can die between any two steps. Both are an Abort  *)
(* of the operation at a step in Fails: the steps done stay done.         *)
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
    MaxTags,     \* Message-IDs made (the first draft and each import)
    Fails,       \* the steps an operation can stop at (failed, reply lost, died)
    DestroyOnlyDrafts, \* (Sweep FALSE) a copy is destroyed only while it's a draft
    Sweep,       \* the #296 push, above
    CheckedDestroy \* (Sweep) the destroy carries ifInState

None == 0
Copies == 1..MaxCopies
Versions == 1..MaxVersions
Ops == Devices \X Slots
First == CHOOSE d \in Devices : TRUE

VARIABLES
    \* The server
    box,      \* each copy: "none" (not made), "drafts", "sent", "gone"
    cver,     \* each copy's content
    cown,     \* each copy's tag (its local draft's Message-ID)
    cupd,     \* each copy's push's updated_at
    sentEver, \* copies ever sent
    nextCopy,
    estate,   \* the account's Email state
    \* Each device's local draft
    has, ver, upd, rec, at,
    tag,      \* its Message-ID
    \* The user, and bookkeeping
    pending,  \* each Message-ID: the newest push's updated_at whose create isn't
              \* swept yet, or 0; kept after its draft is gone (sent, discarded)
    nextVer, clock, nextTag,
    anc,      \* each version's ancestry
    ended,    \* versions the user sent or discarded
    endedTags, \* the drafts (by tag) the user sent or discarded
    toldSent, \* the drafts (by tag) a push found already sent, and said so
    told,     \* copies the user was told were left (Discarded::ServerCopyLeft)
    \* Each operation
    pc, sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate

Tags == 1..MaxTags
srv == <<box, cver, cown, cupd, sentEver, nextCopy, estate>>
loc == <<has, ver, upd, rec, at, tag, pending>>
usr == <<nextVer, clock, nextTag, anc, ended, endedTags, toldSent, told>>
op == <<pc, sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>
vars == <<srv, loc, usr, op>>

Init ==
    /\ box = [c \in Copies |-> "none"]
    /\ cver = [c \in Copies |-> None]
    /\ cown = [c \in Copies |-> None]
    /\ cupd = [c \in Copies |-> 0]
    /\ sentEver = {} /\ nextCopy = 1 /\ estate = 0
    \* The draft starts on one device, never pushed.
    /\ has = [d \in Devices |-> d = First]
    /\ ver = [d \in Devices |-> IF d = First THEN 1 ELSE None]
    /\ upd = [d \in Devices |-> IF d = First THEN 1 ELSE 0]
    /\ rec = [d \in Devices |-> None]
    /\ at = [d \in Devices |-> 0]
    /\ tag = [d \in Devices |-> IF d = First THEN 1 ELSE None]
    /\ pending = [t \in Tags |-> 0]
    /\ nextVer = 2 /\ clock = 1 /\ nextTag = 2
    /\ anc = [v \in Versions |-> IF v = 1 THEN {1} ELSE {}]
    /\ ended = {} /\ endedTags = {} /\ toldSent = {} /\ told = {}
    /\ pc = [o \in Ops |-> "idle"]
    /\ sending = [o \in Ops |-> FALSE]
    /\ pver = [o \in Ops |-> None]
    /\ pupd = [o \in Ops |-> 0]
    /\ ptag = [o \in Ops |-> None]
    /\ prepl = [o \in Ops |-> None]
    /\ pnew = [o \in Ops |-> None]
    /\ pother = [o \in Ops |-> None]
    /\ pkill = [o \in Ops |-> {}]
    /\ pstate = [o \in Ops |-> 0]

Synced(d) == rec[d] # None /\ at[d] >= upd[d]
SendingOn(d) == \E s \in Slots : pc[<<d, s>>] # "idle" /\ sending[<<d, s>>]
\* The operation's draft is still there (a discard and an import make
\* another).
Mine(o) == has[o[1]] /\ tag[o[1]] = ptag[o]
Set(f, o, v) == [f EXCEPT ![o] = v]
Go(o, step) == pc' = Set(pc, o, step)
Max(a, b) == IF a > b THEN a ELSE b
\* No create for draft t can still land: no operation of it is before its
\* create. In code, a push whose create fails notes its copy again, so a
\* sweep that dropped the note meanwhile doesn't lose it.
Landed(t, self) ==
    \A p \in Ops \ {self} : ~(ptag[p] = t /\ pc[p] \in {"precheck", "create"})
\* A sweep of t up to updated_at u (0: all of it) is done.
Swept(t, u, self) ==
    pending' = IF Landed(t, self) /\ (u = 0 \/ pending[t] <= u)
               THEN Set(pending, t, 0) ELSE pending

\* Email/set destroy: it doesn't look where a copy is.
Destroy(cs) ==
    LET hit == {c \in cs : box[c] \in {"drafts", "sent"}} IN
    /\ box' = [c \in Copies |-> IF c \in hit THEN "gone" ELSE box[c]]
    /\ estate' = IF hit = {} THEN estate ELSE estate + 1
\* Before #296's sweep: one copy, checked first with DestroyOnlyDrafts.
Destroyable == IF DestroyOnlyDrafts THEN {"drafts"} ELSE {"drafts", "sent"}
DestroyOne(c) ==
    IF c # None /\ box[c] \in Destroyable THEN Destroy({c})
    ELSE UNCHANGED <<box, estate>>

-----------------------------------------------------------------------------
(* The user                                                               *)

Edit(d) ==
    /\ has[d] /\ ~SendingOn(d) /\ nextVer <= MaxVersions
    /\ anc' = Set(anc, nextVer, anc[ver[d]] \cup {nextVer})
    /\ ver' = Set(ver, d, nextVer)
    /\ nextVer' = nextVer + 1
    /\ clock' = clock + 1
    /\ upd' = Set(upd, d, clock + 1)
    /\ UNCHANGED <<srv, has, rec, at, tag, pending, nextTag, ended, endedTags, toldSent, told,
                   op>>

\* discard: the local draft goes at once; its copies are destroyed next.
Discard(o) ==
    LET d == o[1] IN
    /\ pc[o] = "idle" /\ has[d] /\ ~SendingOn(d)
    /\ has' = Set(has, d, FALSE)
    /\ rec' = Set(rec, d, None)
    /\ ended' = ended \cup {ver[d]}
    /\ endedTags' = endedTags \cup {tag[d]}
    /\ pnew' = Set(pnew, o, rec[d])
    /\ ptag' = Set(ptag, o, tag[d])
    /\ Go(o, IF Sweep THEN "discardCheck" ELSE "discardDestroy")
    /\ UNCHANGED <<srv, ver, upd, at, tag, pending, nextVer, clock, nextTag, anc, toldSent,
                   told, sending, pver, pupd, prepl, pother, pkill, pstate>>

DiscardDestroy(o) ==
    /\ pc[o] = "discardDestroy"
    /\ DestroyOne(pnew[o])
    /\ Go(o, "idle")
    /\ UNCHANGED <<cver, cown, cupd, sentEver, nextCopy, loc, usr,
                   sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

\* resume: a Drafts copy this device has no draft for, fetched ...
ImportGet(o) ==
    LET d == o[1] IN
    /\ pc[o] = "idle" /\ ~has[d]
    /\ \E c \in Copies :
        /\ box[c] = "drafts"
        /\ pnew' = Set(pnew, o, c)
        /\ pver' = Set(pver, o, cver[c])
    /\ Go(o, "importSave")
    /\ UNCHANGED <<srv, loc, usr, sending, pupd, ptag, prepl, pother, pkill, pstate>>

\* ... and saved, synced to it, with a Message-ID of its own.
ImportSave(o) ==
    LET d == o[1] IN
    /\ pc[o] = "importSave"
    /\ ~has[d] /\ nextTag <= MaxTags
    /\ has' = Set(has, d, TRUE)
    /\ ver' = Set(ver, d, pver[o])
    /\ clock' = clock + 1
    /\ upd' = Set(upd, d, clock + 1)
    /\ at' = Set(at, d, clock + 1)
    /\ rec' = Set(rec, d, pnew[o])
    /\ tag' = Set(tag, d, nextTag)
    /\ nextTag' = nextTag + 1
    /\ Go(o, "idle")
    /\ UNCHANGED <<srv, pending, nextVer, anc, ended, endedTags, toldSent, told,
                   sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

-----------------------------------------------------------------------------
(* push, and send's push                                                  *)

\* draft_push_plan. A synced draft isn't pushed: a send submits its copy,
\* and (Sweep) a push only sweeps, if a create is unswept.
Plan(o, isSend) ==
    LET d == o[1] IN
    /\ pc[o] = "idle" /\ has[d]
    /\ isSend => ~SendingOn(d)
    /\ ptag' = Set(ptag, o, tag[d])
    /\ sending' = Set(sending, o, isSend)
    /\ IF Synced(d)
       THEN IF isSend
            THEN /\ pother' = Set(pother, o, rec[d])
                 /\ Go(o, "submit")
                 /\ UNCHANGED <<pver, pupd, prepl, pnew, pending>>
            ELSE /\ Sweep /\ pending[tag[d]] # 0
                 /\ pnew' = Set(pnew, o, rec[d])
                 /\ pupd' = Set(pupd, o, at[d])
                 /\ prepl' = Set(prepl, o, None)
                 /\ pother' = Set(pother, o, None)
                 /\ Go(o, "check")
                 /\ UNCHANGED <<pver, pending>>
       ELSE /\ pver' = Set(pver, o, ver[d])
            /\ pupd' = Set(pupd, o, upd[d])
            /\ prepl' = Set(prepl, o, rec[d])
            /\ pending' = IF Sweep THEN Set(pending, tag[d], Max(pending[tag[d]], upd[d]))
                          ELSE pending
            /\ Go(o, IF Sweep /\ rec[d] # None THEN "precheck" ELSE "create")
            /\ UNCHANGED <<pnew, pother>>
    /\ UNCHANGED <<srv, has, ver, upd, rec, at, tag, usr, pkill, pstate>>

\* (Sweep) Email/get of the copy it replaces, first: sent, and the app says
\* so before anything else is done (the edit stays a draft).
PreCheck(o) ==
    /\ pc[o] = "precheck"
    /\ toldSent' = IF box[prepl[o]] = "sent" THEN toldSent \cup {ptag[o]} ELSE toldSent
    /\ Go(o, "create")
    /\ UNCHANGED <<srv, loc, nextVer, clock, nextTag, anc, ended, endedTags, told,
                   sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

\* Email/set: create the new copy (before #296, destroying the replaced one
\* in the same request).
Create(o) ==
    /\ pc[o] = "create" /\ nextCopy <= MaxCopies
    /\ LET c == nextCopy
           gone == IF ~Sweep /\ prepl[o] # None /\ box[prepl[o]] \in Destroyable
                   THEN {prepl[o]} ELSE {}
       IN
       /\ box' = [x \in Copies |->
                    IF x = c THEN "drafts" ELSE IF x \in gone THEN "gone" ELSE box[x]]
       /\ cver' = Set(cver, c, pver[o])
       /\ cown' = Set(cown, c, ptag[o])
       /\ cupd' = Set(cupd, c, pupd[o])
       /\ nextCopy' = c + 1
       /\ estate' = estate + 1
       /\ pnew' = Set(pnew, o, c)
    /\ toldSent' = IF DestroyOnlyDrafts /\ prepl[o] # None /\ box[prepl[o]] = "sent"
                   THEN toldSent \cup {ptag[o]} ELSE toldSent
    /\ Go(o, "mark")
    /\ UNCHANGED <<sentEver, loc, nextVer, clock, nextTag, anc, ended, endedTags, told,
                   sending, pver, pupd, ptag, prepl, pother, pkill, pstate>>

\* mark_draft_synced, and what follows from it.
Mark(o) ==
    LET d == o[1] IN
    /\ pc[o] = "mark"
    /\ IF ~Mine(o)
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
            /\ IF Sweep
               THEN /\ pother' = Set(pother, o, rec[d])
                    /\ Go(o, "check")
               ELSE IF rec[d] # None /\ rec[d] # prepl[o]
               THEN /\ pother' = Set(pother, o, rec[d])
                    /\ Go(o, "destroyStray")
               ELSE /\ pother' = Set(pother, o, pnew[o])
                    /\ Go(o, IF sending[o] THEN "submit" ELSE "idle")
    /\ UNCHANGED <<srv, has, ver, upd, tag, pending, usr,
                   sending, pver, pupd, ptag, prepl, pnew, pkill, pstate>>

AfterNew(o) == IF sending[o] /\ pother[o] # None THEN "submit" ELSE "idle"

DestroyNew(o) ==
    /\ pc[o] = "destroyNew"
    /\ IF Sweep
       THEN \* Checked like any other: it may have been resumed and sent.
            /\ pkill' = Set(pkill, o, IF box[pnew[o]] = "drafts" THEN {pnew[o]} ELSE {})
            /\ pstate' = Set(pstate, o, estate)
            /\ Go(o, "newCleanup")
            /\ UNCHANGED <<box, estate>>
       ELSE /\ Destroy({pnew[o]})
            /\ Go(o, AfterNew(o))
            /\ UNCHANGED <<pkill, pstate>>
    /\ UNCHANGED <<cver, cown, cupd, sentEver, nextCopy, loc, usr,
                   sending, pver, pupd, ptag, prepl, pnew, pother>>

DestroyStray(o) ==
    /\ pc[o] = "destroyStray"
    /\ DestroyOne(pother[o])
    /\ pother' = Set(pother, o, pnew[o])
    /\ Go(o, IF sending[o] THEN "submit" ELSE "idle")
    /\ UNCHANGED <<cver, cown, cupd, sentEver, nextCopy, loc, usr,
                   sending, pver, pupd, ptag, prepl, pnew, pkill, pstate>>

\* (Sweep) What to remove, read in one request: the replaced and superseded
\* copies (Email/get), and the draft's own copies (Email/query by its
\* Message-ID), each kept only if still a draft in Drafts.
Check(o, kill, next) ==
    /\ pkill' = Set(pkill, o, {c \in kill : box[c] = "drafts"})
    /\ pstate' = Set(pstate, o, estate)
    /\ Go(o, next)
    /\ UNCHANGED <<srv, loc, nextVer, clock, nextTag, anc, ended, endedTags, told,
                   sending, pver, pupd, ptag, prepl, pnew, pother>>

\* The copy it replaced or superseded was sent: the app says so, and the
\* edit stays a draft.
PushCheck(o) ==
    /\ pc[o] = "check"
    /\ Check(o, {c \in Copies : c # pnew[o] /\
                    (c \in {prepl[o], pother[o]} \/ (cown[c] = ptag[o] /\ cupd[c] <= pupd[o]))},
             "cleanup")
    /\ toldSent' = IF \E c \in {prepl[o], pother[o]} \ {None} : box[c] = "sent"
                   THEN toldSent \cup {ptag[o]} ELSE toldSent

\* Destroy them, with ifInState (CheckedDestroy): on a mismatch, read again.
Retry(o, step) ==
    /\ CheckedDestroy /\ estate # pstate[o]
    /\ Go(o, step)
    /\ UNCHANGED <<srv, loc, usr, sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>
Cleaned(o) == ~CheckedDestroy \/ estate = pstate[o]

NewCleanup(o) ==
    /\ pc[o] = "newCleanup"
    /\ \/ Retry(o, "destroyNew")
       \/ /\ Cleaned(o)
          /\ Destroy(pkill[o])
          /\ Go(o, AfterNew(o))
          /\ UNCHANGED <<cver, cown, cupd, sentEver, nextCopy, loc, usr,
                         sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

PushCleanup(o) ==
    LET d == o[1] IN
    /\ pc[o] = "cleanup"
    /\ \/ Retry(o, "check")
       \/ /\ Cleaned(o)
          /\ Destroy(pkill[o])
          \* Swept up to this push: the note goes unless a newer create made it.
          /\ Swept(ptag[o], Max(pupd[o], 1), o)
          /\ pother' = Set(pother, o, pnew[o])
          /\ Go(o, IF sending[o] THEN "submit" ELSE "idle")
          /\ UNCHANGED <<cver, cown, cupd, sentEver, nextCopy, has, ver, upd, rec, at, tag,
                         usr, sending, pver, pupd, ptag, prepl, pnew, pkill, pstate>>

\* EmailSubmission/set with onSuccessUpdateEmail: the copy moves to Sent.
\* One that's gone isn't sent (an error; the outbox tries again later).
Submit(o) ==
    /\ pc[o] = "submit"
    /\ LET c == pother[o] IN
       IF box[c] = "drafts"
       THEN /\ box' = Set(box, c, "sent")
            /\ sentEver' = sentEver \cup {c}
            /\ estate' = estate + 1
            /\ ended' = ended \cup {cver[c]}
            /\ endedTags' = endedTags \cup {ptag[o]}
            /\ Go(o, IF Sweep THEN "sentCheck" ELSE "deleteLocal")
       ELSE /\ Go(o, "idle")
            /\ UNCHANGED <<box, sentEver, estate, ended, endedTags>>
    /\ UNCHANGED <<cver, cown, cupd, nextCopy, loc, nextVer, clock, nextTag, anc, toldSent,
                   told, sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

\* (Sweep) Sent: the draft's other copies go, then the draft.
SentCheck(o) ==
    /\ pc[o] = "sentCheck"
    /\ Check(o, {c \in Copies : cown[c] = ptag[o] /\ c # pother[o]}, "sentCleanup")
    /\ UNCHANGED toldSent

SentCleanup(o) ==
    /\ pc[o] = "sentCleanup"
    /\ \/ Retry(o, "sentCheck")
       \/ /\ Cleaned(o)
          /\ Destroy(pkill[o])
          /\ Swept(ptag[o], 0, o)
          /\ Go(o, "deleteLocal")
          /\ UNCHANGED <<cver, cown, cupd, sentEver, nextCopy, has, ver, upd, rec, at, tag, usr,
                         sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

DeleteLocal(o) ==
    LET d == o[1] IN
    /\ pc[o] = "deleteLocal"
    /\ has' = IF Mine(o) THEN Set(has, d, FALSE) ELSE has
    /\ rec' = IF Mine(o) THEN Set(rec, d, None) ELSE rec
    /\ Go(o, "idle")
    /\ UNCHANGED <<srv, ver, upd, at, tag, pending, usr,
                   sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

\* (Sweep) A discard: its recorded copy and every one of its own.
DiscardCheck(o) ==
    /\ pc[o] = "discardCheck"
    /\ Check(o, {c \in Copies : c = pnew[o] \/ cown[c] = ptag[o]}, "discardCleanup")
    /\ UNCHANGED toldSent

DiscardCleanup(o) ==
    /\ pc[o] = "discardCleanup"
    /\ \/ Retry(o, "discardCheck")
       \/ /\ Cleaned(o)
          /\ Destroy(pkill[o])
          /\ Swept(ptag[o], 0, o)
          /\ Go(o, "idle")
          /\ UNCHANGED <<cver, cown, cupd, sentEver, nextCopy, has, ver, upd, rec, at, tag, usr,
                         sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

\* (Sweep) A Message-ID whose draft is gone here, still noted: its copies
\* are swept later (push_pending), all of them.
SweepGone(o) ==
    /\ pc[o] = "idle"
    /\ \E t \in Tags :
        /\ pending[t] # 0 /\ \A d \in Devices : ~(has[d] /\ tag[d] = t)
        /\ ptag' = Set(ptag, o, t)
    /\ pnew' = Set(pnew, o, None)
    /\ Go(o, "discardCheck")
    /\ UNCHANGED <<srv, loc, usr, sending, pver, pupd, prepl, pother, pkill, pstate>>

\* A request that fails, a reply lost, the process gone: the operation
\* stops where it is. A discard that stops says its copies are left.
Abort(o) ==
    /\ pc[o] \in Fails
    /\ Go(o, "idle")
    /\ told' = CASE pc[o] = "discardDestroy" /\ pnew[o] # None -> told \cup {pnew[o]}
                 [] pc[o] \in {"discardCheck", "discardCleanup"} ->
                        told \cup {c \in Copies : c = pnew[o] \/ cown[c] = ptag[o]}
                 [] OTHER -> told
    /\ UNCHANGED <<srv, loc, nextVer, clock, nextTag, anc, ended, endedTags, toldSent,
                   sending, pver, pupd, ptag, prepl, pnew, pother, pkill, pstate>>

Next ==
    \/ \E d \in Devices : Edit(d)
    \/ \E o \in Ops :
        \/ Discard(o) \/ DiscardDestroy(o) \/ ImportGet(o) \/ ImportSave(o)
        \/ Plan(o, FALSE) \/ Plan(o, TRUE) \/ Create(o) \/ Mark(o)
        \/ DestroyNew(o) \/ DestroyStray(o) \/ PreCheck(o) \/ PushCheck(o) \/ PushCleanup(o)
        \/ Submit(o) \/ SentCheck(o) \/ SentCleanup(o) \/ DeleteLocal(o)
        \/ DiscardCheck(o) \/ DiscardCleanup(o) \/ SweepGone(o) \/ NewCleanup(o) \/ Abort(o)

Spec == Init /\ [][Next]_vars

\* For TLC: the bound.
Bounded == clock <= MaxClock

-----------------------------------------------------------------------------
(* Properties, once nothing is in flight and every draft is pushed        *)

Settled ==
    /\ \A o \in Ops : pc[o] = "idle"
    /\ \A d \in Devices : has[d] => Synced(d)
    /\ \A t \in Tags : pending[t] = 0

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

\* No copy of a draft the user sent or discarded (on the device that had
\* it: another device's draft is its own) is left in Drafts.
NoResurrection ==
    Settled => \A c \in InDrafts \ told : cown[c] \in endedTags => cown[c] \in toldSent

\* A sent message stays in Sent.
SentStays == \A c \in sentEver : box[c] = "sent"
=============================================================================
