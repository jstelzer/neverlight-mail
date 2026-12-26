# Claude Context: neverlight-mail-core

**Last Updated:** 2026-03-13

## What This Is

JMAP-native headless email engine. Zero GUI dependencies. Implements RFC 8620 (JMAP Core) and RFC 8621 (JMAP Mail) directly — no IMAP, no SMTP, no melib.

Licensed MIT/Apache-2.0. Designed so multiple frontends share the same engine: the COSMIC GUI (`neverlight-mail`) today, a ratatui TUI (`neverlight-mail-tui`) tomorrow.

Target provider: Fastmail.

## Read First

- `docs/code-conventions.md` (repo root) — Code style, state modeling, error handling. **Follow this.**
- `docs/plan.md` — Phased build plan with status. What's done, what's next.
- `docs/cache.md` — Cache layer design: tables, dual-truth flags, sync interaction, invariants, test coverage.
- `docs/interop.md` — Server interoperability: what passes on Stalwart, Cyrus and James, and how they differ.

When in doubt about Rust idioms, the Rust Book is canon:
https://doc.rust-lang.org/book/

## Crate Structure

```
crates/core/
├── Cargo.toml
├── CLAUDE.md               — This file
├── docs/
│   ├── plan.md             — Phased build plan with status
│   └── cache.md            — Cache layer design and invariants
├── src/
│   ├── lib.rs              — The public API (#17): private `engine` holds every module;
│   │                         public facade modules re-export what the apps, FFI and tests use
│   ├── types.rs            — Owned types: EmailId, MailboxId, Flags, SyncEvent, etc.
│   ├── blob.rs             — Blob upload/download (RFC 8620 §6) on the stream connection
│   ├── client.rs           — JmapClient: HTTP transport, request batching, who signed in
│   │                         (signed_in_as: the session's username, then the login); fetches
│   │                         the session again when a response's sessionState changes
│   │                         client/renewal.rs: an OAuth access token is renewed before it expires
│   │                         (-08 §6.3), by the request that finds it in its last tenth of life;
│   │                         a failed renewal keeps the current token and retries a minute later
│   │                         access() (#365): the current credential for another process on the
│   │                         device (API URL, account id, header, valid_until: the renewal time);
│   │                         read-only, never the refresh token; Debug never shows it
│   │                         client/resend.rs: after a transport error, reads are sent again,
│   │                         writes only if they never reached the server (no double send)
│   │                         redirects: http_client_builder follows them within the origin only
│   │                         (#16); one leaving it is JmapError/ConnectError::Redirected
│   ├── error.rs            — JmapError, Recovery, Failure; /set error parsing; error/connect.rs:
│   │                         ConnectError
│   ├── session.rs          — Session discovery, capability negotiation; the mail account is the
│   │                         session's primaryAccounts entry (#101), else a guess; apiUrl and the
│   │                         other endpoints must be https when the session is (check_endpoints)
│   ├── oauth_refresh.rs    — Refreshing an OAuth access token (draft -08 §6.4, §6.5): one at a time
│   │                         per account, in this process and across processes sharing its keyring
│   │                         entry (#174: a lock file in the config directory, oauth-refresh-<id>.lock,
│   │                         where the store's lock_dir says), the stored refresh token, the new one
│   │                         stored before the access token is used, and only over the token it
│   │                         replaces (#277: a sign-in made meanwhile stays), the sign-in's granted scope
│   │                         asked for again (#176: the config's `scope`; older accounts: mail), a
│   │                         refused one discarded only if it's still the stored one (a newer one
│   │                         is tried instead; SignedOut after); kept by secrets.rs
│   ├── oauth_scopes.rs     — What a browser sign-in asks for (#176): OAUTH_SCOPE (mail, required)
│   │                         and SIGN_IN_SCOPES (plus each shipped feature's scope, optional)
│   ├── secrets.rs          — Where credentials live (#149): the keyring, else the vault if this run
│   │                         opened it, else memory, NEVER a file in clear text. REFRESH_TOKENS
│   │                         (OAuth), APP_PASSWORDS (tokens); memory read first; an open vault
│   │                         that can't be read is an error, never the keyring's older copy
│   │                         (#241); an older config's clear-text copies are moved out together before
│   │                         accounts are resolved (clear_text.rs);
│   │                         each credential has its own lock across processes (`lock`): a sign-in,
│   │                         refresh, move and removal of one can't overlap; taken before the config
│   │                         lock, never held over a network request. store_for stores a credential
│   │                         for a config write and puts back what was there if that write fails; a
│   │                         keyring that can't be read is an error, not an absent entry, and a credential that can't be
│   │                         locked isn't stored; what couldn't leave the config file yet is usable this
│   │                         run (file_copies, while the file has it) but older than anything stored; a secret is known to be old only if this process saw it replaced or refused (secrets/stored.rs, dead), never by where it is: a renewal or refusal compares the vault's and the keyring's before changing either, and leaves another process's sign-in there; a refresh token is stored with the grant it was issued to, as one secret (secrets/issued.rs), and sent only there; one from an older version has none and is never sent: it stays, and the user signs in once; a token the server replaced is dead even if its replacement can't be stored yet (kept in memory, stored by finish_discard);
│   │                         MultiAccountFileConfig::save refuses to write one. storage() tells a
│   │                         frontend whether to ask for the vault's passphrase (#151)
│   ├── vault.rs            — A host with no keyring (#151): vault.key (an age key under the
│   │                         passphrase, scrypt) and vault.age (the secrets, encrypted to it). One
│   │                         process owns it while it runs (vault.lock, held from open to exit): two
│   │                         using one refresh token would race its rotation. Only the TUI opens it. A new
│   │                         vault's passphrase: MIN_PASSPHRASE (12) characters, no class rules
│   ├── email/              — Email/query, Email/get, Email/set, Email/changes;
│   │                         search.rs (#222 step 3): the server's search, one hit per thread
│   │                         (collapseThreads), SearchSnippet/get in the same request (a server
│   │                         refusing it is asked again without; Snippet as SnippetPart text,
│   │                         never markup), pages by receivedAt (SearchFrom / SearchCursor,
│   │                         newest or oldest; the server can't rank); search_account.rs:
│   │                         one account's part of a search, for every frontend's task (no
│   │                         client: Reconnect; folders from the cache if none loaded; in:all
│   │                         without the folder: an empty page, nothing sent); junk.rs: moves into
│   │                         Junk set $junk, out of it (not to Trash) $notjunk (JunkTraining, #104)
│   │                         original.rs: a message's own HTML on demand (#35, get_original), put
│   │                         through html-safe-md's prepare_original, with the media parts its cid:
│   │                         references name (10 MB each, 25 MB in all), its From and the
│   │                         account's own server's DMARC result (#215); never cached
│   ├── mailbox.rs          — Mailbox/get, Mailbox/changes, Mailbox/set
│   ├── folders.rs          — Create, rename, delete a folder (#331): the rules every frontend
│   │                         shares (FolderRefusal), checked against the server's folders as they
│   │                         are now. delete moves the mail to Trash first (mail in another folder
│   │                         too only leaves this one), then destroys with onDestroyRemoveEmails
│   │                         false, so mail that arrives meanwhile fails it instead of being lost
│   ├── submit.rs           — Sending identities: fetch, choose From (sending is drafts/send.rs);
│   │                         with none configured: an identity's address, else who the account
│   │                         signed in as (#128: Cyrus's identity has no address); ordered_senders:
│   │                         the From list, the addresses last sent from first (#152), so a new
│   │                         message starts on the last one used
│   ├── sync.rs             — Delta sync loop: Email/changes + Mailbox/changes; a new email's
│   │                         thread comes with it, the uncached emails only (#13);
│   │                         pending_sort.rs keeps created IDs until the sorting rules covered them: across interrupted pages (#385), failed runs and restarts (#388)
│   │                         sync_failure_tests.rs: each failure against fake_jmap;
│   │                         sync_race_tests.rs: syncs and fetches overtaking each other (#269, #271)
│   ├── fake_jmap.rs        — (tests) A fake JMAP API that fails on cue (#16): a status, a drop,
│   │                         a garbled body, a method error; test_http.rs is the raw server
│   ├── threads.rs          — Thread-list paging, conversations, thread row actions
│   ├── backfill.rs         — Opt-in history sync: extend coverage downward
│   ├── address.rs          — Address lists: parse To/Cc, quote display names
│   ├── mailto.rs           — `mailto:` links (RFC 6068, #330): parse → MailtoRequest (to, cc, bcc,
│   │                         subject, body, left_out; notice() names the blind copies a link adds,
│   │                         then the fields compose doesn't take). Fields
│   │                         add up (to/cc/bcc) or the first counts (subject/body); a bad escape,
│   │                         non-UTF-8 or a control character in a header refuses the link; only fills
│   │                         compose: no sender, attachments or fetches
│   ├── trust/              — Trusted senders (#215): one exact address and a level (TrustLevel:
│   │                         Original, OriginalAndRemote); each client keeps its own list per
│   │                         account (ClientPrefs.trusted_senders, the Mac's UserDefaults).
│   │                         level_for (from a list row's From: fetch the original?), decide (on
│   │                         the fetched original: Show, or Ask with Untrusted's reason). Shown
│   │                         only on a DMARC pass for the From's domain recorded by the
│   │                         account's own mail server: provider.rs knows a provider by its
│   │                         session host (Fastmail: messagingengine.com) and dmarc.rs reads only
│   │                         the run of Authentication-Results at the top whose authserv-id is a
│   │                         host in its domain spelled as a server writes it (bare lowercase,
│   │                         then a space or ;), stopping at the first other one (RFC 8601's
│   │                         grammar; exactly one dmarc result in the run), since it deletes
│   │                         forged ones on delivery (Fastmail kept `mx.messagingengine.com(c)`,
│   │                         below its own: the reason for the spelling rule; checked 2026-12-20, weekly by
│   │                         tests/trusted_senders.rs). An unknown server: UnknownServer, never
│   │                         shown. Mail written into the account, not delivered, can carry a
│   │                         planted one. User docs: docs/trusted-senders.md
│   ├── rules/              — Our own sorting rules (#339). format.rs: RuleSet (format
│   │                         FORMAT, rules in order); a Rule has a Scope (AllAccounts, or one
│   │                         Account by its ServerIdentity), When (All/Any), Conditions (From with
│   │                         SenderCheck::DmarcPass for the account's own server's pass: then
│   │                         only what it vouches for, `is` the address, `contains` its domain), To/Cc,
│   │                         Subject, ListId, SenderInContacts: nothing a client keeps for itself)
│   │                         and Actions (Move by mailbox ID, one account's rules only; MarkRead,
│   │                         Star, Stop). decode: Newer (neither run nor overwritten) or
│   │                         Unreadable (any field it doesn't know: a set must write back as
│   │                         read); problems: a rule with one doesn't run, a set with any isn't
│   │                         saved (encode). matching.rs: sort(set, Incoming) → Outcome (first
│   │                         move wins, marks add up, Stop ends after its rule). store.rs: one
│   │                         message in the home account (the client's), rules.json attached,
│   │                         found by keyword $neverlight-rules (checked on each message: James's
│   │                         search finds others); load → Found (Nothing, Rules, Unreadable, Newer:
│   │                         no Version, never replaced) with a Version (every copy's id); save
│   │                         uploads, then an Email/set with ifInState creates the new copy.
│   │                         Only after confirmation does a guarded set remove the old ones (#385).
│   │                         The create requires the same Version
│   │                         (SaveError::Changed: another app saved first; the newer wins, no
│   │                         merge); a moved state is read again (3 tries). Folder: the copy's,
│   │                         unless a system one, else a top-level Neverlight, made unsubscribed
│   │                         (is_rules_folder: the one a client hides); new_rule_id for a new rule;
│   │                         problem_lines (each problem as "Rule 2 (Bank): …", for every client)
│   │                         run.rs: holds_rules (one account), find_home, settle (each account's
│   │                         Found → Settled: NoRules, Several, Home; runs() the set to run) (the account holding the rules message: Nothing,
│   │                         One, Several); sort_new(Run, created): the mail a sync found created
│   │                         (EmailChanges::Applied.created: its own and what earlier runs left,
│   │                         #388; each part a run covered is forgotten, skip_new forgets it when
│   │                         there are no rules, looks.rs's Rules::Unknown keeps it) in the Inbox without $neverlight-sorted,
│   │                         facts read (From/To/Cc, Subject, List-Id, the account's own server's
│   │                         DMARC, the sender in the cached contacts), sort, then one Email/set
│   │                         with ifInState: move, marks, $neverlight-sorted; a moved state is read
│   │                         again (handled or out of the Inbox: left). No match: left untouched.
│   │                         A refused change is NotSorted, with the server's reason
│   │                         looks.rs: Looks, what a client knows across its accounts (each
│   │                         one's last look, a failed one keeping what it had; settled; the
│   │                         version a save replaces) and the rules published to its syncs
│   │                         (Watcher, SETTLE_WAIT 30 s), sort_created for a sync's result;
│   │                         each client decides when every account was looked at. edit.rs:
│   │                         editing a set as a form does (Edit, with Field/Test/Kind and
│   │                         their labels): every client's editor makes the same changes
│   ├── attachment.rs       — Files to attach; received ones saved (never overwrite) or opened (documents and media only)
│   ├── reply.rs            — Reply / reply-all recipients (#39)
│   ├── rights.rs           — Mailbox myRights (MailboxRights, #103): check_flag / check_move, which
│   │                         the thread actions and every frontend ask before changing mail
│   ├── policy/             — Decisions every frontend shares (#17): synchronous, no I/O or clock.
│   │                         failure.rs (respond: Recovery × Doing → Response), backoff.rs
│   │                         (reconnect_delay), sync_retry.rs (SyncRetry: a RetryLater sync is
│   │                         retried after a backoff, a ticket made moot by any sync since, #146),
│   │                         reads.rs (ReadGuard: a list read sent before a change the app
│   │                         applied doesn't replace the list, #256),
│   │                         refresh.rs (RefreshGate: start, queue, throttle,
│   │                         stuck), new_mail.rs (NewMailWatch, Notify,
│   │                         #329: new mail told from unread counts across a folder sync, less the
│   │                         client's own changes; the notice's text), mark_read.rs (MarkRead, #325: when an opened conversation is
│   │                         marked read: the choices, default 5 s, each one's delay; each client
│   │                         stores its own), push.rs (push_ended; poll every minute without push). Frontends keep the tasks; Swift calls it via the FFI
│   ├── datefmt.rs          — Display dates in local time (list and full forms)
│   ├── search/             — The search language (#222), parsed once for both searches:
│   │                         query.rs (SearchQuery::parse: words, "phrases", from: to: cc:
│   │                         subject: in: has:attachment is:unread/read/starred before:/after:
│   │                         (a local day), -term; an operator value it doesn't take is a
│   │                         word), jmap.rs (jmap_filter: the Email/query filter), folder.rs
│   │                         (in: by name, path or role; SearchError::UnknownFolder), order.rs
│   │                         (SearchOrder: Newest by default, Oldest, Relevance; only the cache ranks),
│   │                         results.rs (step 4, Results: synchronous, fed by each frontend's
│   │                         tasks; one row per thread per account, Found::Cache/Server/Both;
│   │                         server-only threads interleaved by date; a failed server keeps the
│   │                         cache's rows, policy::respond says what to do; a list row finds
│   │                         its row by thread, `row`, and a moved thread is hidden until its
│   │                         move fails, #236); in:all is the
│   │                         query's SearchScope (account_search skips an account without the
│   │                         in: folder; the cache searches every account in one query),
│   │                         suggest.rs (step 5: Suggestion; Damerau-Levenshtein (OSA), 1 for
│   │                         3-5 characters, 2 beyond, then the word in most messages)
│   ├── capabilities.rs     — CapabilityAccounts: the account holding each optional capability
│   │                         (vacation response, Masked Email): its primaryAccounts entry, else
│   │                         the mail account, only if that account lists it; contacts: every
│   │                         account listing it, the primary first
│   ├── masked_email.rs     — Fastmail's Masked Email (#177): list (MaskedEmail/get, whole; no
│   │                         /changes), set_state (disable: mail to Trash; delete: bounces),
│   │                         create (`NewMaskedEmail::for_site`: a typed site or URL → its
│   │                         origin; a note alone sends no forDomain); edit (#250: a
│   │                         `Purpose`, typed by the same rules, sets forDomain, "" for
│   │                         none, and description; `typed_site` / `with_purpose` for the
│   │                         clients' forms and lists); recipients (a
│   │                         message's To and Cc addresses, for an app matching its own
│   │                         list); sent_to (the masked address a message's To/Cc reached);
│   │                         access (Offered, SignInAgain for an OAuth account with no stored
│   │                         scope, #176, else NotOffered); nothing sent when not offered
│   ├── contacts.rs         — Contacts (RFC 9610, #179), read-only: sync every account the session
│   │                         lists with the capability (Fastmail: the user's own book and the
│   │                         organization's shared one), ContactCard/query + /get the first time,
│   │                         /changes after (cannotCalculateChanges: fetched again whole; a full
│   │                         fetch starts over when the book changes between its pages, #295); only
│   │                         names and addresses are fetched and kept. Contact::recipient gives
│   │                         `Name <address>`, quoted as address.rs does. Nothing sent when no
│   │                         account offers it, and what was kept for it is dropped
│   ├── vacation.rs         — The vacation response (RFC 8621 §8, #178): get / set the account's
│   │                         auto-reply (AutoReply on/off, a from/until window, subject, plain
│   │                         text; an HTML-only one reads as its text). The account is the
│   │                         vacation account (CapabilityAccounts); None (nothing sent) when no account
│   │                         offers it. For the frontends: VacationForm (the dates as local
│   │                         YYYY-MM-DD days; an untouched day keeps its time) and summary()
│   │                         (what it does now, in a few words; None while off)
│   ├── push.rs             — EventSource SSE (RFC 8620 §7.3); pings every 30 s, a stream silent
│   │                         for two intervals is dead; no total timeout (#100); closeafter is
│   │                         `state` or `no` (CloseAfter), as Stalwart and James require (#110).
│   │                         `listen` fails with PushError; `watch` listens again by itself and
│   │                         returns only to reconnect or poll (PushStop): every frontend runs it;
│   │                         each time a stream opens it's reported as a `ChangeCause::Opened`
│   │                         change: nothing replays what changed while it was down (#257), or
│   │                         before a new watch's first open (#297)
│   ├── push_subscription.rs — Push to a device that isn't connected (RFC 8620 §7.2, #311): the
│   │                         iOS app's subscription through the APNs relay, for new mail only
│   │                         (`EmailDelivery`), encrypted to the install's key (RFC 8291). One per
│   │                         install, found by its deviceClientId; core keeps no state: subscribe
│   │                         keeps the one the frontend last verified at the same url (extended
│   │                         when under 48 h from expiring), replaces any other; verify sends the
│   │                         pushed code back; unsubscribe destroys the install's; listed
│   │                         (#366): every subscription the credential has, any install's, the
│   │                         endpoint's host only; destroy removes one by id
│   ├── parse.rs            — RFC 5322 body extraction via mail-parser
│   ├── mime.rs             — render_body, render_body_markdown, open_link
│   ├── config/             — mod.rs re-exports; file.rs (config.json: accounts, credential storage),
│   │                         written only through MultiAccountFileConfig::update, which holds
│   │                         config.lock from the read to the save, so overlapping changes by other
│   │                         apps are kept (#378); credentials are stored outside it,
│   │                         removal.rs (remove_account, then clean_removed: what's left to clean is
│   │                         in removed.json until it's done, finish_removals at each start),
│   │                         environment.rs (the account from environment variables: its id comes
│   │                         from the server and username, its mailbox kept in environment.json),
│   │                         home.rs (whose files and keyring entries: the desktop app's or the
│   │                         TUI's, #377; use_tui_home first thing in the TUI's main), adopt.rs
│   │                         (the TUI's one-time copy of the accounts it used to share; a refresh
│   │                         token moves only if no desktop app uses them, never in two apps),
│   │                         resolve.rs (env → file+keyring → ConfigNeedsInput), account.rs
│   │                         (runtime AccountConfig), layout.rs (pane layout), view.rs (view choices:
│   │                         where the TUI's `O` shows the original), client.rs (ClientPrefs:
│   │                         a client's own choices in its own file, cosmic.json or tui.json, #325; TerminalNotice, the TUI's only, #328); tests in *_tests.rs
│   ├── drafts.rs           — Drafts (#10): types; Draft.bcc (#350): kept on the Drafts and Sent
│   │                         copies, sent with no envelope, so the server takes Bcc as recipients
│   │                         and removes the header on delivery (RFC 8621 §7.5); a Bcc-only message sends
│   ├── drafts/sync.rs      — push a draft to the server, import one, destroy a copy; a push reads
│   │                         the copy it replaces first and says if it was sent or changed
│   │                         elsewhere (PushOutcome, PushNotice::message, #296); fields.rs:
│   │                         a server draft's text and recipients for import
│   ├── drafts/sweep.rs     — removing a draft's old copies (#296): read first, only those still
│   │                         drafts destroyed, with ifInState (read again on a mismatch); every
│   │                         copy has a random Message-ID noted before its create, so one whose
│   │                         reply was lost is found by listing the drafts; a push, send and
│   │                         discard sweep, push_pending the copies of drafts gone since
│   ├── drafts/outbox.rs    — the outbox (#11): every send is queued, then drained; claims (a token,
│   │                         renewed just before submitting: a send that outlived its claim stops,
│   │                         #258, outbox_claim_tests.rs), backoff,
│   │                         failed sends kept with their error, no resend of a copy already sent:
│   │                         before sending a pushed copy again, its state, then EmailSubmission/query
│   │                         (#155: a lost reply's submission is found, the copy moved to Sent;
│   │                         #240: canceled ones only fail it, kept as seen so a retry sends);
│   │                         submitted with ifInState from before its last check (#266, #385);
│   │                         a copy moved, or sent without the last edits, fails it and is let go,
│   │                         so a retry uploads a new one (SendError::CopyChanged, #385)
│   ├── drafts/reconcile.rs — the server checks before sending: already_sent (copy, submissions) and
│   │                         guard (the copy's submissions and the EmailSubmission state, #266)
│   ├── drafts/send.rs      — send a draft (SendError; the server's refusals named, SendRefusal,
│   │                         #155), discard one (Discarded); a sent reply or
│   │                         forward marks its original $answered / $forwarded (RespondsTo, #102)
│   ├── keyring.rs          — OS keyring entries (find, set, delete by key); no fallback here
│   ├── limits.rs           — The server's request limits (ServerLimits, #98): Email/get and Email/set
│   │                         split to maxObjectsInGet/Set, Email/changes capped with maxChanges,
│   │                         maxCallsInRequest and maxSizeRequest checked before sending, in-flight
│   │                         calls and uploads capped (Gates); request-level errors in error.rs
│   ├── models.rs           — Folder, MessageSummary, AttachmentData
│   ├── setup/              — UI-agnostic setup state machine. A new account signs in first
│   │                         (verify.rs: connect, who it is, its addresses, no duplicate), then
│   │                         confirms the label and From and saves (save.rs; also browser
│   │                         re-auth: verify_reauth asks whose mailbox
│   │                         the grant opens, and only a VerifiedReauth can be saved; every
│   │                         connect checks too, account_identity::settle, and refuses another
│   │                         mailbox as ConnectError::OtherMailbox; one it can't tell, an entry with
│   │                         no identity (a browser one: and no username; a token's was typed, so even a
│   │                         match proves nothing), is ConnectError::Unconfirmed: the
│   │                         user is asked, ConfigNeedsInput::ConfirmMailbox, before anything is
│   │                         synced or sent; an identity that can't be recorded stops the connect; a
│   │                         token account's server can't change under its id: add it again). mod.rs re-exports; form.rs (fields, input/output events),
│   │                         request.rs (what prompted setup), model.rs (the state machine and
│   │                         its steps), submit.rs (Submit; token-only and edit saves; an edit
│   │                         that gives a token account a new username discards
│   │                         the token under the old key, #154; a browser account edits only
│   │                         its label and addresses, SignsIn),
│   │                         validate.rs (field checks), credentials.rs (what a failed connect
│   │                         asks of the user), transfer.rs (#151: a desktop signs in for a host
│   │                         with no browser and seals the grant to the host's one-time age::pq
│   │                         key, GrantReceiver / seal_grant; the host renews it on import; an
│   │                         80-bit SHA-256 fingerprint of the key, checked on both sides)
│   └── store/
│       ├── mod.rs               — Re-exports (CacheHandle, flags_to_u8)
│       ├── schema.rs            — DDL and the steps (each idempotent: every_step_can_run_twice), FTS5
│       ├── migrate.rs           — Applying them: user_version read under each step's IMMEDIATE lock, so
│       │                          concurrent opens migrate once (#197); WAL; setting a cache aside
│       ├── flags.rs             — Flag encode/decode (compact 2-bit encoding)
│       ├── commands.rs          — CacheCmd enum
│       ├── handle/              — CacheHandle async facade. open.rs (open, cache thread, ask);
│       │                          folders.rs, threads.rs, messages.rs, flags.rs (methods by
│       │                          domain, one CacheCmd each); tests in *_tests.rs
│       ├── error.rs             — CacheError (Sqlite with context, Closed, Open, Migration, NewerSchema, Invalid);
│       │                          cache_cannot_migrate: only a step the file can never take sets it aside
│       ├── dispatch.rs          — Background thread run_loop
│       ├── drafts.rs            — Drafts: CacheHandle methods, DraftCmd, queries (attached drafts db)
│       ├── draft_sync.rs        — Draft sync bookkeeping: push plan, blobs, server copy, import
│       ├── draft_copies.rs      — The copies pushes made and no sweep has removed yet (#296),
│       │                          by Message-ID; a row outlives its draft until swept
│       ├── outbox.rs            — Outbox queries (#11): queue, claim, due, requeue, fail, unqueue
│       ├── masked_emails.rs     — Each account's masked addresses (#177), replaced whole on each
│       │                          save, so a message shows its site offline
│       ├── contacts.rs          — Each account's contact addresses and each book's /changes state
│       │                          (#179), saved only against its base (check_book, #295);
│       │                          suggest_contacts: an address or a word of the name
│       │                          starting with what's typed (Unicode case), named first
│       ├── sent_from.rs         — Addresses each account sent from, newest first (#152; drafts db,
│       │                          recorded by drafts::send)
│       ├── message_queries.rs   — Message CRUD, save/load/prune/delta
│       ├── body_queries.rs      — Body cache load/save; drop_stub_bodies (#233: a step that
│       │                          drops bodies saved as a stub plain part, so they re-render)
│       ├── flag_queries.rs      — Flag ops, pending-op expiry; a confirmation writes the
│       │                          server's flags only against an unchanged Email state (#294)
│       ├── search_queries.rs    — The cache's search (a SearchQuery, in a SearchOrder: newest,
│       │                          oldest, or relevance by bm25; 200)
│       ├── search_filter.rs     — A SearchQuery as SQL: one FTS5 query for the included words,
│       │                          phrases and from: to: cc: subject: (each one quoted string, so
│       │                          nothing typed is FTS5 syntax), columns for the rest
│       ├── search_suggest.rs    — "Did you mean" (#222 step 5): a typed word no indexed word starts
│       │                          with → the closest in fts5vocab (same first letter first, then
│       │                          all), folded by a temp FTS5 table with the index's tokenizer;
│       │                          offered only if the corrected search finds something
│       ├── search_index.rs      — message_fts (#222 step 2): subject, sender, recipient, cc, body;
│       │                          accents folded, no prefix indexes (measured); RANK (bm25 weights)
│       ├── thread_queries/      — mod.rs re-exports; list.rs (thread list pages, single rows),
│       │                          conversation.rs (load/save a conversation), members.rs (a
│       │                          thread's cached emails, what counts toward it); tests in *_tests.rs
│       ├── thread_index.rs      — mailbox_threads (#142): each mailbox's thread list, kept by
│       │                          triggers; a page is an index range scan
│       ├── coverage_queries.rs  — Mailbox coverage, thread-page saves
│       ├── state_base.rs        — StateBase / Saved (#269, #271): server data is written only if
│       │                          its type's state (Email, Mailbox; each contact book's, #295)
│       │                          is still the one its request was based on, checked in its
│       │                          transaction. check() gives a
│       │                          Current, the proof every write of server rows or a state token
│       │                          takes (#279; just check-architecture refuses that SQL anywhere
│       │                          else); the unchecked saves are test-only (server-tests)
│       ├── accounts.rs          — account removal: every account table cleared, later writes refused (#259),
│       │                          in every process: a mark and triggers in each file (#306)
│       └── folder_queries.rs    — Folder CRUD, sync state
├── tla/                    — TLA+ models: Outbox.tla (claims, renew, already_sent, lost replies,
│                             crashes, ifInState #266; Outbox.cfg); Sync.tla (delta syncs and
│                             page/conversation fetches racing a changing server, crashes; the
│                             Email state never vouches for a lost change, #269; the
│                             cannotCalculateChanges reset drops what it can't vouch for,
│                             #274; Sync.cfg);
│                             Mailboxes.tla (the folder sync, the same for the Mailbox state,
│                             #271; Mailboxes.cfg); Auth.tla (OAuth refresh across processes,
│                             a rotating server, sign-ins, lost replies; a renewal never
│                             stores over a sign-in made meanwhile, #277; Auth.cfg);
│                             Flags.tla (flag changes racing a sync, another device,
│                             lost replies, crashes, expiry: the cache settles to the
│                             server's flags, a confirmation writes its own only if the
│                             Email state is unchanged, one change at a time, #294; Flags.cfg);
│                             Contacts.tla (one address book: a full fetch's pages and
│                             /changes racing a changing server and another sync on the
│                             cache; the fetch starts over when a page's state moves, a
│                             save writes only against its base, #295; Contacts.cfg);
│                             Drafts.tla (one draft on two devices or overlapping
│                             pushes on one, lost replies, crashes, send and discard:
│                             a copy is destroyed only after a read finds it a draft,
│                             with ifInState; a push's lost copy is swept by its
│                             Message-ID; a sent draft stays sent, #296; Drafts.cfg);
│                             Refresh.tla (liveness: push, the refresh gate, SyncRetry
│                             and each frontend's driver as constants; every server
│                             change is eventually shown, under fairness; a new
│                             watch's first open is reported, #297; Refresh.cfg);
│                             Moves.tla (an email moved here while syncs, fetches, flag
│                             changes and another device touch it, lost replies, crashes:
│                             it ends up listed where the server has it; a confirmed move
│                             removes the row only if the Email state is unchanged,
│                             #305; Moves.cfg);
│                             Removal.tla (an account removed while other processes sync,
│                             save drafts, send or renew its token: nothing of it comes
│                             back and no send is cleared after, #306; Removal.cfg).
│                             Run by hand, never in CI (#298): `just tla Drafts`
├── tests/
│   ├── mailbox_query_body.rs    — Session, mailbox, query, body tests
│   ├── flags_move_delete.rs     — Flag ops, move/trash, mailbox CRUD
│   ├── sync_push.rs             — Delta sync, SSE push, capabilities
│   ├── search.rs                — The server's search (#222): threads, operators, snippets,
│   │                              paging; cache and server hits merged (Results)
│   ├── send_identity.rs         — Identity fetch
│   ├── drafts_sync.rs           — Draft push, resume elsewhere, discard, send to Sent
│   ├── outbox.rs                — Queue offline, wait, send on reconnecting (#11)
│   ├── trusted_senders.rs       — Mail delivered with forged sender checks: on Fastmail its own
│   │                              DMARC pass is read, elsewhere nothing is believed (#215)
│   ├── rules_store.rs           — What storing rules in a message needs (#339 step 1): an unsubscribed
│   │                              folder, a keyword (found alone: not on James), a JSON attachment byte
│   │                              for byte, a header (found: not on Stalwart); then rules::load / save:
│   │                              read back, a stale save refused, a newer format left alone
│   ├── rules_run.rs             — rules::sort_new on a message made in the Inbox: moved and marked
│   │                              with $neverlight-sorted in one change; run again, left alone
│   ├── oauth_signin.rs          — OAuth discovery; sign-in + refresh (Stalwart)
│   ├── run-server-suites.sh     — Runs the suites for a server recipe; fails unless every test ran (#42)
│   └── fixtures/                — Real email fixtures for MIME tests
```

The integration tests' shared helpers (`connect_client`, `connect_as`,
`session_url`, `test_cache`) are their own crate,
`crates/test-support`, a dev-dependency of core.

## Key Design Decisions

### JMAP-only, no protocol abstraction

This engine speaks JMAP. There is no `MailBackend` trait, no protocol enum dispatch, no IMAP fallback. If you need IMAP, use the `main` branch.

### Owned types replace melib

`lib.rs` re-exports types from `types.rs`. Consumers import from `neverlight_mail_core`:
- `EmailId`, `MailboxId`, `ThreadId` — server-assigned string IDs
- `Flags`, `FlagOp` — JMAP keyword mapping
- `SyncEvent` — delta sync events (replaces melib's BackendEvent)
- `BlobId`, `IdentityId`, `State`, `MailboxRole`

### A narrow public API (#17)

Every module lives in a private `engine` module (`lib.rs`, `#[path = "."]`,
so the files stay put; inside the crate, paths are `crate::engine::store::…`).
The public API is the facade modules in `lib.rs`, each re-exporting what the
apps, the FFI and the integration tests use, under the paths they always had
(`neverlight_mail_core::store::CacheHandle`). The `unreachable_pub` lint
(`Cargo.toml`) fails the build on a `pub` item that isn't re-exported, so
internals are `pub(crate)`. To give a frontend something new, add it to its
facade list.

### No COSMIC deps

This crate must never depend on `libcosmic`, `iced`, or any GUI framework.

### CacheHandle pattern

See `docs/cache.md` for the full design. Summary: `CacheHandle` is a `Clone + Send + Sync` async facade over a dedicated background thread. All SQLite access on one thread, commands via mpsc, replies via oneshot.

Rows are read by column name, `row.get("subject")`, never by position, tests included (#159; `just check-architecture` refuses `.get(<number>)` in `store/`). A reordered `SELECT` then reads the same values, and a dropped or renamed column is `InvalidColumnName` instead of another column's value. Alias anything computed (`COUNT(*) AS emails`, `EXISTS(...) AS found`).

### Errors by kind, not text

API calls fail with `JmapError`, session connects with `ConnectError`
(`error.rs`). Both answer `recovery()`: `Reconnect`, `RetryLater`,
`NeedsCredentials`, `Resync` or `Permanent`. Frontends decide from that,
never from the message; ones that need `Clone` carry a `Failure` (recovery +
message). A `/set` call's per-object refusals become `SetFailed` with a
`SetErrorKind` (`check_set`); add a kind there rather than matching text. The cache
fails with `CacheError`, which `JmapError::Cache` wraps.

### Policy, not mechanism (#17)

What a failure calls for is decided once, in `policy`: `respond(recovery,
doing)` maps the failure's `Recovery` and what was being done (`Connect`,
`Sync`, `Action`) to a `Response` (`Reconnect`, `PromptCredentials`,
`Resync`, `RetryLater`, `Report`); `reconnect_delay(failures)` gives the
backoff. A sync that failed with `RetryLater` is retried by the frontend
through a per-account `SyncRetry` (#146): `failed()` gives the wait (the
reconnect backoff) and a ticket, the frontend then sends a `Routine` refresh
if `due(ticket)`, and any sync since (`succeeded()` or another failure)
makes the ticket stale. `Report` is never retried. A whole list read from
the server while the user changes it (masked addresses) goes through a
per-list `ReadGuard` (#256): `reading()` when the read is sent, `changed()`
for each change applied, and the answer replaces the list (and the cache)
only if `current(ticket)`; a stale one is dropped, and the next read brings
the rest. A rejected credential never retries; a busy server keeps a working
session. Each frontend runs the response with its own tasks (tokio, iced
tasks, Swift `Task`); none decides on its own.

Refreshes go through a `RefreshGate` per lane: `request(urgency, now)`
starts one, queues one rerun behind a running one, throttles a `Routine`
request within 1.5 s of the last start, or restarts one running past
`REFRESH_STUCK_AFTER` (90 s, longer than any API request can take before it
fails by itself). `finish(ticket)` ends it; an abandoned refresh's ticket is
`Stale`. A watchdog is a forced request at `stuck_at`. Time is passed in.

When a push stream ends, `push_ended` decides: listen again (1 s after a
clean close; the reconnect backoff after a drop, a silent stream or a busy
server), reconnect (401/403), or poll (no push, or a stream that can't
work): a routine refresh every `POLL_INTERVAL` (1 min), push tried again
after `PUSH_REPROBE_AFTER` (15 min). `push::watch` runs that loop, so a
frontend only handles `PushStop::Reconnect` and `PushStop::Poll`. A server
needn't send anything when a stream opens, and replays missed changes only
for a `Last-Event-ID` (RFC 8620 §7.3), which we don't send; so each time
a stream is open, `watch` reports a change with `ChangeCause::Opened` and
no types, and the frontend refreshes everything: the FFI reports it as
`*`, which the Mac reads as folders too. That covers a stream reopened
after a drop (#257) and a new watch's first open (#297: at connect, after
a reconnect, when polling tries push again), which starts after the
frontend's last sync; without it a change in between was shown only with
the next one (the TUI and the Mac have no timer; COSMIC's is 5 min).

### Config resolution order

`config::resolve_all_accounts()`:
1. Environment variables (`NEVERLIGHT_MAIL_JMAP_TOKEN` + `NEVERLIGHT_MAIL_USER`) → single env account (`env-<hash>` of the server and username, so another login has its own cache)
2. Config file (`~/.config/neverlight-mail/config.json`; the TUI's own is in `neverlight-mail-tui/`, #377) → multi-account with keyring
3. Returns `Err(ConfigNeedsInput)` if UI input is needed

It leaves out an account that can't sign in while another can;
`resolve_accounts()` returns what each one needs (the TUI asks at start).

### History sync is opt-in

Older mail loads as a list is paged (`threads::threads_page`). Background
history sync (`backfill`) runs only for accounts whose config entry has
`"history_sync": {"mode": "on"}`, optionally with `"max_per_mailbox": N`.
Every frontend starts it only then.

## Testing

```bash
just check              # fmt + clippy + unit tests (162 tests)
just test-integration   # integration tests (requires env vars)
just test-stalwart      # integration tests against a local Stalwart server (Docker)
just test-cyrus         # integration tests against a local Cyrus server (Docker)
just test-james         # integration tests against a local Apache James server (Docker)
just test-all           # everything
```

`just test-integration` takes `NEVERLIGHT_MAIL_JMAP_TOKEN` (a Fastmail API token, `fmu1-`; app passwords are rejected by JMAP) and `NEVERLIGHT_MAIL_USER` from the environment, else reads them from 1Password (`op://Private/fastmail/jmap_token`, `op://Private/fastmail/username`). Without credentials it fails instead of skipping. The tests that send mail and Stalwart's sign-in tests are `#[ignore]`d, with the reason; the server recipes run them (`--include-ignored`). Sending needs `NEVERLIGHT_MAIL_TEST_RECIPIENT` and `NEVERLIGHT_MAIL_TEST_RECIPIENT_TOKEN` (the delivery check signs in as the recipient).

The `test-util` feature makes `JmapSession::for_test` public, for the clients' own tests: the TUI turns it on in its dev-dependency on core, so it's never in a client's build.

Nothing skips by returning early (#42): the suites need the `server-tests` feature, so `just check` doesn't build them, and inside a server run a missing credential, recipient or inbox mail panics. A test that can't apply to one server panics there and that server's recipe leaves it out with `--skip` and a comment. The four server recipes run through `tests/run-server-suites.sh`, which fails unless every test, less that server's skips, ran and passed (its `Inventory:` line).

`just test-fastmail` runs them against Fastmail as two test users on our own account (#110), alice's inbox seeded once with the local servers' seed mail (`just fastmail-seed`): `alice@neverlight.com` runs the suites and sends to `bob@neverlight.com`, and the delivery check signs in as bob. Tokens come from `NEVERLIGHT_MAIL_ALICE` / `NEVERLIGHT_MAIL_BOB`, else 1Password (`op://Private/neverlight-mail-test-users/{alice,bob}_jmap_token`). The Fastmail workflow runs it weekly, on demand, and on a PR that changes the workflow.

`just test-stalwart` runs the same suites against a fresh Stalwart server (Docker Compose, `tests/stalwart/`): it replays the setup wizard (`bootstrap.json`), creates `alice` and `bob` (`accounts.json`), seeds alice's inbox (`seed.json`), installs a certificate from a per-run test CA (`target/stalwart/ca.pem`), runs the tests as alice one at a time over HTTPS, and removes the server. No credentials needed. The tests trust that CA only because they're built with the `test-ca` feature (see `crates/oauth/src/http.rs`). `oauth_signin` runs the full OAuth flow: discovery, registration, sign-in and consent through the API Stalwart's own sign-in page uses, code exchange, JMAP with the token, refresh, and a denied consent. Sending tests run: alice sends a draft to bob, and the test signs in as bob to confirm delivery. Both are local accounts, so no mail leaves the container. `just stalwart-up` / `just stalwart-down` keep a server around for poking at (`https://127.0.0.1:18443`, `curl --cacert target/stalwart/ca.pem`; plain-HTTP admin on `http://127.0.0.1:18080`; users `alice@neverlight.test` / `alice-test-pass`, `bob@neverlight.test` / `bob-test-pass`).

`just test-cyrus` runs the same suites, minus `oauth_signin` (Cyrus takes passwords), against the Cyrus project's own test image (one container, `tests/cyrus/`, pinned by digest). It creates `alice` and `bob` through the image's management API (`account.json`), seeds alice's inbox from the Stalwart `seed.json`, and runs as alice over plain HTTP on `127.0.0.1:18090`. Any password works; mail between alice and bob stays in the container. Fastmail runs on Cyrus, so this is the closest stand-in for it. Two Cyrus behaviours the core handles: its parsed To/Cc drop an entry that isn't an address yet (draft resume reads the raw header), and a user in the default domain has one identity with an empty `email` that it won't let anyone change (`submit::identity_for_sending` sends through it). `just cyrus-up` / `just cyrus-down` keep a server around.

`just test-james` runs the same suites against Apache James's `memory` image (one container, `tests/james/`, pinned by digest; amd64 only, so Apple silicon runs it under emulation). It creates the `neverlight.test` domain and `alice` and `bob` (password `<user>-test-pass`) through WebAdmin, seeds alice's inbox from the Stalwart `seed.json`, and runs as alice over plain HTTP on `127.0.0.1:18081`. It leaves out what James is known to do differently: `oauth_signin` (passwords only), `updating_a_missing_email_is_not_found` (James answers `invalidArguments`, #41), and the delivery check in `a_sent_draft_moves_to_sent_and_arrives` (no recipient token: the memory build's search doesn't match the test's `[neverlight test]` subject; the send and the Sent copy are still checked). James returns a draft body with CRLF line endings; `drafts::sync::draft_body` converts them to LF. `just james-up` / `just james-down` keep a server around.

Failures real servers won't produce on demand run against `fake_jmap.rs`
(#16), in the lib tests, so `just check` runs them: no Docker, no network.
It implements no JMAP: a test scripts what each method answers (`on`) and
which request fails how (`fail`, `pass`), or is held until the test releases
it (`hold`: a late reply, for races such as #258), then checks the `Recovery` the
caller gets and what the cache holds. Where a failure's exact shape matters,
copy what the real server sent. The interop suites cover how servers
behave; this covers what the client does when one fails.

Tests include:
- Unit tests for types, client serialization, session parsing, body extraction
- Cache tests split by responsibility (message, body, flag, search, coverage, thread, folder queries)
- MIME rendering tests with real-world email fixtures
- Integration tests against Fastmail split by behavior (mailbox/query/body, flags/move, sync/push/search, send/identity)

## What to Avoid

- Adding any GUI dependency (cosmic, iced, winit, wgpu)
- Nested `if let` trees — see `docs/code-conventions.md` (repo root)
- Boolean flags to represent states — use enums with context
- Widening the API without a consumer: an item goes in a `lib.rs` facade when an app, the FFI or a test needs it
- Protocol abstraction layers — this is JMAP-only, keep it direct
