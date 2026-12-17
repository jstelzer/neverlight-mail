-------------------------------- MODULE Auth --------------------------------
(***************************************************************************)
(* Refreshing an OAuth account's tokens (oauth_refresh.rs): processes      *)
(* sharing one keyring entry, a server that rotates refresh tokens and     *)
(* may revoke a sign-in when a superseded token comes back, sign-ins       *)
(* storing a new grant's token, revocations, lost replies and crashes.     *)
(*                                                                         *)
(* The invariant: concurrent refreshes never break a usable credential.   *)
(* Once every process is idle, the stored token is a live token of the     *)
(* user's latest sign-in, unless that sign-in was revoked; and the server  *)
(* never sees a superseded token from us.                                  *)
(*                                                                         *)
(* A refresh (`refresh`): take the lock (`Locked`: per account, in-process *)
(* and across processes), read the stored token, send it. On success,      *)
(* store the new one. On a refusal (invalid_grant), try the stored token   *)
(* once if it changed since (`stored_since`), else discard the refused one *)
(* if it's still the stored one (`give_up`).                               *)
(***************************************************************************)
EXTENDS Integers, FiniteSets

CONSTANTS
    Procs,        \* processes (or clients) refreshing the account
    MaxTokens,    \* bound on the tokens the server issues
    Rotation,     \* "strict": a refresh supersedes the token it was sent;
                  \* "none": the server keeps the token
    ReuseRevokes, \* the server revokes a sign-in when a superseded token of
                  \* it is presented (draft -08 warns it may)
    Interrupted,  \* a refresh can end after the server acted and before
                  \* its answer is stored: a lost reply, or a crash
    Locked,       \* refreshes take the account's lock
    StoreGuard    \* TRUE: a refresh stores its new token only if the stored
                  \* one is still the token it sent (#277's fix)

None == 0
Refusal == -1  \* the token endpoint's invalid_grant
Tokens == 1..MaxTokens

VARIABLES
    issued,      \* tokens issued so far (1..issued)
    grantOf,     \* each issued token's sign-in
    live,        \* tokens the server accepts
    superseded,  \* tokens a refresh replaced
    revoked,     \* sign-ins the server ended
    latest,      \* the user's latest sign-in
    stored,      \* the keyring entry: a token or None
    lock,        \* the process holding the account's lock, or None
    pc,          \* each process's next step
    sent,        \* the token each process sent
    answer,      \* what the server answered: a token, or Refusal
    retried,     \* each refresh already tried a newer stored token
    reused       \* the server saw a superseded token of ours

vars == <<issued, grantOf, live, superseded, revoked, latest, stored, lock,
          pc, sent, answer, retried, reused>>

Init ==
    /\ issued = 1
    /\ grantOf = [t \in Tokens |-> IF t = 1 THEN 1 ELSE 0]
    /\ live = {1}
    /\ superseded = {}
    /\ revoked = {}
    /\ latest = 1
    /\ stored = 1
    /\ lock = None
    /\ pc = [p \in Procs |-> "idle"]
    /\ sent = [p \in Procs |-> None]
    /\ answer = [p \in Procs |-> None]
    /\ retried = [p \in Procs |-> FALSE]
    /\ reused = FALSE

Free(p) == IF lock = p THEN None ELSE lock

\* Take the lock and read the stored token; nothing stored: signed out.
Start(p) ==
    /\ pc[p] = "idle"
    /\ ~Locked \/ lock = None
    /\ IF stored = None
       THEN UNCHANGED <<pc, sent, lock>>
       ELSE /\ lock' = IF Locked THEN p ELSE lock
            /\ sent' = [sent EXCEPT ![p] = stored]
            /\ pc' = [pc EXCEPT ![p] = "send"]
    /\ retried' = [retried EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<issued, grantOf, live, superseded, revoked, latest, stored,
                   answer, reused>>

\* The token endpoint. A live token is refreshed (rotated, or kept); any
\* other is refused, and a superseded one may end its sign-in.
Server(t) ==
    IF t \in live
    THEN IF Rotation = "strict"
         THEN /\ issued < MaxTokens
              /\ issued' = issued + 1
              /\ grantOf' = [grantOf EXCEPT ![issued + 1] = grantOf[t]]
              /\ live' = (live \ {t}) \cup {issued + 1}
              /\ superseded' = superseded \cup {t}
              /\ UNCHANGED <<revoked, reused>>
         ELSE UNCHANGED <<issued, grantOf, live, superseded, revoked, reused>>
    ELSE /\ reused' = (reused \/ t \in superseded)
         /\ IF ReuseRevokes /\ t \in superseded
            THEN /\ revoked' = revoked \cup {grantOf[t]}
                 /\ live' = {u \in live : grantOf[u] # grantOf[t]}
            ELSE UNCHANGED <<revoked, live>>
         /\ UNCHANGED <<issued, grantOf, superseded>>

Answer(t) ==
    IF t \in live
    THEN IF Rotation = "strict" THEN issued + 1 ELSE t
    ELSE Refusal

Send(p) ==
    /\ pc[p] = "send"
    /\ Server(sent[p])
    /\ answer' = [answer EXCEPT ![p] = Answer(sent[p])]
    /\ pc' = [pc EXCEPT ![p] = "got"]
    /\ UNCHANGED <<latest, stored, lock, sent, retried>>

\* The server acted, and its reply never came: an error, nothing stored.
SendLost(p) ==
    /\ Interrupted
    /\ pc[p] = "send"
    /\ Server(sent[p])
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ lock' = Free(p)
    /\ UNCHANGED <<latest, stored, sent, answer, retried>>

\* A new token: stored (with StoreGuard, only over the token sent).
Stored(p) ==
    /\ pc[p] = "got"
    /\ answer[p] # Refusal
    /\ stored' = IF StoreGuard /\ stored # sent[p] THEN stored ELSE answer[p]
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ lock' = Free(p)
    /\ UNCHANGED <<issued, grantOf, live, superseded, revoked, latest, sent,
                   answer, retried, reused>>

\* Refused: a token stored since is tried once; else the refused one is
\* discarded if it's still the stored one.
Refused(p) ==
    /\ pc[p] = "got"
    /\ answer[p] = Refusal
    /\ IF ~retried[p] /\ stored \notin {None, sent[p]}
       THEN /\ sent' = [sent EXCEPT ![p] = stored]
            /\ retried' = [retried EXCEPT ![p] = TRUE]
            /\ pc' = [pc EXCEPT ![p] = "send"]
            /\ UNCHANGED <<stored, lock>>
       ELSE /\ stored' = IF stored = sent[p] THEN None ELSE stored
            /\ pc' = [pc EXCEPT ![p] = "idle"]
            /\ lock' = Free(p)
            /\ UNCHANGED <<sent, retried>>
    /\ UNCHANGED <<issued, grantOf, live, superseded, revoked, latest,
                   answer, reused>>

\* A process dies; the OS drops its lock file's lock. After the server's
\* answer only if Interrupted.
Crash(p) ==
    /\ pc[p] = "send" \/ (pc[p] = "got" /\ Interrupted)
    /\ pc' = [pc EXCEPT ![p] = "idle"]
    /\ lock' = Free(p)
    /\ UNCHANGED <<issued, grantOf, live, superseded, revoked, latest, stored,
                   sent, answer, retried, reused>>

\* The user signs in again (setup's re-auth, the Masked Email offer): a
\* new sign-in's token stored at once, without the lock (save.rs).
SignIn ==
    /\ issued < MaxTokens
    /\ issued' = issued + 1
    /\ grantOf' = [grantOf EXCEPT ![issued + 1] = latest + 1]
    /\ live' = live \cup {issued + 1}
    /\ latest' = latest + 1
    /\ stored' = issued + 1
    /\ UNCHANGED <<superseded, revoked, lock, pc, sent, answer, retried, reused>>

\* The user or the server ends the latest sign-in.
Revoke ==
    /\ latest \notin revoked
    /\ revoked' = revoked \cup {latest}
    /\ live' = {u \in live : grantOf[u] # latest}
    /\ UNCHANGED <<issued, grantOf, superseded, latest, stored, lock, pc, sent,
                   answer, retried, reused>>

Next ==
    \/ \E p \in Procs : Start(p) \/ Send(p) \/ SendLost(p) \/ Stored(p)
                        \/ Refused(p) \/ Crash(p)
    \/ SignIn
    \/ Revoke

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ issued \in Tokens
    /\ stored \in {None} \cup Tokens
    /\ live \subseteq Tokens
    /\ lock \in {None} \cup Procs
    /\ pc \in [Procs -> {"idle", "send", "got"}]

AllIdle == \A p \in Procs : pc[p] = "idle"

\* Never present a superseded token: a server may end the sign-in for it.
NeverReused == ~reused

\* Idle, the stored token is a live token of the latest sign-in, unless
\* the user's latest sign-in was ended.
KeepsTheSignIn ==
    (AllIdle /\ latest \notin revoked) =>
        stored \in live /\ grantOf[stored] = latest

=============================================================================
