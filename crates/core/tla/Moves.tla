--------------------------------- MODULE Moves --------------------------------
(***************************************************************************)
(* Moves (hardening, #305): one email moved between folders here, while    *)
(* flag changes here, another device, delta syncs and page or              *)
(* conversation fetches touch it too.                                      *)
(*                                                                         *)
(* It follows crates/core/src/threads.rs (move_thread: one Email/set, then *)
(* on success remove_message, an unconditional delete of the cached row;   *)
(* set_thread_flag: a pending op on the row, one Email/set, then settled), *)
(* sync.rs (Email/changes, then Email/get, then delta_email_batch) and     *)
(* store/state_base.rs (a sync's or fetch's save lands only on the Email   *)
(* state it was based on, #269). Flags.tla has the flag rules of #294 on   *)
(* an email that never moves; they are taken as they are here.             *)
(*                                                                         *)
(* One email: rows are independent. Each request and each cache write is   *)
(* one step; a process can die between any two, a reply can be lost after  *)
(* the server applied the change, and the server can change in between.    *)
(*                                                                         *)
(* Run by hand, never in CI (#298): just tla Moves                         *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Folders,     \* the account's folders
    Syncs,       \* processes running sync_email_changes
    MaxChanges,  \* server changes, ours and another device's (bounds the model)
    MaxOps,      \* moves and flag changes started here
    OneLane,     \* TRUE: a move and a flag change are never out together
    Removal      \* what a confirmed move does to the cached row:
                 \* "always"  remove_message, whatever landed since (the code
                 \*           before #305)
                 \* "checked" removed only if the Email state is still the
                 \*           one read before the request
                 \* "never"   the row is left for the next sync

None == "none"
\* A row, on the server or in the cache: its folder and its read flag.
Rows == [folder : Folders, read : BOOLEAN]
NoRow == [folder |-> None, read |-> FALSE]

VARIABLES
    email,    \* the server's email
    now,      \* the server's Email state: changes so far
    ops,      \* moves and flag changes started here
    row,      \* the cache's row (flags_server), or NoRow
    pending,  \* a flag change is pending on the row (pending_op)
    local,    \* the row's flag while pending (flags_local)
    state,    \* the cache's Email state
    wish,     \* ghost: the read flag last asked for, here or elsewhere
    excused,  \* ghost: a flag change here failed (the user was told) or
              \* raced the other device's
    mv,       \* the move: [pc, to, base, ok]
    fl,       \* the flag change: [pc, val, base, ok]
    sy        \* each sync, and the fetch: [pc, since, got, new, changed]

NoMove == [pc |-> "idle", to |-> None, base |-> 0, ok |-> FALSE]
NoFlag == [pc |-> "idle", val |-> FALSE, base |-> 0, ok |-> FALSE]
NoRead == [pc |-> "idle", since |-> 0, got |-> NoRow, new |-> 0, changed |-> FALSE]

vars == <<email, now, ops, row, pending, local, state, wish, excused, mv, fl, sy>>

Fetch == "fetch"
Readers == Syncs \cup {Fetch}

Shown == IF pending THEN local ELSE row.read

Init ==
    /\ \E f \in Folders : email = [folder |-> f, read |-> FALSE]
    /\ row = email
    /\ now = 0 /\ state = 0 /\ ops = 0
    /\ pending = FALSE /\ local = FALSE
    /\ wish = FALSE /\ excused = FALSE
    /\ mv = NoMove
    /\ fl = NoFlag
    /\ sy = [r \in Readers |-> NoRead]

-----------------------------------------------------------------------------
(* move_thread                                                             *)

\* The user moves the row as listed. The Email state is read before the
\* request (only Removal = "checked" uses it).
MoveStart ==
    /\ mv.pc = "idle" /\ row # NoRow /\ ops < MaxOps
    /\ OneLane => fl.pc = "idle"
    /\ \E to \in Folders \ {row.folder} :
        mv' = [pc |-> "request", to |-> to, base |-> state, ok |-> FALSE]
    /\ ops' = ops + 1
    /\ UNCHANGED <<email, now, row, pending, local, state, wish, excused, fl, sy>>

\* Email/set: applied and answered, applied and the reply lost, or failed.
MoveRequest ==
    /\ mv.pc = "request"
    /\ \/ /\ now < MaxChanges
          /\ email' = [email EXCEPT !.folder = mv.to]
          /\ now' = now + 1
          /\ \E ok \in BOOLEAN : mv' = [mv EXCEPT !.pc = "settle", !.ok = ok]
       \/ /\ mv' = [mv EXCEPT !.pc = "settle", !.ok = FALSE]
          /\ UNCHANGED <<email, now>>
    /\ UNCHANGED <<ops, row, pending, local, state, wish, excused, fl, sy>>

\* On success the cached row is removed; on failure the cache is left.
MoveSettle ==
    /\ mv.pc = "settle"
    /\ IF mv.ok /\ (Removal = "always" \/ (Removal = "checked" /\ state = mv.base))
       THEN row' = NoRow /\ pending' = FALSE /\ local' = FALSE
       ELSE UNCHANGED <<row, pending, local>>
    /\ mv' = NoMove
    /\ UNCHANGED <<email, now, ops, state, wish, excused, fl, sy>>

MoveCrash ==
    /\ mv.pc # "idle"
    /\ mv' = NoMove
    /\ UNCHANGED <<email, now, ops, row, pending, local, state, wish, excused, fl, sy>>

-----------------------------------------------------------------------------
(* set_thread_flag, with #294's rules                                      *)

FlagStart ==
    /\ fl.pc = "idle" /\ row # NoRow /\ ops < MaxOps
    /\ OneLane => mv.pc = "idle"
    /\ fl' = [pc |-> "request", val |-> ~Shown, base |-> state, ok |-> FALSE]
    /\ pending' = TRUE /\ local' = ~Shown
    /\ wish' = ~Shown
    /\ ops' = ops + 1
    /\ UNCHANGED <<email, now, row, state, excused, mv, sy>>

FlagRequest ==
    /\ fl.pc = "request"
    /\ \/ /\ now < MaxChanges
          /\ email' = [email EXCEPT !.read = fl.val]
          /\ now' = now + 1
          /\ \E ok \in BOOLEAN : fl' = [fl EXCEPT !.pc = "settle", !.ok = ok]
       \/ /\ fl' = [fl EXCEPT !.pc = "settle", !.ok = FALSE]
          /\ UNCHANGED <<email, now>>
    /\ UNCHANGED <<ops, row, pending, local, state, wish, excused, mv, sy>>

\* clear_pending_op (the flag as the server's only on an unchanged Email
\* state) or revert_pending_op. Both are UPDATEs: nothing on a missing row.
FlagSettle ==
    /\ fl.pc = "settle"
    /\ row' = IF row # NoRow /\ fl.ok /\ state = fl.base
              THEN [row EXCEPT !.read = fl.val] ELSE row
    /\ pending' = FALSE /\ local' = FALSE
    /\ excused' = (excused \/ ~fl.ok)
    /\ fl' = NoFlag
    /\ UNCHANGED <<email, now, ops, state, wish, mv, sy>>

FlagCrash ==
    /\ fl.pc # "idle"
    /\ fl' = NoFlag
    /\ excused' = TRUE
    /\ UNCHANGED <<email, now, ops, row, pending, local, state, wish, mv, sy>>

\* expire_pending_ops (five minutes abstracted to "any time").
Expire ==
    /\ pending
    /\ pending' = FALSE /\ local' = FALSE
    /\ UNCHANGED <<email, now, ops, row, state, wish, excused, mv, fl, sy>>

-----------------------------------------------------------------------------
(* sync_email_changes; fetch_page and load_conversation                    *)

\* Email/changes since the cache's state (the fetch asks for the email
\* whatever changed).
Ask(r) ==
    /\ sy[r].pc = "idle"
    /\ sy' = [sy EXCEPT ![r] = [pc |-> "get", since |-> state, got |-> NoRow,
                                new |-> now, changed |-> (r = Fetch \/ now > state)]]
    /\ UNCHANGED <<email, now, ops, row, pending, local, state, wish, excused, mv, fl>>

\* Email/get: the email as it is when this runs.
Get(r) ==
    /\ sy[r].pc = "get"
    /\ sy' = [sy EXCEPT ![r].pc = "commit", ![r].got = email]
    /\ UNCHANGED <<email, now, ops, row, pending, local, state, wish, excused, mv, fl>>

\* The save, only on the Email state it was based on. A row under a pending
\* change keeps it. Only a sync moves the state.
Commit(r) ==
    /\ sy[r].pc = "commit"
    /\ IF state # sy[r].since
       THEN UNCHANGED <<row, state>>
       ELSE /\ row' = IF sy[r].changed THEN sy[r].got ELSE row
            /\ state' = IF r = Fetch THEN state ELSE sy[r].new
    /\ sy' = [sy EXCEPT ![r] = NoRead]
    /\ UNCHANGED <<email, now, ops, pending, local, wish, excused, mv, fl>>

ReaderCrash(r) ==
    /\ sy[r].pc # "idle"
    /\ sy' = [sy EXCEPT ![r] = NoRead]
    /\ UNCHANGED <<email, now, ops, row, pending, local, state, wish, excused, mv, fl>>

-----------------------------------------------------------------------------
(* Another device moves the email or changes its flag.                     *)

Other ==
    /\ now < MaxChanges
    /\ now' = now + 1
    /\ \/ /\ \E f \in Folders \ {email.folder} : email' = [email EXCEPT !.folder = f]
          /\ UNCHANGED <<wish, excused>>
       \/ /\ email' = [email EXCEPT !.read = ~email.read]
          /\ wish' = ~email.read
          /\ excused' = (excused \/ fl.pc # "idle")
    /\ UNCHANGED <<ops, row, pending, local, state, mv, fl, sy>>

Next ==
    \/ MoveStart \/ MoveRequest \/ MoveSettle \/ MoveCrash
    \/ FlagStart \/ FlagRequest \/ FlagSettle \/ FlagCrash \/ Expire
    \/ \E r \in Readers : Ask(r) \/ Get(r) \/ Commit(r) \/ ReaderCrash(r)
    \/ Other

\* For Shows: what was started finishes, and syncs keep being run and get
\* through (Refresh.tla is about when they run). Crashes, new changes and
\* fetches are not owed.
Fairness ==
    /\ WF_vars(MoveRequest) /\ WF_vars(MoveSettle)
    /\ WF_vars(FlagRequest) /\ WF_vars(FlagSettle) /\ WF_vars(Expire)
    /\ \A r \in Syncs : WF_vars(Ask(r)) /\ SF_vars(Get(r)) /\ SF_vars(Commit(r))

Spec == Init /\ [][Next]_vars /\ Fairness

-----------------------------------------------------------------------------
(* Properties                                                              *)

TypeOK ==
    /\ email \in Rows
    /\ row \in Rows \cup {NoRow}
    /\ now \in 0..MaxChanges /\ state \in 0..now
    /\ pending \in BOOLEAN /\ local \in BOOLEAN
    /\ Removal \in {"always", "checked", "never"}

Idle == mv.pc = "idle" /\ fl.pc = "idle" /\ \A r \in Readers : sy[r].pc = "idle"

\* Once nothing is out and the cache's Email state says it has seen every
\* change, the cache has the email, in the server's folder, with its flags.
\* No later sync would bring it otherwise.
Converged == (Idle /\ ~pending /\ state = now) => row = email

\* A flag change made here isn't lost to a move: with nothing out, the
\* server holds the last wish.
LastWishWins == (Idle /\ ~excused) => email.read = wish

\* In the end the email shows where the server has it, and stays there.
Shows == <>[](row = email /\ ~pending)
=============================================================================
