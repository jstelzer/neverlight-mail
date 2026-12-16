------------------------------ MODULE Mailboxes ------------------------------
(***************************************************************************)
(* Folder sync (hardening): the cache's Mailbox state token and the       *)
(* folders it vouches for, against a server whose mailboxes are created,  *)
(* changed and destroyed.                                                  *)
(*                                                                         *)
(* It follows crates/core/src/sync.rs: sync_mailboxes reads the Mailbox   *)
(* state; with none, sync_mailboxes_full (Mailbox/get of every mailbox,   *)
(* then save_folders_and_set_state: the list replaces the cache's, absent *)
(* folders pruned, and its state, in one transaction); with one,          *)
(* sync_mailboxes_delta (Mailbox/changes; cannotCalculateChanges falls    *)
(* back to the full fetch; nothing changed: advance_state, the state       *)
(* alone; else, since #271, a full Mailbox/get saved whole with newState;  *)
(* before it, the changed mailboxes kept out of that listing upserted and  *)
(* the destroyed removed). One batch per call: hasMoreChanges is           *)
(* left for the next sync. Guarded and Listed are #271's fix; both FALSE  *)
(* are the code before it. Each request and each cache write is one step; *)
(* a process can die between any two, the server can change between any  *)
(* two.                                                                    *)
(*                                                                         *)
(* A mailbox's version counts its changes; the server's Mailbox state is  *)
(* the number of changes so far.                                           *)
(*                                                                         *)
(* Run (Java and tla2tools.jar; not in CI):                               *)
(*   java -cp tla2tools.jar tlc2.TLC -workers auto -config Mailboxes.cfg Mailboxes.tla *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS
    Boxes,       \* the account's mailboxes (each exists at the start)
    Syncs,       \* processes running sync_mailboxes
    MaxChanges,  \* changes the server makes (bounds the model)
    Guarded,     \* TRUE: a sync writes only if the Mailbox state is still
                 \* the one it read when it started (#271)
    Listed       \* TRUE: a delta with changes saves the whole listing it
                 \* fetched, as a full fetch does (#271: subfolder paths)

None == 0
NoState == -1
Kinds == {"create", "update", "destroy"}

VARIABLES
    log,      \* the server's changes, in order: [box, kind]
    state,    \* the cache's Mailbox state, or NoState
    cached,   \* each folder the cache holds: its version + 1, or None
    pc,       \* each sync's next step
    since,    \* the state each sync read when it started
    upTo,     \* the newState of each sync's Mailbox/changes
    report,   \* each sync's Mailbox/changes: the changed boxes
    gone,     \* ... and which of them it reports destroyed
    got       \* what each sync fetched: box -> version + 1, or None

vars == <<log, state, cached, pc, since, upTo, report, gone, got>>

Now == Len(log)
VersionAt(b, s) == Cardinality({i \in 1..s : log[i][1] = b})
ExistsAt(b, s) ==
    LET mine == {i \in 1..s : log[i][1] = b}
    IN mine = {} \/ log[CHOOSE i \in mine : \A j \in mine : j <= i][2] # "destroy"
ChangedBetween(s, t) == {log[i][1] : i \in (s + 1)..t}
\* Every mailbox as Mailbox/get returns it now (version + 1), or None.
Listing == [b \in Boxes |-> IF ExistsAt(b, Now) THEN VersionAt(b, Now) + 1 ELSE None]
NoGot == [b \in Boxes |-> None]

Init ==
    /\ log = <<>>
    /\ state = NoState
    /\ cached = [b \in Boxes |-> None]
    /\ pc = [p \in Syncs |-> "idle"]
    /\ since = [p \in Syncs |-> NoState]
    /\ upTo = [p \in Syncs |-> NoState]
    /\ report = [p \in Syncs |-> {}]
    /\ gone = [p \in Syncs |-> {}]
    /\ got = [p \in Syncs |-> NoGot]

Goto(p, step) == pc' = [pc EXCEPT ![p] = step]
\* Guarded, a write lands only if the state is still the one read at start.
MayWrite(p) == ~Guarded \/ state = since[p]
Done(p) ==
    /\ Goto(p, "idle")
    /\ got' = [got EXCEPT ![p] = NoGot]
    /\ report' = [report EXCEPT ![p] = {}]
    /\ gone' = [gone EXCEPT ![p] = {}]

-----------------------------------------------------------------------------

\* get_state: none means a full fetch.
Start(p) ==
    /\ pc[p] = "idle"
    /\ since' = [since EXCEPT ![p] = state]
    /\ Goto(p, IF state = NoState THEN "full" ELSE "changes")
    /\ UNCHANGED <<log, state, cached, upTo, report, gone, got>>

\* Mailbox/get of every mailbox, and its state.
Full(p) ==
    /\ pc[p] = "full"
    /\ got' = [got EXCEPT ![p] = Listing]
    /\ upTo' = [upTo EXCEPT ![p] = Now]
    /\ Goto(p, "replace")
    /\ UNCHANGED <<log, state, cached, since, report, gone>>

\* save_folders_and_set_state: the listing replaces the cache's folders.
Replace(p) ==
    /\ pc[p] = "replace"
    /\ IF MayWrite(p)
       THEN /\ cached' = got[p]
            /\ state' = upTo[p]
       ELSE UNCHANGED <<cached, state>>
    /\ Done(p)
    /\ UNCHANGED <<log, since, upTo>>

\* Mailbox/changes since the state read: what changed up to newState, and
\* which of those no longer exist there. Or cannotCalculateChanges, and the
\* full fetch instead.
Changes(p) ==
    /\ pc[p] = "changes"
    /\ \/ /\ \E t \in since[p]..Now :
                /\ upTo' = [upTo EXCEPT ![p] = t]
                /\ report' = [report EXCEPT ![p] = ChangedBetween(since[p], t)]
                /\ gone' = [gone EXCEPT ![p] =
                              {b \in ChangedBetween(since[p], t) : ~ExistsAt(b, t)}]
                /\ Goto(p, IF ChangedBetween(since[p], t) = {} THEN "same" ELSE "fetch")
       \/ /\ Goto(p, "full")
          /\ UNCHANGED <<upTo, report, gone>>
    /\ UNCHANGED <<log, state, cached, since, got>>

\* Nothing changed: advance_state, the state alone.
Same(p) ==
    /\ pc[p] = "same"
    /\ state' = IF MayWrite(p) THEN upTo[p] ELSE state
    /\ Done(p)
    /\ UNCHANGED <<log, cached, since, upTo>>

\* Every mailbox as it is now (Mailbox/get). Before #271 only the changed
\* ones not reported destroyed were kept (one destroyed since is simply not
\* there); Listed: the whole listing.
Fetch(p) ==
    /\ pc[p] = "fetch"
    /\ got' = [got EXCEPT ![p] =
                  IF Listed THEN Listing
                  ELSE [b \in Boxes |->
                      IF b \in report[p] \ gone[p] THEN Listing[b] ELSE None]]
    /\ Goto(p, "delta")
    /\ UNCHANGED <<log, state, cached, since, upTo, report, gone>>

\* The delta's write. Before #271: remove the destroyed, upsert the fetched;
\* Listed: save_folders_and_set_state, the listing replaces the cache's
\* folders, with newState.
Delta(p) ==
    /\ pc[p] = "delta"
    /\ IF MayWrite(p)
       THEN /\ cached' = IF Listed THEN got[p] ELSE [b \in Boxes |->
                  IF b \in gone[p] THEN None
                  ELSE IF got[p][b] # None THEN got[p][b] ELSE cached[b]]
            /\ state' = upTo[p]
       ELSE UNCHANGED <<cached, state>>
    /\ Done(p)
    /\ UNCHANGED <<log, since, upTo>>

\* The app dies between two steps: only the cache and the server remain.
Crash(p) ==
    /\ pc[p] # "idle"
    /\ Done(p)
    /\ UNCHANGED <<log, state, cached, since, upTo>>

\* A mailbox is created, changed (renamed, moved, its counts) or destroyed
\* on the server.
Change ==
    /\ Len(log) < MaxChanges
    /\ \E b \in Boxes, k \in Kinds :
        /\ (k = "create") = ~ExistsAt(b, Now)
        /\ log' = Append(log, <<b, k>>)
    /\ UNCHANGED <<state, cached, pc, since, upTo, report, gone, got>>

Next ==
    \/ \E p \in Syncs :
        Start(p) \/ Full(p) \/ Replace(p) \/ Changes(p) \/ Same(p)
        \/ Fetch(p) \/ Delta(p) \/ Crash(p)
    \/ Change

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* What must hold.                                                         *)

\* The cache as it should be at state s.
Should(b, s) == IF ExistsAt(b, s) THEN VersionAt(b, s) + 1 ELSE None

\* The token never vouches for more than the cache holds: a folder the
\* cache has wrong for the stored state is one that changed after it, so
\* the next sync's Mailbox/changes reports it. Otherwise the next sync
\* starts past it, and it stays wrong (a deleted folder listed, a renamed
\* one under its old name, a new one missing) until it changes again.
NeverBehindToken ==
    state # NoState =>
        \A b \in Boxes : b \in ChangedBetween(state, Now) \/ cached[b] = Should(b, state)

TokenIsReal == state = NoState \/ state <= Now

TypeOK ==
    /\ state \in {NoState} \cup 0..MaxChanges
    /\ cached \in [Boxes -> {None} \cup 1..(MaxChanges + 1)]
=============================================================================
