------------------------------- MODULE Removal -------------------------------
(***************************************************************************)
(* Removing an account (hardening, #306) while processes sharing its cache *)
(* files, keyring entry and config file are part way through work for it.  *)
(*                                                                         *)
(* It follows config/file.rs (remove_account: the config entry goes, then  *)
(* the credential), store/accounts.rs (do_remove_account: the rows in the  *)
(* cache file and the drafts file; later inserts refused), sync.rs and     *)
(* threads.rs (a save lands on the state it was based on, and a sync that  *)
(* finds none starts over as a new account's), drafts.rs and draft_copies  *)
(* (saves and notes are inserts), drafts/outbox.rs (claim, push, renew,    *)
(* submit) and oauth_refresh.rs (store_over: compare, then set).           *)
(*                                                                         *)
(* A worker isn't told of the removal: another process goes on as if it   *)
(* had the account. One worker can be the remover's own process.          *)
(*                                                                         *)
(* Run by hand, never in CI (#298): just tla Removal                       *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Workers,      \* tasks working for the account
    Home,         \* those of them in the process that removes it
    Guard,        \* who refuses inserts for a removed account:
                  \* "process" the connection that removed it (#259, the code
                  \*           before #306)
                  \* "drafts"  every connection, by a mark in the drafts file
                  \* "files"   every connection, by a mark in each file
    TokenRecheck  \* TRUE: a renewal that stored a token looks at the config
                  \* after, and discards it if the account is gone

VARIABLES
    config,   \* the account is in the config file
    token,    \* its refresh token is in the keyring
    rows,     \* the cache file has rows of it
    state,    \* its Email state there: 0 none, 1 some
    draft,    \* its draft: "none", "draft", "queued" or "sending"
    note,     \* a copy's note (draft_copy)
    mark,     \* the files marked: a subset of {"main", "drafts"}
    rm,       \* the remover's next step
    pc,       \* each worker's next step
    base,     \* the state each worker's fetch was based on
    late      \* ghost: a send was cleared to go after the removal

vars == <<config, token, rows, state, draft, note, mark, rm, pc, base, late>>

Init ==
    /\ config = TRUE /\ token = TRUE /\ rows = TRUE /\ state = 1
    /\ draft \in {"none", "draft", "queued"}
    /\ note = FALSE /\ mark = {} /\ rm = "config"
    /\ pc = [w \in Workers |-> "idle"]
    /\ base = [w \in Workers |-> 0]
    /\ late = FALSE

\* Whether w's insert into `file` is refused.
Refused(w, file) ==
    CASE Guard = "process" -> file \in mark /\ w \in Home
      [] Guard = "drafts"  -> "drafts" \in mark
      [] OTHER             -> file \in mark

Goto(w, step) == pc' = [pc EXCEPT ![w] = step]

-----------------------------------------------------------------------------
(* The removal. One SQLite transaction over two files in WAL mode commits  *)
(* them one after the other: another connection can see the first alone.   *)

RmConfig == rm = "config" /\ config' = FALSE /\ rm' = "token"
            /\ UNCHANGED <<token, rows, state, draft, note, mark, pc, base, late>>
RmToken == rm = "token" /\ token' = FALSE /\ rm' = "main"
            /\ UNCHANGED <<config, rows, state, draft, note, mark, pc, base, late>>
RmMain == /\ rm = "main" /\ rows' = FALSE /\ state' = 0
          /\ mark' = mark \cup {"main"} /\ rm' = "drafts"
          /\ UNCHANGED <<config, token, draft, note, pc, base, late>>
RmDrafts == /\ rm = "drafts" /\ draft' = "none" /\ note' = FALSE
            /\ mark' = mark \cup {"drafts"} /\ rm' = "done"
            /\ UNCHANGED <<config, token, rows, state, pc, base, late>>

-----------------------------------------------------------------------------
(* Workers                                                                 *)

\* A sync or a fetch: the state read, the server asked, then the save, on
\* that state only. With none, it's a new account's first.
Fetch(w) ==
    /\ pc[w] = "idle" /\ base' = [base EXCEPT ![w] = state] /\ Goto(w, "save")
    /\ UNCHANGED <<config, token, rows, state, draft, note, mark, rm, late>>
Save(w) ==
    /\ pc[w] = "save"
    /\ IF state = base[w] /\ ~Refused(w, "main")
       THEN rows' = TRUE /\ state' = 1 ELSE UNCHANGED <<rows, state>>
    /\ Goto(w, "idle")
    /\ UNCHANGED <<config, token, draft, note, mark, rm, base, late>>

\* The composer saves (an upsert), and the user sends.
SaveDraft(w) ==
    /\ pc[w] = "idle"
    /\ draft' = IF draft = "none" /\ ~Refused(w, "drafts") THEN "draft" ELSE draft
    /\ UNCHANGED <<config, token, rows, state, note, mark, rm, pc, base, late>>
Queue(w) ==
    /\ pc[w] = "idle" /\ draft = "draft" /\ draft' = "queued"
    /\ UNCHANGED <<config, token, rows, state, note, mark, rm, pc, base, late>>

\* drain: claim, settle the From (an upsert), note the copy and push it,
\* renew, submit. A claim lost at the renewal stops it.
Claim(w) ==
    /\ pc[w] = "idle" /\ draft = "queued" /\ draft' = "sending" /\ Goto(w, "from")
    /\ UNCHANGED <<config, token, rows, state, note, mark, rm, base, late>>
From(w) ==
    /\ pc[w] = "from"
    /\ draft' = IF draft = "none" /\ ~Refused(w, "drafts") THEN "draft" ELSE draft
    /\ Goto(w, "note")
    /\ UNCHANGED <<config, token, rows, state, note, mark, rm, base, late>>
Note(w) ==
    /\ pc[w] = "note"
    /\ note' = (note \/ ~Refused(w, "drafts"))
    /\ Goto(w, "renew")
    /\ UNCHANGED <<config, token, rows, state, draft, mark, rm, base, late>>
Renew(w) ==
    /\ pc[w] = "renew"
    /\ IF draft = "sending"
       THEN /\ Goto(w, "submit") /\ late' = (late \/ rm = "done")
       ELSE /\ Goto(w, "idle") /\ UNCHANGED late
    /\ UNCHANGED <<config, token, rows, state, draft, note, mark, rm, base>>
Submit(w) ==
    /\ pc[w] = "submit" /\ Goto(w, "idle")
    /\ draft' = IF draft = "sending" THEN "none" ELSE draft
    /\ note' = FALSE
    /\ UNCHANGED <<config, token, rows, state, mark, rm, base, late>>

\* store_over, once the server renewed: the stored token is still the one
\* sent, so the new one is set.
Compare(w) ==
    /\ pc[w] = "idle" /\ token /\ Goto(w, "set")
    /\ UNCHANGED <<config, token, rows, state, draft, note, mark, rm, base, late>>
SetToken(w) ==
    /\ pc[w] = "set" /\ token' = TRUE
    /\ Goto(w, IF TokenRecheck THEN "recheck" ELSE "idle")
    /\ UNCHANGED <<config, rows, state, draft, note, mark, rm, base, late>>
Recheck(w) ==
    /\ pc[w] = "recheck" /\ token' = (token /\ config) /\ Goto(w, "idle")
    /\ UNCHANGED <<config, rows, state, draft, note, mark, rm, base, late>>

Next ==
    \/ RmConfig \/ RmToken \/ RmMain \/ RmDrafts
    \/ \E w \in Workers :
        \/ Fetch(w) \/ Save(w) \/ SaveDraft(w) \/ Queue(w)
        \/ Claim(w) \/ From(w) \/ Note(w) \/ Renew(w) \/ Submit(w)
        \/ Compare(w) \/ SetToken(w) \/ Recheck(w)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Properties                                                              *)

TypeOK ==
    /\ draft \in {"none", "draft", "queued", "sending"}
    /\ state \in {0, 1} /\ mark \subseteq {"main", "drafts"}
    /\ Guard \in {"process", "drafts", "files"}

Removed == rm = "done"

\* Nothing of the account is left or comes back.
NoRows == Removed => ~rows /\ state = 0
NoDrafts == Removed => draft = "none" /\ ~note
NoToken == (Removed /\ \A w \in Workers : pc[w] \notin {"set", "recheck"}) => ~token

\* No send passes its last check after the removal. One already past it can
\* still go out: the request may be on its way.
NoLateSend == ~late
=============================================================================
