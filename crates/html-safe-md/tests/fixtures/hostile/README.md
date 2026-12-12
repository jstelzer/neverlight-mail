# Hostile mail

Email bodies that try to make a client contact someone when a message is
opened. `tests/hostile.rs` renders each one and checks the output (#31).

## Conventions

- Every URL a client would fetch on its own is on **`leak.invalid`** (RFC 2606:
  it never resolves). It must not reach the output except as plain text.
- Every link the reader must click is on **`click.example`**. Those must
  survive, so the corpus can't pass by deleting everything.
- Each file ends with `<p>End of message.</p>`, and the test requires it in
  the output: a vector that swallowed the rest of the document would hide the
  vectors after it. The vectors that do that on purpose (`mutation-*.html`)
  sit alone in their own file.
- A file is one realistic message per family of vectors, with a comment at
  the top saying what it tries.

## References

The vectors were written for this corpus; none are copied. These are where
the families come from, and where to look for new ones:

- **Email Privacy Tester** (Mike Cardwell, grepular.com): the catalogue of
  ways mail clients load remote content when a message opens (images, CSS,
  media, frames, prefetch, refresh). GPL: used as a list of ideas only.
- **DOMPurify's test suite** (Cure53, Apache-2.0 or MPL-2.0): mutation XSS
  and parser-differential vectors, the `mutation*.html` family.
- **OWASP XSS Filter Evasion Cheat Sheet** and **PortSwigger's XSS cheat
  sheet**: encodings, malformed markup, scheme tricks.
- **The HTML parsing spec** (WHATWG, "Parsing HTML documents"): why foreign
  content (`<svg>`, `<math>`) and raw-text elements change what the markup
  means.

## Adding a fixture

Write the vector into the file for its family, or a new `name.html` if it's a
new family, with `leak.invalid` for anything fetched and the end marker last.
`cargo test -p neverlight-mail-html-safe-md --test hostile` runs it; the
`the_check_sees_the_unsanitized_fixtures_leak` test confirms the check would
have caught it unsanitized.
