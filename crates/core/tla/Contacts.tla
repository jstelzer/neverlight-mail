-------------------------------- MODULE Contacts -------------------------------
(***************************************************************************)
(* Contact sync (hardening, #295): one address book's cards and its       *)
(* ContactCard state, cached, against a server whose cards change.        *)
(*                                                                         *)
(* It follows crates/core/src/contacts.rs (sync_book: the cached state,   *)
(* ContactCard/changes paged by hasMoreChanges, ContactCard/get of the    *)
(* created and updated, then save_contact_book with the page's newState;  *)
(* fetch_all, the first time and after cannotCalculateChanges:            *)
(* ContactCard/query a page at a time by position with /get of its ids,   *)
(* the first page's state kept, every card replaced in one save) and      *)
(* store/contacts.rs (each save writes its cards, destroyed ids and state *)
(* in one transaction, whatever state the cache is at by then).           *)
(*                                                                         *)
(* Syncs: two processes on one cache file (two instances of one app; each *)
(* app runs one contact sync per account at a time). Each request and     *)
(* each save is one step; a process can die between any two, and the     *)
(* server can change between any two.                                     *)
(*                                                                         *)
(* A card's version counts its changes; the server's state is the number  *)
(* of changes so far. Run (Java and tla2tools.jar; not in CI, #298):      *)
(*   java -cp tla2tools.jar tlc2.TLC -workers auto -config Contacts.cfg Contacts.tla *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets

CONSTANTS
    Cards,       \* the card ids
    Syncs,       \* processes syncing the book
    MaxChanges,  \* server changes (bounds the model)
    Paging,      \* fetch_all's paging: "position" (before #295) or
                 \* "restart" (start over when a page's state moved)
    SaveChecksState \* a save writes only if the cache's state is still the
                    \* one its sync started from (#269's rule); else dropped

None == -1
NoState == -1
Ids == Cards
\* The server's query order: some fixed order of the cards.
Order == CHOOSE s \in [1..Cardinality(Cards) -> Cards] :
            \A i, j \in 1..Cardinality(Cards) : i # j => s[i] # s[j]

VARIABLES
    log,      \* the server's changes, in order: <<card, "create"|"update"|"destroy">>
    state,    \* the cache's ContactCard state, or NoState
    cached,   \* each card's cached version, or None
    pc,       \* each sync's next step
    since,    \* each sync's sinceState
    batch,    \* each sync's /changes answer
    got,      \* each sync's fetched cards: card -> version, or None
    first,    \* each full fetch's state (its first page's)
    pos,      \* each full fetch's next query position
    qstate,   \* each full fetch's first page's state (the server's state then)
    based     \* each sync's base: the cache's state when it started, or after its last save

vars == <<log, state, cached, pc, since, batch, got, first, pos, qstate, based>>

Now == Len(log)
\* Whether `c` exists after the first `s` changes: every card exists at the
\* start; then its last create or destroy says.
ExistsAt(c, s) ==
    LET mine == {i \in 1..s : log[i][1] = c /\ log[i][2] # "update"}
    IN IF mine = {} THEN TRUE
       ELSE log[CHOOSE i \in mine : \A j \in mine : j <= i][2] = "create"
VersionAt(c, s) == Cardinality({i \in 1..s : log[i][1] = c})
Exists(c) == ExistsAt(c, Now)
\* What ContactCard/get returns for `c` now.
Current(c) == IF Exists(c) THEN VersionAt(c, Now) ELSE None
ChangedBetween(s, t) == {log[i][1] : i \in (s + 1)..t}
\* The query's result now: the existing cards in query order.
Listed == SelectSeq([i \in 1..Cardinality(Cards) |-> Order[i]], Exists)

NoGot == [c \in Ids |-> None]

TypeOK ==
    /\ cached \in [Ids -> {None} \cup 0..MaxChanges]
    /\ state \in {NoState} \cup 0..MaxChanges
    /\ pc \in [Syncs -> {"idle", "changes", "get", "save", "page", "saveAll"}]

Init ==
    /\ log = <<>>
    /\ state = NoState
    /\ cached = [c \in Ids |-> None]
    /\ pc = [p \in Syncs |-> "idle"]
    /\ since = [p \in Syncs |-> NoState]
    /\ batch = [p \in Syncs |-> [ids |-> {}, upTo |-> 0, more |-> FALSE]]
    /\ got = [p \in Syncs |-> NoGot]
    /\ first = [p \in Syncs |-> NoState]
    /\ pos = [p \in Syncs |-> 1]
    /\ qstate = [p \in Syncs |-> NoState]
    /\ based = [p \in Syncs |-> NoState]

\* Whether a save by `p` may write: the cache is still at its base.
MayWrite(p) == ~SaveChecksState \/ state = based[p]

Goto(p, step) == pc' = [pc EXCEPT ![p] = step]
Clear(p) ==
    /\ got' = [got EXCEPT ![p] = NoGot]
    /\ first' = [first EXCEPT ![p] = NoState]
    /\ pos' = [pos EXCEPT ![p] = 1]
    /\ qstate' = [qstate EXCEPT ![p] = NoState]

-----------------------------------------------------------------------------
(* sync_book                                                               *)

\* The cached state: none, a full fetch; else /changes from it.
Start(p) ==
    /\ pc[p] = "idle"
    /\ IF state = NoState
       THEN Goto(p, "page") /\ UNCHANGED since
       ELSE /\ since' = [since EXCEPT ![p] = state]
            /\ Goto(p, "changes")
    /\ based' = [based EXCEPT ![p] = state]
    /\ UNCHANGED <<log, state, cached, batch, got, first, pos, qstate>>

\* ContactCard/changes: what changed up to some state (hasMoreChanges
\* stops short of now). Or cannotCalculateChanges: a full fetch.
Changes(p) ==
    /\ pc[p] = "changes"
    /\ \/ /\ \E upTo \in since[p]..Now :
                batch' = [batch EXCEPT ![p] = [ids |-> ChangedBetween(since[p], upTo),
                                               upTo |-> upTo, more |-> upTo < Now]]
          /\ Goto(p, "get")
       \/ /\ Goto(p, "page")
          /\ UNCHANGED batch
    /\ UNCHANGED <<log, state, cached, since, got, first, pos, qstate, based>>

\* ContactCard/get of the created and updated: each as it is now; one the
\* server no longer has is left out (it comes as destroyed later).
Get(p) ==
    /\ pc[p] = "get"
    /\ got' = [got EXCEPT ![p] = [c \in Ids |->
                  IF c \in batch[p].ids THEN Current(c) ELSE None]]
    /\ Goto(p, "save")
    /\ UNCHANGED <<log, state, cached, since, batch, first, pos, qstate, based>>

\* save_contact_book (Changes): upsert what was fetched, forget the rest of
\* the changed ids (destroyed, or gone by the get), state := newState.
Save(p) ==
    /\ pc[p] = "save"
    /\ IF MayWrite(p)
       THEN /\ cached' = [c \in Ids |->
                 IF c \notin batch[p].ids THEN cached[c] ELSE got[p][c]]
            /\ state' = batch[p].upTo
            /\ based' = [based EXCEPT ![p] = batch[p].upTo]
            /\ IF batch[p].more
               THEN /\ since' = [since EXCEPT ![p] = batch[p].upTo]
                    /\ Goto(p, "changes")
               ELSE /\ UNCHANGED since
                    /\ Goto(p, "idle")
       \* Another sync saved first: nothing written; the next sync goes on
       \* from its state.
       ELSE /\ Goto(p, "idle")
            /\ UNCHANGED <<cached, state, based, since>>
    /\ got' = [got EXCEPT ![p] = NoGot]
    /\ UNCHANGED <<log, batch, first, pos, qstate>>

-----------------------------------------------------------------------------
(* fetch_all: one card a page, so any shift between pages shows.           *)

\* ContactCard/query at `pos` (limit 1) and /get of its ids: the card listed
\* there now, as it is now; the first page's /get state is kept.
Page(p) ==
    /\ pc[p] = "page"
    /\ Paging = "restart" /\ qstate[p] # NoState /\ qstate[p] # Now
    \* A page's state differs from the first page's: start over.
    /\ Clear(p)
    /\ UNCHANGED <<log, state, cached, pc, since, batch, based>>

PageOn(p) ==
    /\ pc[p] = "page"
    /\ ~(Paging = "restart" /\ qstate[p] # NoState /\ qstate[p] # Now)
    /\ IF pos[p] <= Len(Listed)
       THEN /\ got' = [got EXCEPT ![p][Listed[pos[p]]] = Current(Listed[pos[p]])]
            /\ pos' = [pos EXCEPT ![p] = pos[p] + 1]
            /\ UNCHANGED pc
       ELSE /\ Goto(p, "saveAll")
            /\ UNCHANGED <<got, pos>>
    /\ first' = [first EXCEPT ![p] = IF first[p] = NoState THEN Now ELSE first[p]]
    /\ qstate' = [qstate EXCEPT ![p] = IF qstate[p] = NoState THEN Now ELSE qstate[p]]
    /\ UNCHANGED <<log, state, cached, since, batch, based>>

\* save_contact_book (All): the book is what was fetched, state := the
\* first page's.
SaveAll(p) ==
    /\ pc[p] = "saveAll"
    /\ IF MayWrite(p)
       THEN /\ cached' = got[p]
            /\ state' = first[p]
       ELSE UNCHANGED <<cached, state>>
    /\ Goto(p, "idle")
    /\ Clear(p)
    /\ UNCHANGED <<log, since, batch, based>>

-----------------------------------------------------------------------------
(* Everything else.                                                        *)

Crash(p) ==
    /\ pc[p] # "idle"
    /\ Goto(p, "idle")
    /\ Clear(p)
    /\ UNCHANGED <<log, state, cached, since, batch, based>>

\* A card is made, edited or deleted on the server.
Change ==
    /\ Now < MaxChanges
    /\ \E c \in Ids :
        \/ ~Exists(c) /\ log' = Append(log, <<c, "create">>)
        \/ Exists(c) /\ log' = Append(log, <<c, "update">>)
        \/ Exists(c) /\ log' = Append(log, <<c, "destroy">>)
    /\ UNCHANGED <<state, cached, pc, since, batch, got, first, pos, qstate, based>>

Next ==
    \/ \E p \in Syncs :
        Start(p) \/ Changes(p) \/ Get(p) \/ Save(p) \/ Page(p) \/ PageOn(p)
        \/ SaveAll(p) \/ Crash(p)
    \/ Change

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Properties                                                              *)

\* What ContactCard/get gave for `c` after the first `s` changes.
ValueAt(c, s) == IF ExistsAt(c, s) THEN VersionAt(c, s) ELSE None

\* The cache's state vouches for every change up to it: each card is cached
\* as the server had it at that state or later, never earlier (and a card
\* left out is one gone by then or since). A later /changes brings only
\* what changed after the state, so a card behind it stays wrong for good.
NeverBehindState ==
    state # NoState =>
        \A c \in Ids : \E s \in state..Now : cached[c] = ValueAt(c, s)
=============================================================================
