--------------------------------- MODULE Sync ---------------------------------
(***************************************************************************)
(* Email sync (hardening): the cache's Email state token and the emails it *)
(* vouches for, against a server whose emails change.                     *)
(*                                                                         *)
(* It follows crates/core/src/sync.rs (sync_email_changes: Email/changes, *)
(* paged by hasMoreChanges, then Email/get, then delta_email_batch, which *)
(* saves the batch and its newState in one transaction), threads.rs       *)
(* (fetch_page and load_conversation: Email/get, then save_thread_page or *)
(* save_conversation; a page seeds the Email state only when there's      *)
(* none) and store/state_base.rs (#269: each of those saves is written    *)
(* only if the Email state is still the one its request was based on).    *)
(* Each request and each cache write is one step; a process can die       *)
(* between any two, and the server can change between any two.            *)
(*                                                                         *)
(* An email's version counts its changes. The server's Email state is the *)
(* number of changes so far, so the version an email had at state s is   *)
(* the changes to it among the first s.                                    *)
(*                                                                         *)
(* Run (Java and tla2tools.jar; not in CI):                               *)
(*   java -cp tla2tools.jar tlc2.TLC -workers auto -config Sync.cfg Sync.tla *)
(* FetchGuard and SyncGuard FALSE are the code before #269; each one is   *)
(* needed (see Sync.cfg). cannotCalculateChanges resets (reset_coverage);  *)
(* KeptRows "shown" is the code before #274, "dropped" its fix.            *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS
    Emails,      \* the account's emails
    Syncs,       \* processes running sync_email_changes
    Fetchers,    \* processes fetching a thread page or a conversation
    MaxChanges,  \* changes the server makes (bounds the model)
    FetchGuard,  \* TRUE: a fetch saves only if the Email state is still the
                 \* one it read before its request (the fix under test)
    SyncGuard,   \* TRUE: a sync commits only if the Email state is still its
                 \* sinceState (the fix under test)
    KeptRows     \* what cannotCalculateChanges does to the cached emails:
                 \* "shown" (kept, and still shown by search and conversations,
                 \* which don't need a folder), "hidden" (kept, shown only once
                 \* a save lists them again) or "dropped" (deleted)

None == 0
NoState == -1

VARIABLES
    log,      \* the server's changes, in order: the email each one changed
    state,    \* the cache's Email state (sync_state), or NoState
    cached,   \* the version of each email the cache holds, or None
    pc,       \* each process's next step
    since,    \* each sync's sinceState
    batch,    \* each sync's Email/changes answer: [ids, newState, more]
    got,      \* emails each process fetched: email -> version, or None
    seed,     \* the Email state each fetcher's page reported
    before,   \* the cache's Email state each fetcher read before its request
    listed    \* each cached email has its folders (message_mailboxes)

vars == <<log, state, cached, pc, since, batch, got, seed, before, listed>>

Procs == Syncs \cup Fetchers
Versions == 0..MaxChanges
NoBatch == [ids |-> {}, newState |-> NoState, more |-> FALSE]
NoGot == [e \in Emails |-> None]

\* The server's Email state now, and an email's version at state s.
Now == Len(log)
VersionAt(e, s) == Cardinality({i \in 1..s : log[i] = e})
\* What Email/get returns: each email as it is now. Versions are offset by
\* one, so None (0) means not cached.
Current(e) == VersionAt(e, Now) + 1
\* Emails changed after state s, up to state t.
ChangedBetween(s, t) == {log[i] : i \in (s + 1)..t}

Init ==
    /\ log = <<>>
    /\ state = NoState
    /\ cached = [e \in Emails |-> None]
    /\ listed = [e \in Emails |-> FALSE]
    /\ pc = [p \in Procs |-> "idle"]
    /\ since = [p \in Syncs |-> NoState]
    /\ batch = [p \in Syncs |-> NoBatch]
    /\ got = [p \in Procs |-> NoGot]
    /\ seed = [p \in Fetchers |-> NoState]
    /\ before = [p \in Fetchers |-> NoState]

Goto(p, step) == pc' = [pc EXCEPT ![p] = step]

-----------------------------------------------------------------------------
(* sync_email_changes                                                      *)

\* get_state: no Email state yet, nothing to catch up on (NotStarted).
SyncStart(p) ==
    /\ pc[p] = "idle"
    /\ state # NoState
    /\ since' = [since EXCEPT ![p] = state]
    /\ Goto(p, "changes")
    /\ UNCHANGED <<log, state, cached, batch, got, seed, before, listed>>

\* Email/changes since sinceState: what changed up to newState. With
\* hasMoreChanges the server stops short of its current state.
Changes(p) ==
    /\ pc[p] = "changes"
    /\ \E upTo \in (since[p] + 1)..Now \cup {since[p]} :
        /\ upTo >= since[p]
        /\ batch' = [batch EXCEPT ![p] = [ids |-> ChangedBetween(since[p], upTo),
                                           newState |-> upTo, more |-> upTo < Now]]
    /\ Goto(p, "get")
    /\ UNCHANGED <<log, state, cached, since, got, seed, before, listed>>

\* Email/changes answers cannotCalculateChanges: reset_coverage forgets the
\* Email state, every mailbox's coverage and every membership in one
\* transaction; the sync ends (Reset). The next page seeds a state again.
Reset(p) ==
    /\ pc[p] = "changes"
    /\ state' = NoState
    /\ listed' = [e \in Emails |-> FALSE]
    /\ cached' = IF KeptRows = "dropped" THEN [e \in Emails |-> None] ELSE cached
    /\ Goto(p, "idle")
    /\ UNCHANGED <<log, since, batch, got, seed, before>>

\* Email/get of the created and updated: each as it is when this runs.
SyncGet(p) ==
    /\ pc[p] = "get"
    /\ got' = [got EXCEPT ![p] = [e \in Emails |->
                  IF e \in batch[p].ids THEN Current(e) ELSE None]]
    /\ Goto(p, "commit")
    /\ UNCHANGED <<log, state, cached, since, batch, seed, before, listed>>

\* delta_email_batch: the emails and newState in one transaction. Guarded:
\* only if the Email state is still sinceState; otherwise another sync got
\* there first, and this one stops (the next sync starts from its state).
SyncStale(p) ==
    /\ pc[p] = "commit"
    /\ SyncGuard /\ state # since[p]
    /\ Goto(p, "idle")
    /\ got' = [got EXCEPT ![p] = NoGot]
    /\ UNCHANGED <<log, state, cached, since, batch, seed, before, listed>>

SyncCommit(p) ==
    /\ pc[p] = "commit"
    /\ ~(SyncGuard /\ state # since[p])
    /\ cached' = [e \in Emails |-> IF got[p][e] # None THEN got[p][e] ELSE cached[e]]
    /\ listed' = [e \in Emails |-> got[p][e] # None \/ listed[e]]
    /\ state' = batch[p].newState
    /\ IF batch[p].more
       THEN /\ since' = [since EXCEPT ![p] = batch[p].newState]
            /\ Goto(p, "changes")
       ELSE /\ UNCHANGED since
            /\ Goto(p, "idle")
    /\ got' = [got EXCEPT ![p] = NoGot]
    /\ UNCHANGED <<log, batch, seed, before>>

-----------------------------------------------------------------------------
(* fetch_page / load_conversation                                          *)

\* Email/get (Email/query first, for a page) of some emails, each as it is
\* now, and the response's state.
Fetch(p) ==
    /\ pc[p] = "idle"
    /\ \E want \in SUBSET Emails :
        /\ want # {}
        /\ got' = [got EXCEPT ![p] = [e \in Emails |->
                      IF e \in want THEN Current(e) ELSE None]]
    /\ seed' = [seed EXCEPT ![p] = Now]
    /\ before' = [before EXCEPT ![p] = state]
    /\ Goto(p, "save")
    /\ UNCHANGED <<log, state, cached, since, batch, listed>>

\* save_thread_page / save_conversation: upsert the rows, whatever state the
\* cache is at by now; a page seeds the Email state only if there's none.
\* Guarded: only if the Email state is still the one read before the
\* request; otherwise the save is dropped (the code fetches again).
Save(p) ==
    /\ pc[p] = "save"
    /\ IF FetchGuard /\ state # before[p]
       THEN UNCHANGED <<cached, state, listed>>
       ELSE /\ cached' = [e \in Emails |-> IF got[p][e] # None THEN got[p][e] ELSE cached[e]]
            /\ listed' = [e \in Emails |-> got[p][e] # None \/ listed[e]]
            /\ state' = IF state = NoState THEN seed[p] ELSE state
    /\ got' = [got EXCEPT ![p] = NoGot]
    /\ Goto(p, "idle")
    /\ UNCHANGED <<log, since, batch, seed, before>>

-----------------------------------------------------------------------------
(* Everything else.                                                        *)

\* The app dies between two steps: only the cache and the server remain.
Crash(p) ==
    /\ pc[p] # "idle"
    /\ Goto(p, "idle")
    /\ got' = [got EXCEPT ![p] = NoGot]
    /\ UNCHANGED <<log, state, cached, since, batch, seed, before, listed>>

\* An email changes on the server (another device: read, moved, starred).
Change ==
    /\ Len(log) < MaxChanges
    /\ \E e \in Emails : log' = Append(log, e)
    /\ UNCHANGED <<state, cached, pc, since, batch, got, seed, before, listed>>

Next ==
    \/ \E p \in Syncs : SyncStart(p) \/ Changes(p) \/ SyncGet(p) \/ SyncCommit(p) \/ SyncStale(p)
          \/ Reset(p)
    \/ \E p \in Fetchers : Fetch(p) \/ Save(p)
    \/ \E p \in Procs : Crash(p)
    \/ Change

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* What must hold.                                                         *)

\* The token never vouches for more than the cache holds: every cached
\* email is at least as new as it was at the stored state. Otherwise the
\* next sync starts past a change the cache never got, and nothing fetches
\* it again until the email changes once more.
\* What search and conversations show: every cached email, or with
\* KeptRows = "hidden" only those a save has listed since the last reset.
Shown(e) == cached[e] # None /\ (KeptRows # "hidden" \/ listed[e])

NeverBehindToken ==
    state # NoState =>
        \A e \in Emails : Shown(e) => cached[e] >= VersionAt(e, state) + 1

\* The token never runs ahead of the server.
TokenIsReal == state = NoState \/ state <= Now

TypeOK ==
    /\ state \in {NoState} \cup 0..MaxChanges
    /\ cached \in [Emails -> {None} \cup 1..(MaxChanges + 1)]
    /\ listed \in [Emails -> BOOLEAN]
    /\ KeptRows \in {"shown", "hidden", "dropped"}
=============================================================================
